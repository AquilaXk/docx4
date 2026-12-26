// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-DOC]` flat character-position (`CP`) stream reconstructor: paragraphs (`0x0D`),
//! nested tables (`0x07` + `itap` + `sprmTDefTable` + cell shading/borders/merges),
//! fields (`0x13`/`0x14`/`0x15`), footnotes/endnotes, comments with real authors,
//! 6-slot `PlcfHdd` headers/footers, and textbox stories (`PlcfTxbxTxt`).

use crate::bookmarks_fields_shapes::parse_comment_metadata;
use crate::fib::WordFib;
use crate::fkp_styles_lists::{resolve_style_pap_chp, DocStyleEntry, FcChpRun, FcPapRun};
use crate::piece_table::DecodedCharStream;
use crate::sprm::{DocChpProps, DocPapProps};
use crate::sprm_extended::{
    decode_chp_symbol_and_underline, decode_paragraph_borders_and_tabs, decode_table_row_props,
    DocBorderBox, DocShading, DocTabStop, DocTableCellProps, DocTableRowProps,
};

/// Inline content element inside a reconstructed CFBF binary paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocInline {
    Text {
        text: String,
        chp: DocChpProps,
    },
    Tab(DocChpProps),
    LineBreak(DocChpProps),
    PageBreak,
    Field {
        instruction: String,
        cached_result: String,
        chp: DocChpProps,
    },
    FootnoteRef(i32),
    EndnoteRef(i32),
    CommentRef(i32),
    PictureBlip(usize),
}

/// Reconstructed paragraph with resolved style, PAP properties, borders/tabs, and inlines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocParagraph {
    pub style_id: Option<String>,
    pub pap: DocPapProps,
    pub para_mark_chp: Option<DocChpProps>,
    pub inlines: Vec<DocInline>,
    pub borders: DocBorderBox,
    pub tabs: Vec<DocTabStop>,
    pub cp_start: u32,
    pub cp_end: u32,
}

/// Reconstructed table cell with width, merge flags, vertical alignment, borders, and shading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocTableCell {
    pub width_twip: i32,
    pub blocks: Vec<DocBlock>,
    pub grid_span: u32,
    pub v_merge_restart: bool,
    pub v_merge_cont: bool,
    pub v_align: &'static str,
    pub shading: Option<DocShading>,
    pub borders: DocBorderBox,
}

/// Reconstructed table row with row-level formatting and cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocTableRow {
    pub cant_split: bool,
    pub is_header: bool,
    pub row_height_twip: i32,
    pub row_height_exact: bool,
    pub left_indent_twip: i32,
    pub table_borders: DocBorderBox,
    pub cells: Vec<DocTableCell>,
}

/// Reconstructed nested or top-level CFBF binary table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocTable {
    pub rows: Vec<DocTableRow>,
}

/// Block-level element (paragraph or table) inside any CFBF binary story.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum DocBlock {
    Paragraph(DocParagraph),
    Table(DocTable),
}

/// Footnote, endnote, or comment story item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocNoteItem {
    pub id: i32,
    pub author: Option<String>,
    pub blocks: Vec<DocBlock>,
}

/// All reconstructed stories from a `[MS-DOC]` binary document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconstructedStories {
    pub main_blocks: Vec<DocBlock>,
    pub header_blocks: Vec<DocBlock>,
    pub footer_blocks: Vec<DocBlock>,
    pub first_header_blocks: Vec<DocBlock>,
    pub first_footer_blocks: Vec<DocBlock>,
    pub even_header_blocks: Vec<DocBlock>,
    pub even_footer_blocks: Vec<DocBlock>,
    pub textbox_blocks: Vec<DocBlock>,
    pub footnotes: Vec<DocNoteItem>,
    pub endnotes: Vec<DocNoteItem>,
    pub comments: Vec<DocNoteItem>,
}

fn lookup_pap_for_fc(paps: &[FcPapRun], fc: u32) -> Option<&FcPapRun> {
    let idx = paps.partition_point(|r| r.fc_end <= fc);
    paps.get(idx).filter(|r| fc >= r.fc_start && fc < r.fc_end)
}

fn lookup_chp_for_fc(chps: &[FcChpRun], fc: u32) -> Option<&FcChpRun> {
    let idx = chps.partition_point(|r| r.fc_end <= fc);
    chps.get(idx).filter(|r| fc >= r.fc_start && fc < r.fc_end)
}

