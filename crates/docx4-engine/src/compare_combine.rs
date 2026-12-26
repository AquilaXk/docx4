// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_model::{
    Block, InlineNode, Paragraph, RevisionMeta, Run, RunItem, RunProps, Table, WordDocument,
};

#[derive(Debug, Clone)]
pub struct CompareOptions {
    pub author: String,
    pub timestamp_utc: String,
    pub lcs_cell_budget: usize,
    pub compare_formatting: bool,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            author: "Docx4 Compare".to_string(),
            timestamp_utc: "2026-12-23T00:00:00Z".to_string(),
            lcs_cell_budget: 250_000,
            compare_formatting: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompareOutcome {
    pub document: WordDocument,
    pub insertions: usize,
    pub deletions: usize,
    pub formatting_changes: usize,
}

pub fn compare_documents(
    original: &WordDocument,
    revised: &WordDocument,
    opts: &CompareOptions,
) -> CompareOutcome {
    let mut rev_id = 1000u64;
    let mut ins_cnt = 0usize;
    let mut del_cnt = 0usize;
    let mut fmt_cnt = 0usize;

    let merged_blocks = diff_block_slices(
        &original.body.blocks,
        &revised.body.blocks,
        opts,
        &mut rev_id,
        &mut ins_cnt,
        &mut del_cnt,
        &mut fmt_cnt,
    );

    let mut out_doc = revised.clone();
    out_doc.body.blocks = merged_blocks;
    if out_doc.body.final_sect_pr.is_none() {
        out_doc.body.final_sect_pr = original.body.final_sect_pr.clone();
    }

    CompareOutcome {
        document: out_doc,
        insertions: ins_cnt,
        deletions: del_cnt,
        formatting_changes: fmt_cnt,
    }
}

pub fn combine_documents(
    base: &WordDocument,
    left: &WordDocument,
    right: &WordDocument,
    opts: &CompareOptions,
) -> CompareOutcome {
    let left_cmp = compare_documents(base, left, opts);
    let mut right_opts = opts.clone();
    if right_opts.author == opts.author {
        right_opts.author = format!("{} (2)", opts.author);
    }
    let right_cmp = compare_documents(&left_cmp.document, right, &right_opts);
    CompareOutcome {
        document: right_cmp.document,
        insertions: left_cmp.insertions + right_cmp.insertions,
        deletions: left_cmp.deletions + right_cmp.deletions,
        formatting_changes: left_cmp.formatting_changes + right_cmp.formatting_changes,
    }
}

fn diff_block_slices(
    orig: &[Block],
    rev: &[Block],
    opts: &CompareOptions,
    rev_id: &mut u64,
    ins_cnt: &mut usize,
    del_cnt: &mut usize,
    fmt_cnt: &mut usize,
) -> Vec<Block> {
    let orig_sigs: Vec<(u8, String)> = orig.iter().map(block_signature).collect();
    let rev_sigs: Vec<(u8, String)> = rev.iter().map(block_signature).collect();
    let pairs = budgeted_lcs_indices(&orig_sigs, &rev_sigs, opts.lcs_cell_budget);

    let mut out = Vec::new();
    let mut oi = 0usize;
    let mut ri = 0usize;

    for (mo, mr) in pairs {
        while oi < mo && ri < mr {
            match (&orig[oi], &rev[ri]) {
                (Block::Paragraph(op), Block::Paragraph(rp)) => {
                    out.push(Block::Paragraph(diff_paragraphs(
                        op, rp, opts, rev_id, ins_cnt, del_cnt, fmt_cnt,
                    )));
                    oi += 1;
                    ri += 1;
                }
                (Block::Table(ot), Block::Table(rt)) => {
                    out.push(Block::Table(diff_tables(
                        ot, rt, opts, rev_id, ins_cnt, del_cnt, fmt_cnt,
                    )));
                    oi += 1;
                    ri += 1;
                }
                _ => {
                    out.push(mark_block_deleted(&orig[oi], opts, rev_id, del_cnt));
                    oi += 1;
                }
            }
        }
        while oi < mo {
            out.push(mark_block_deleted(&orig[oi], opts, rev_id, del_cnt));
            oi += 1;
        }
        while ri < mr {
            out.push(mark_block_inserted(&rev[ri], opts, rev_id, ins_cnt));
            ri += 1;
        }
        match (&orig[mo], &rev[mr]) {
            (Block::Paragraph(op), Block::Paragraph(rp)) => {
                if opts.compare_formatting && op.props.style_id != rp.props.style_id {
                    *fmt_cnt += 1;
                }
                let mut merged = rp.clone();
                preserve_original_markers(op, &mut merged);
                merged.recompute_summary_mask();
                out.push(Block::Paragraph(merged));
            }
            (Block::Table(ot), Block::Table(rt)) => {
                out.push(Block::Table(diff_tables(
                    ot, rt, opts, rev_id, ins_cnt, del_cnt, fmt_cnt,
                )));
            }
            (_, rb) => out.push(rb.clone()),
        }
        oi = mo + 1;
        ri = mr + 1;
    }

    while oi < orig.len() && ri < rev.len() {
        match (&orig[oi], &rev[ri]) {
            (Block::Paragraph(op), Block::Paragraph(rp)) => {
                out.push(Block::Paragraph(diff_paragraphs(
                    op, rp, opts, rev_id, ins_cnt, del_cnt, fmt_cnt,
                )));
                oi += 1;
                ri += 1;
            }
            (Block::Table(ot), Block::Table(rt)) => {
                out.push(Block::Table(diff_tables(
                    ot, rt, opts, rev_id, ins_cnt, del_cnt, fmt_cnt,
                )));
                oi += 1;
                ri += 1;
            }
            _ => {
                out.push(mark_block_deleted(&orig[oi], opts, rev_id, del_cnt));
                oi += 1;
            }
        }
    }
    while oi < orig.len() {
        out.push(mark_block_deleted(&orig[oi], opts, rev_id, del_cnt));
        oi += 1;
    }
    while ri < rev.len() {
        out.push(mark_block_inserted(&rev[ri], opts, rev_id, ins_cnt));
        ri += 1;
    }
    out
}

fn diff_tables(
    ot: &Table,
    rt: &Table,
    opts: &CompareOptions,
    rev_id: &mut u64,
    ins_cnt: &mut usize,
    del_cnt: &mut usize,
    fmt_cnt: &mut usize,
) -> Table {
    let mut nt = rt.clone();
    let max_rows = ot.rows.len().max(rt.rows.len());
    nt.rows.clear();
    for r_idx in 0..max_rows {
        match (ot.rows.get(r_idx), rt.rows.get(r_idx)) {
            (Some(orow), Some(rrow)) => {
                let mut nrow = rrow.clone();
                let max_cells = orow.cells.len().max(rrow.cells.len());
                nrow.cells.clear();
                for c_idx in 0..max_cells {
                    match (orow.cells.get(c_idx), rrow.cells.get(c_idx)) {
                        (Some(oc), Some(rc)) => {
                            let mut nc = rc.clone();
                            nc.blocks = diff_block_slices(
                                &oc.blocks, &rc.blocks, opts, rev_id, ins_cnt, del_cnt, fmt_cnt,
                            );
                            nrow.cells.push(nc);
                        }
                        (Some(oc), None) => {
                            let mut nc = oc.clone();
                            nc.blocks = oc
                                .blocks
                                .iter()
                                .map(|b| mark_block_deleted(b, opts, rev_id, del_cnt))
                                .collect();
                            nrow.cells.push(nc);
                        }
                        (None, Some(rc)) => {
                            let mut nc = rc.clone();
                            nc.blocks = rc
                                .blocks
                                .iter()
                                .map(|b| mark_block_inserted(b, opts, rev_id, ins_cnt))
                                .collect();
                            nrow.cells.push(nc);
                        }
                        (None, None) => {}
                    }
                }
                nt.rows.push(nrow);
            }
            (Some(orow), None) => {
                let mut nrow = orow.clone();
                for cell in &mut nrow.cells {
                    cell.blocks = cell
                        .blocks
                        .iter()
                        .map(|b| mark_block_deleted(b, opts, rev_id, del_cnt))
                        .collect();
                }
                nt.rows.push(nrow);
            }
            (None, Some(rrow)) => {
                let mut nrow = rrow.clone();
                for cell in &mut nrow.cells {
                    cell.blocks = cell
                        .blocks
                        .iter()
                        .map(|b| mark_block_inserted(b, opts, rev_id, ins_cnt))
                        .collect();
                }
                nt.rows.push(nrow);
            }
            (None, None) => {}
        }
    }
    nt.recompute_summary_mask();
    nt
}

fn diff_paragraphs(
    op: &Paragraph,
    rp: &Paragraph,
    opts: &CompareOptions,
    rev_id: &mut u64,
    ins_cnt: &mut usize,
    del_cnt: &mut usize,
    fmt_cnt: &mut usize,
) -> Paragraph {
    let otoks = tokenize_for_compare(&paragraph_plain_text(op));
    let rtoks = tokenize_for_compare(&paragraph_plain_text(rp));
    let pairs = budgeted_lcs_indices(&otoks, &rtoks, opts.lcs_cell_budget);

    let base_rpr = rp
        .inlines
        .iter()
        .find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        })
        .unwrap_or_default();
    let orig_rpr = op
        .inlines
        .iter()
        .find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        })
        .unwrap_or_default();

    if opts.compare_formatting
        && (orig_rpr.bold != base_rpr.bold
            || orig_rpr.italic != base_rpr.italic
            || orig_rpr.color_hex != base_rpr.color_hex)
    {
        *fmt_cnt += 1;
    }

    let mut inlines: Vec<InlineNode> = Vec::new();
    let mut oi = 0usize;
    let mut ri = 0usize;

    for (mo, mr) in pairs {
        if oi < mo {
            let del_txt: String = otoks[oi..mo].concat();
            if !del_txt.is_empty() {
                *del_cnt += 1;
                inlines.push(make_deleted_node(&del_txt, &orig_rpr, opts, rev_id));
            }
        }
        if ri < mr {
            let ins_txt: String = rtoks[ri..mr].concat();
            if !ins_txt.is_empty() {
                *ins_cnt += 1;
                inlines.push(make_inserted_node(&ins_txt, &base_rpr, opts, rev_id));
            }
        }
        inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: base_rpr.clone(),
            items: vec![RunItem::Text(rtoks[mr].clone())],
        }));
        oi = mo + 1;
        ri = mr + 1;
    }
    if oi < otoks.len() {
        let del_txt: String = otoks[oi..].concat();
        if !del_txt.is_empty() {
            *del_cnt += 1;
            inlines.push(make_deleted_node(&del_txt, &orig_rpr, opts, rev_id));
        }
    }
    if ri < rtoks.len() {
        let ins_txt: String = rtoks[ri..].concat();
        if !ins_txt.is_empty() {
            *ins_cnt += 1;
            inlines.push(make_inserted_node(&ins_txt, &base_rpr, opts, rev_id));
        }
    }

    let mut out = rp.clone();
    out.inlines = merge_adjacent_plain_runs(inlines);
    if out.props.sect_pr.is_none() && op.props.sect_pr.is_some() {
        out.props.present = true;
        out.props.sect_pr = op.props.sect_pr.clone();
    }
    preserve_original_markers(op, &mut out);
    out.recompute_summary_mask();
    out
}