fn parse_plc_cp_boundaries(slice: Option<&[u8]>, elem_size: usize) -> Vec<u32> {
    let s = match slice {
        Some(v) if v.len() >= 8 && (v.len() - 4) % (4 + elem_size) == 0 => v,
        _ => return Vec::new(),
    };
    let n = ((s.len() - 4) / (4 + elem_size)).min(65_536);
    let mut cps = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let o = i * 4;
        cps.push(u32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]));
    }
    cps
}

/// Reconstructs main body, headers/footers (default/first/even), footnotes, endnotes, comments, and textboxes.
pub(crate) fn reconstruct_all_stories(
    stream: &DecodedCharStream,
    table_stream: &[u8],
    fib: &WordFib,
    chps: &[FcChpRun],
    paps: &[FcPapRun],
    styles: &[DocStyleEntry],
    num_blips: usize,
) -> ReconstructedStories {
    let ftn_ref_cps = parse_plc_cp_boundaries(fib.fc_lcb.plcffnd_ref.slice(table_stream), 2);
    let ftn_txt_cps = parse_plc_cp_boundaries(fib.fc_lcb.plcffnd_txt.slice(table_stream), 0);
    let edn_ref_cps = parse_plc_cp_boundaries(fib.fc_lcb.plcfend_ref.slice(table_stream), 2);
    let edn_txt_cps = parse_plc_cp_boundaries(fib.fc_lcb.plcfend_txt.slice(table_stream), 0);
    let atn_ref_cps = parse_plc_cp_boundaries(fib.fc_lcb.plcfand_ref.slice(table_stream), 30);
    let atn_txt_cps = parse_plc_cp_boundaries(fib.fc_lcb.plcfand_txt.slice(table_stream), 0);
    let hdd_cps = parse_plc_cp_boundaries(fib.fc_lcb.plcfhdd.slice(table_stream), 0);
    let comment_metas = parse_comment_metadata(table_stream, fib);

    let mut ctx = StoryBuildCtx {
        chps,
        paps,
        styles,
        ftn_ref_cps: &ftn_ref_cps,
        edn_ref_cps: &edn_ref_cps,
        atn_ref_cps: &atn_ref_cps,
        next_auto_ftn: 1,
        next_blip: 1,
        num_blips,
    };

    let ccp_main = if fib.cp_counts.ccp_text > 0 {
        fib.cp_counts.ccp_text
    } else {
        stream.chars.len() as u32
    };
    let main_blocks = parse_cp_span_into_blocks(stream, 0, ccp_main, &mut ctx, 1);

    let ftn_base = ccp_main;
    let hdd_base = ftn_base.saturating_add(fib.cp_counts.ccp_ftn);
    let atn_base = hdd_base
        .saturating_add(fib.cp_counts.ccp_hdd)
        .saturating_add(fib.cp_counts.ccp_mcr);
    let edn_base = atn_base.saturating_add(fib.cp_counts.ccp_atn);
    let txbx_base = edn_base.saturating_add(fib.cp_counts.ccp_edn);

    let footnotes = collect_note_story(stream, ftn_base, &ftn_txt_cps, None, &mut ctx);
    let endnotes = collect_note_story(stream, edn_base, &edn_txt_cps, None, &mut ctx);
    let author_names: Vec<String> = comment_metas.into_iter().map(|m| m.author).collect();
    let comments = collect_note_story(
        stream,
        atn_base,
        &atn_txt_cps,
        Some(&author_names),
        &mut ctx,
    );

    let (even_hdr, odd_hdr, even_ftr, odd_ftr, first_hdr, first_ftr) =
        extract_header_footer_slots(stream, hdd_base, &hdd_cps, fib.cp_counts.ccp_hdd, &mut ctx);

    let textbox_blocks = if fib.cp_counts.ccp_txbx > 1 {
        parse_cp_span_into_blocks(stream, txbx_base, fib.cp_counts.ccp_txbx, &mut ctx, 1)
    } else {
        Vec::new()
    };

    ReconstructedStories {
        main_blocks,
        header_blocks: odd_hdr,
        footer_blocks: odd_ftr,
        first_header_blocks: first_hdr,
        first_footer_blocks: first_ftr,
        even_header_blocks: even_hdr,
        even_footer_blocks: even_ftr,
        textbox_blocks,
        footnotes,
        endnotes,
        comments,
    }
}

fn collect_note_story(
    stream: &DecodedCharStream,
    base_cp: u32,
    cps: &[u32],
    authors: Option<&[String]>,
    ctx: &mut StoryBuildCtx<'_>,
) -> Vec<DocNoteItem> {
    let mut out = Vec::new();
    for (idx, pair) in cps.windows(2).enumerate() {
        if pair[1] > pair[0] {
            let blks = parse_cp_span_into_blocks(
                stream,
                base_cp.saturating_add(pair[0]),
                (pair[1] - pair[0]).saturating_sub(1),
                ctx,
                1,
            );
            if !blks.is_empty() {
                let author = authors.map(|list| {
                    list.get(idx)
                        .cloned()
                        .unwrap_or_else(|| "Reviewer".to_string())
                });
                out.push(DocNoteItem {
                    id: (idx + 1) as i32,
                    author,
                    blocks: blks,
                });
            }
        }
    }
    out
}

#[allow(clippy::type_complexity)]
fn extract_header_footer_slots(
    stream: &DecodedCharStream,
    hdd_base: u32,
    hdd_cps: &[u32],
    ccp_hdd: u32,
    ctx: &mut StoryBuildCtx<'_>,
) -> (
    Vec<DocBlock>,
    Vec<DocBlock>,
    Vec<DocBlock>,
    Vec<DocBlock>,
    Vec<DocBlock>,
    Vec<DocBlock>,
) {
    if ccp_hdd == 0 || hdd_cps.len() < 8 {
        return (
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
    }
    let read_slot = |slot: usize, c: &mut StoryBuildCtx<'_>| -> Vec<DocBlock> {
        if slot + 1 < hdd_cps.len() && hdd_cps[slot + 1] > hdd_cps[slot] {
            parse_cp_span_into_blocks(
                stream,
                hdd_base.saturating_add(hdd_cps[slot]),
                (hdd_cps[slot + 1] - hdd_cps[slot]).saturating_sub(1),
                c,
                1,
            )
        } else {
            Vec::new()
        }
    };
    let even_hdr = read_slot(6, ctx);
    let odd_hdr = read_slot(7, ctx);
    let even_ftr = read_slot(8, ctx);
    let odd_ftr = read_slot(9, ctx);
    let first_hdr = read_slot(10, ctx);
    let first_ftr = read_slot(11, ctx);
    (even_hdr, odd_hdr, even_ftr, odd_ftr, first_hdr, first_ftr)
}

struct StoryBuildCtx<'a> {
    chps: &'a [FcChpRun],
    paps: &'a [FcPapRun],
    styles: &'a [DocStyleEntry],
    ftn_ref_cps: &'a [u32],
    edn_ref_cps: &'a [u32],
    atn_ref_cps: &'a [u32],
    next_auto_ftn: i32,
    next_blip: usize,
    num_blips: usize,
}

#[derive(Clone)]
struct RawParaRecord {
    style_id: Option<String>,
    pap: DocPapProps,
    para_mark_chp: Option<DocChpProps>,
    inlines: Vec<DocInline>,
    borders: DocBorderBox,
    tabs: Vec<DocTabStop>,
    row_props: Option<DocTableRowProps>,
    cp_start: u32,
    cp_end: u32,
    ended_with_cell_mark: bool,
}