fn preserve_original_markers(op: &Paragraph, dst: &mut Paragraph) {
    let has_comments = dst.inlines.iter().any(|n| {
        matches!(
            n,
            InlineNode::CommentRangeStart { .. } | InlineNode::CommentRangeEnd { .. }
        )
    });
    if !has_comments {
        for n in &op.inlines {
            match n {
                InlineNode::CommentRangeStart { .. }
                | InlineNode::CommentRangeEnd { .. }
                | InlineNode::BookmarkStart { .. }
                | InlineNode::BookmarkEnd { .. } => dst.inlines.push(n.clone()),
                InlineNode::Run(r) => {
                    for it in &r.items {
                        if let RunItem::CommentReference { .. } = it {
                            dst.inlines.push(InlineNode::Run(Run {
                                attrs: Vec::new(),
                                props: RunProps::default(),
                                items: vec![it.clone()],
                            }));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn merge_adjacent_plain_runs(nodes: Vec<InlineNode>) -> Vec<InlineNode> {
    let mut out: Vec<InlineNode> = Vec::with_capacity(nodes.len());
    for n in nodes {
        if let InlineNode::Run(r) = n {
            if let Some(InlineNode::Run(prev)) = out.last_mut() {
                if prev.props == r.props {
                    if let (Some(RunItem::Text(pt)), Some(RunItem::Text(rt))) =
                        (prev.items.last_mut(), r.items.first())
                    {
                        if r.items.len() == 1 {
                            pt.push_str(rt);
                            continue;
                        }
                    }
                }
            }
            out.push(InlineNode::Run(r));
        } else {
            out.push(n);
        }
    }
    out
}

fn make_inserted_node(
    txt: &str,
    rpr: &RunProps,
    opts: &CompareOptions,
    rev_id: &mut u64,
) -> InlineNode {
    let id = next_id(rev_id);
    InlineNode::Inserted {
        meta: RevisionMeta {
            id,
            author: opts.author.clone(),
            date: Some(opts.timestamp_utc.clone()),
            extra_attrs: Vec::new(),
            child_order: Vec::new(),
        },
        runs: vec![Run {
            attrs: Vec::new(),
            props: rpr.clone(),
            items: vec![RunItem::Text(txt.to_string())],
        }],
        residual: Vec::new(),
    }
}

fn make_deleted_node(
    txt: &str,
    rpr: &RunProps,
    opts: &CompareOptions,
    rev_id: &mut u64,
) -> InlineNode {
    let id = next_id(rev_id);
    InlineNode::Deleted {
        meta: RevisionMeta {
            id,
            author: opts.author.clone(),
            date: Some(opts.timestamp_utc.clone()),
            extra_attrs: Vec::new(),
            child_order: Vec::new(),
        },
        runs: vec![Run {
            attrs: Vec::new(),
            props: rpr.clone(),
            items: vec![RunItem::DeletedText(txt.to_string())],
        }],
        residual: Vec::new(),
    }
}

fn mark_block_deleted(
    blk: &Block,
    opts: &CompareOptions,
    rev_id: &mut u64,
    del_cnt: &mut usize,
) -> Block {
    match blk {
        Block::Paragraph(p) => {
            let txt = paragraph_plain_text(p);
            let mut np = p.clone();
            np.inlines.clear();
            if !txt.is_empty() {
                *del_cnt += 1;
                np.inlines
                    .push(make_deleted_node(&txt, &RunProps::default(), opts, rev_id));
            }
            preserve_original_markers(p, &mut np);
            np.recompute_summary_mask();
            Block::Paragraph(np)
        }
        Block::Table(t) => {
            let mut nt = t.clone();
            for row in &mut nt.rows {
                for cell in &mut row.cells {
                    cell.blocks = cell
                        .blocks
                        .iter()
                        .map(|b| mark_block_deleted(b, opts, rev_id, del_cnt))
                        .collect();
                }
            }
            nt.recompute_summary_mask();
            Block::Table(nt)
        }
        other => other.clone(),
    }
}

fn mark_block_inserted(
    blk: &Block,
    opts: &CompareOptions,
    rev_id: &mut u64,
    ins_cnt: &mut usize,
) -> Block {
    match blk {
        Block::Paragraph(p) => {
            let txt = paragraph_plain_text(p);
            let mut np = p.clone();
            np.inlines.clear();
            if !txt.is_empty() {
                *ins_cnt += 1;
                np.inlines
                    .push(make_inserted_node(&txt, &RunProps::default(), opts, rev_id));
            }
            preserve_original_markers(p, &mut np);
            np.recompute_summary_mask();
            Block::Paragraph(np)
        }
        Block::Table(t) => {
            let mut nt = t.clone();
            for row in &mut nt.rows {
                for cell in &mut row.cells {
                    cell.blocks = cell
                        .blocks
                        .iter()
                        .map(|b| mark_block_inserted(b, opts, rev_id, ins_cnt))
                        .collect();
                }
            }
            nt.recompute_summary_mask();
            Block::Table(nt)
        }
        other => other.clone(),
    }
}

fn next_id(rev_id: &mut u64) -> String {
    let v = *rev_id;
    *rev_id += 1;
    v.to_string()
}

pub fn tokenize_for_compare(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word_buf = String::new();
    let mut ws_buf = String::new();

    for ch in s.chars() {
        let u = ch as u32;
        let is_cjk = (0xAC00..=0xD7A3).contains(&u)
            || (0x3040..=0x30FF).contains(&u)
            || (0x4E00..=0x9FFF).contains(&u);
        if is_cjk {
            if !word_buf.is_empty() {
                out.push(std::mem::take(&mut word_buf));
            }
            if !ws_buf.is_empty() {
                out.push(std::mem::take(&mut ws_buf));
            }
            out.push(ch.to_string());
        } else if ch.is_whitespace() {
            if !word_buf.is_empty() {
                out.push(std::mem::take(&mut word_buf));
            }
            ws_buf.push(ch);
        } else if ch.is_ascii_punctuation() {
            if !word_buf.is_empty() {
                out.push(std::mem::take(&mut word_buf));
            }
            if !ws_buf.is_empty() {
                out.push(std::mem::take(&mut ws_buf));
            }
            out.push(ch.to_string());
        } else {
            if !ws_buf.is_empty() {
                out.push(std::mem::take(&mut ws_buf));
            }
            word_buf.push(ch);
        }
    }
    if !word_buf.is_empty() {
        out.push(word_buf);
    }
    if !ws_buf.is_empty() {
        out.push(ws_buf);
    }
    out
}

pub fn paragraph_plain_text(p: &Paragraph) -> String {
    let mut s = String::new();
    for node in &p.inlines {
        match node {
            InlineNode::Run(r) => {
                for it in &r.items {
                    match it {
                        RunItem::Text(t) => s.push_str(t),
                        RunItem::Tab => s.push('\t'),
                        RunItem::Break(_) => s.push('\n'),
                        _ => {}
                    }
                }
            }
            InlineNode::Inserted { runs, .. } | InlineNode::MovedTo { runs, .. } => {
                for r in runs {
                    for it in &r.items {
                        if let RunItem::Text(t) = it {
                            s.push_str(t);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    s
}

fn block_signature(blk: &Block) -> (u8, String) {
    match blk {
        Block::Paragraph(p) => (1, paragraph_plain_text(p)),
        Block::Table(t) => (2, format!("tbl:{}x{}", t.rows.len(), t.tbl_grid.len())),
        Block::Sdt(s) => (4, s.plain_text()),
        Block::Opaque(el) => (3, el.qname.clone()),
    }
}

fn budgeted_lcs_indices<T: PartialEq>(a: &[T], b: &[T], cell_budget: usize) -> Vec<(usize, usize)> {
    let mut prefix = 0usize;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < a.len()
        && prefix + suffix < b.len()
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut matches: Vec<(usize, usize)> = (0..prefix).map(|i| (i, i)).collect();
    let a_mid = &a[prefix..a.len() - suffix];
    let b_mid = &b[prefix..b.len() - suffix];

    if !a_mid.is_empty() && !b_mid.is_empty() {
        let cells = a_mid.len().saturating_mul(b_mid.len());
        if cells <= cell_budget.max(64) {
            let cols = b_mid.len() + 1;
            let mut dp = vec![0u32; (a_mid.len() + 1) * cols];
            for i in (0..a_mid.len()).rev() {
                for j in (0..b_mid.len()).rev() {
                    dp[i * cols + j] = if a_mid[i] == b_mid[j] {
                        dp[(i + 1) * cols + (j + 1)] + 1
                    } else {
                        dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                    };
                }
            }
            let mut i = 0usize;
            let mut j = 0usize;
            while i < a_mid.len() && j < b_mid.len() {
                if a_mid[i] == b_mid[j] {
                    matches.push((prefix + i, prefix + j));
                    i += 1;
                    j += 1;
                } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                    i += 1;
                } else {
                    j += 1;
                }
            }
        } else {
            let mut b_pos = 0usize;
            let window = 32usize;
            for (ai, av) in a_mid.iter().enumerate() {
                let end = (b_pos + window).min(b_mid.len());
                if let Some(rel) = b_mid[b_pos..end].iter().position(|bv| bv == av) {
                    let bj = b_pos + rel;
                    matches.push((prefix + ai, prefix + bj));
                    b_pos = bj + 1;
                }
            }
        }
    }

    for s in 0..suffix {
        matches.push((a.len() - suffix + s, b.len() - suffix + s));
    }
    matches
}