fn parse_cp_span_into_blocks(
    stream: &DecodedCharStream,
    cp_start: u32,
    cp_len: u32,
    ctx: &mut StoryBuildCtx<'_>,
    target_table_depth: u32,
) -> Vec<DocBlock> {
    let start = (cp_start as usize).min(stream.chars.len());
    let end = start
        .saturating_add(cp_len as usize)
        .min(stream.chars.len());
    if end <= start {
        return Vec::new();
    }

    let mut raw_paras: Vec<RawParaRecord> = Vec::new();
    let mut i = start;
    while i < end {
        let (p_end, term_ch) = scan_paragraph_end(stream, i, end);
        let term_fc = stream
            .char_fcs
            .get(p_end.min(end - 1))
            .copied()
            .unwrap_or(0);
        let pap_run = lookup_pap_for_fc(ctx.paps, term_fc);
        let base_istd = pap_run.map(|r| r.istd).unwrap_or(0);
        let (style_id, mut pap, base_chp) = resolve_style_pap_chp(ctx.styles, base_istd);

        let mut borders = DocBorderBox::default();
        let mut tabs = Vec::new();
        let mut row_props = None;
        if let Some(pr) = pap_run {
            pap.apply_grpprl(&pr.grpprl);
            let (b, t) = decode_paragraph_borders_and_tabs(&pr.grpprl);
            borders = b;
            tabs = t;
            if pap.is_table_row_end {
                row_props = Some(decode_table_row_props(&pr.grpprl));
            }
        }
        if let Some(prm_grp) = stream.prm_grpprl_for_cp(p_end as u32) {
            pap.apply_grpprl(prm_grp);
        }
        if term_ch == '\u{0007}' && !pap.in_table {
            pap.in_table = true;
            if pap.table_depth == 0 {
                pap.table_depth = 1;
            }
        }

        let inlines = decode_paragraph_inlines(stream, i, p_end, &base_chp, ctx);
        let para_mark_chp = lookup_chp_for_fc(ctx.chps, term_fc).and_then(|cr| {
            let mut mchp = base_chp.clone();
            mchp.apply_grpprl(&cr.grpprl);
            if inlines.is_empty() || mchp != base_chp {
                Some(mchp)
            } else {
                None
            }
        });
        raw_paras.push(RawParaRecord {
            style_id,
            pap,
            para_mark_chp,
            inlines,
            borders,
            tabs,
            row_props,
            cp_start: i as u32,
            cp_end: p_end as u32,
            ended_with_cell_mark: term_ch == '\u{0007}',
        });

        if term_ch == '\u{000C}' && p_end > i {
            raw_paras.push(make_page_break_record(p_end as u32));
        }
        i = (p_end + 1).min(end);
    }

    fold_tables_at_depth(&raw_paras, target_table_depth)
}

fn scan_paragraph_end(stream: &DecodedCharStream, start: usize, end: usize) -> (usize, char) {
    let mut p_end = start;
    let mut term_ch = '\r';
    let mut field_depth = 0usize;
    while p_end < end {
        let ch = stream.chars[p_end];
        if ch == '\u{0013}' {
            field_depth += 1;
        } else if ch == '\u{0015}' {
            field_depth = field_depth.saturating_sub(1);
        } else if field_depth == 0 && (ch == '\r' || ch == '\u{0007}' || ch == '\u{000C}') {
            term_ch = ch;
            break;
        }
        p_end += 1;
    }
    (p_end, term_ch)
}

fn make_page_break_record(cp: u32) -> RawParaRecord {
    RawParaRecord {
        style_id: None,
        pap: DocPapProps::default(),
        para_mark_chp: None,
        inlines: vec![DocInline::PageBreak],
        borders: DocBorderBox::default(),
        tabs: Vec::new(),
        row_props: None,
        cp_start: cp,
        cp_end: cp,
        ended_with_cell_mark: false,
    }
}

fn raw_to_doc_paragraph(rp: &RawParaRecord) -> DocBlock {
    DocBlock::Paragraph(DocParagraph {
        style_id: rp.style_id.clone(),
        pap: rp.pap.clone(),
        para_mark_chp: rp.para_mark_chp.clone(),
        inlines: rp.inlines.clone(),
        borders: rp.borders.clone(),
        tabs: rp.tabs.clone(),
        cp_start: rp.cp_start,
        cp_end: rp.cp_end,
    })
}

fn build_row_from_cells(
    cur_row_cells: &mut Vec<Vec<RawParaRecord>>,
    rp: &RawParaRecord,
    depth: u32,
) -> DocTableRow {
    let n_cells = cur_row_cells.len();
    let default_w = (9360 / (n_cells.max(1) as i32)).max(720);
    let row_props = rp.row_props.as_ref();
    let cell_specs: &[DocTableCellProps] = row_props.map(|r| r.cells.as_slice()).unwrap_or(&[]);

    let mut built_cells = Vec::with_capacity(n_cells);
    for (ci, c_paras) in cur_row_cells.drain(..).enumerate() {
        let spec = cell_specs.get(ci);
        let w = spec
            .map(|s| s.width_twip)
            .or_else(|| rp.pap.cell_widths_twip.get(ci).copied())
            .unwrap_or(default_w);
        let cell_blocks = fold_tables_at_depth(&c_paras, depth + 1);
        built_cells.push(DocTableCell {
            width_twip: w,
            blocks: cell_blocks,
            grid_span: 1,
            v_merge_restart: spec.map(|s| s.v_merge_restart).unwrap_or(false),
            v_merge_cont: spec.map(|s| s.v_merge_cont).unwrap_or(false),
            v_align: spec.map(|s| s.v_align).unwrap_or("top"),
            shading: spec.and_then(|s| s.shading.clone()),
            borders: spec.map(|s| s.borders.clone()).unwrap_or_default(),
        });
    }
    DocTableRow {
        cant_split: rp.pap.row_cant_split,
        is_header: rp.pap.row_is_header,
        row_height_twip: row_props.map(|r| r.row_height_twip).unwrap_or(0),
        row_height_exact: row_props.map(|r| r.row_height_exact).unwrap_or(false),
        left_indent_twip: row_props.map(|r| r.left_indent_twip).unwrap_or(0),
        table_borders: row_props
            .map(|r| r.table_borders.clone())
            .unwrap_or_default(),
        cells: built_cells,
    }
}

fn fold_tables_at_depth(paras: &[RawParaRecord], depth: u32) -> Vec<DocBlock> {
    if depth > 6 {
        return paras.iter().map(raw_to_doc_paragraph).collect();
    }
    let mut blocks = Vec::new();
    let mut idx = 0usize;
    while idx < paras.len() {
        if !paras[idx].pap.in_table || paras[idx].pap.table_depth < depth {
            blocks.push(raw_to_doc_paragraph(&paras[idx]));
            idx += 1;
            continue;
        }
        let mut rows: Vec<DocTableRow> = Vec::new();
        let mut cur_row_cells: Vec<Vec<RawParaRecord>> = Vec::new();
        let mut cur_cell: Vec<RawParaRecord> = Vec::new();

        while idx < paras.len() && paras[idx].pap.in_table && paras[idx].pap.table_depth >= depth {
            let rp = &paras[idx];
            idx += 1;
            if rp.pap.table_depth == depth && rp.pap.is_table_row_end {
                if !cur_cell.is_empty() {
                    cur_row_cells.push(std::mem::take(&mut cur_cell));
                }
                if !cur_row_cells.is_empty() {
                    rows.push(build_row_from_cells(&mut cur_row_cells, rp, depth));
                }
            } else if rp.pap.table_depth == depth && rp.ended_with_cell_mark {
                cur_cell.push(rp.clone());
                cur_row_cells.push(std::mem::take(&mut cur_cell));
            } else {
                cur_cell.push(rp.clone());
            }
        }

        if !cur_cell.is_empty() {
            cur_row_cells.push(cur_cell);
        }
        if !cur_row_cells.is_empty() {
            let dummy_rp = make_page_break_record(0);
            rows.push(build_row_from_cells(&mut cur_row_cells, &dummy_rp, depth));
        }
        if !rows.is_empty() {
            blocks.push(DocBlock::Table(DocTable { rows }));
        }
    }
    blocks
}

fn decode_paragraph_inlines(
    stream: &DecodedCharStream,
    p_start: usize,
    p_end: usize,
    base_chp: &DocChpProps,
    ctx: &mut StoryBuildCtx<'_>,
) -> Vec<DocInline> {
    let mut out = Vec::new();
    let mut cur_text = String::new();
    let mut cur_chp = base_chp.clone();

    let mut pos = p_start;
    while pos < p_end {
        let ch = stream.chars[pos];
        let fc = stream.char_fcs.get(pos).copied().unwrap_or(0);
        let mut chp = base_chp.clone();
        let mut sym_char: Option<char> = None;
        if let Some(cr) = lookup_chp_for_fc(ctx.chps, fc) {
            chp.apply_grpprl(&cr.grpprl);
            let (sym, _, _) = decode_chp_symbol_and_underline(&cr.grpprl);
            if let Some(sr) = sym {
                sym_char = char::from_u32(sr.char_code as u32);
            }
        }
        if let Some(prm_grp) = stream.prm_grpprl_for_cp(pos as u32) {
            chp.apply_grpprl(prm_grp);
        }
        if chp.is_deleted || chp.vanish {
            pos += 1;
            continue;
        }
        if ch == '\u{0028}' && chp.special_char {
            if let Some(sc) = sym_char {
                push_styled_char(&mut out, &mut cur_text, &mut cur_chp, sc, chp);
                pos += 1;
                continue;
            }
        }
        pos = dispatch_inline_char(
            stream,
            pos,
            p_end,
            ch,
            chp,
            ctx,
            &mut out,
            &mut cur_text,
            &mut cur_chp,
        );
    }
    flush_inline_text(&mut out, &mut cur_text, &cur_chp);
    out
}

fn flush_inline_text(out: &mut Vec<DocInline>, txt: &mut String, chp: &DocChpProps) {
    if !txt.is_empty() {
        out.push(DocInline::Text {
            text: std::mem::take(txt),
            chp: chp.clone(),
        });
    }
}

fn push_styled_char(
    out: &mut Vec<DocInline>,
    cur_text: &mut String,
    cur_chp: &mut DocChpProps,
    c: char,
    chp: DocChpProps,
) {
    if cur_text.is_empty() {
        *cur_chp = chp;
    } else if *cur_chp != chp {
        flush_inline_text(out, cur_text, cur_chp);
        *cur_chp = chp;
    }
    cur_text.push(c);
}

#[allow(clippy::too_many_arguments)]
fn dispatch_inline_char(
    stream: &DecodedCharStream,
    pos: usize,
    p_end: usize,
    ch: char,
    chp: DocChpProps,
    ctx: &mut StoryBuildCtx<'_>,
    out: &mut Vec<DocInline>,
    cur_text: &mut String,
    cur_chp: &mut DocChpProps,
) -> usize {
    match ch {
        '\u{0013}' => {
            flush_inline_text(out, cur_text, cur_chp);
            let (instr, res, next_pos) = consume_field(stream, pos, p_end);
            out.push(DocInline::Field {
                instruction: instr,
                cached_result: res,
                chp,
            });
            return next_pos;
        }
        '\t' => {
            flush_inline_text(out, cur_text, cur_chp);
            out.push(DocInline::Tab(chp));
        }
        '\u{000B}' => {
            flush_inline_text(out, cur_text, cur_chp);
            out.push(DocInline::LineBreak(chp));
        }
        '\u{000C}' => {
            flush_inline_text(out, cur_text, cur_chp);
            out.push(DocInline::PageBreak);
        }
        '\u{0002}' if chp.special_char => {
            flush_inline_text(out, cur_text, cur_chp);
            emit_note_ref(pos as u32, ctx, out);
        }
        '\u{0005}' if chp.special_char => {
            flush_inline_text(out, cur_text, cur_chp);
            let id = ctx
                .atn_ref_cps
                .iter()
                .position(|&c| c == pos as u32)
                .map(|i| (i + 1) as i32)
                .unwrap_or(1);
            out.push(DocInline::CommentRef(id));
        }
        '\u{0001}' | '\u{0008}' if chp.special_char => {
            flush_inline_text(out, cur_text, cur_chp);
            if ctx.next_blip <= ctx.num_blips {
                out.push(DocInline::PictureBlip(ctx.next_blip));
                ctx.next_blip += 1;
            }
        }
        c if (c as u32) < 0x20 => {}
        c => push_styled_char(out, cur_text, cur_chp, c, chp),
    }
    pos + 1
}

fn emit_note_ref(cp_u32: u32, ctx: &mut StoryBuildCtx<'_>, out: &mut Vec<DocInline>) {
    if let Some(idx) = ctx.edn_ref_cps.iter().position(|&c| c == cp_u32) {
        out.push(DocInline::EndnoteRef((idx + 1) as i32));
    } else if let Some(idx) = ctx.ftn_ref_cps.iter().position(|&c| c == cp_u32) {
        out.push(DocInline::FootnoteRef((idx + 1) as i32));
    } else {
        let id = ctx.next_auto_ftn;
        ctx.next_auto_ftn += 1;
        out.push(DocInline::FootnoteRef(id));
    }
}

fn consume_field(
    stream: &DecodedCharStream,
    start: usize,
    limit: usize,
) -> (String, String, usize) {
    let mut depth = 0usize;
    let mut in_result = false;
    let mut instr = String::new();
    let mut result = String::new();
    let mut i = start;

    while i < limit {
        let ch = stream.chars[i];
        if ch == '\u{0013}' {
            depth += 1;
            if depth > 1 && in_result {
                let (_, sub_res, nxt) = consume_field(stream, i, limit);
                result.push_str(&sub_res);
                i = nxt;
                depth -= 1;
                continue;
            }
        } else if ch == '\u{0014}' && depth == 1 {
            in_result = true;
        } else if ch == '\u{0015}' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return (instr.trim().to_string(), result, i + 1);
            }
        } else if (ch as u32) >= 0x20 || ch == '\t' {
            if in_result {
                result.push(ch);
            } else {
                instr.push(ch);
            }
        }
        i += 1;
    }
    (instr.trim().to_string(), result, limit)
}
