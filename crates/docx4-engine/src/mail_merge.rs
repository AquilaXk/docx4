// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_formats::TabularSheet;
use docx4_model::{
    Block, Body, CellVAlign, InlineNode, Paragraph, Run, RunItem, RunProps, SectPr,
    SectionBreakKind, Table, TableCell, TableRow, WordDocument,
};
use docx4_units::Twip;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopePreset {
    Com10,
    Com9,
    Monarch,
    Dl,
    C4,
    C5,
    C6,
    B5,
}

impl EnvelopePreset {
    pub const ALL: [Self; 8] = [
        Self::Com10,
        Self::Com9,
        Self::Monarch,
        Self::Dl,
        Self::C4,
        Self::C5,
        Self::C6,
        Self::B5,
    ];

    pub(crate) fn dimensions_twip(self) -> (Twip, Twip) {
        match self {
            Self::Com10 => (Twip(13680), Twip(5940)),
            Self::Com9 => (Twip(12780), Twip(5580)),
            Self::Monarch => (Twip(10800), Twip(5580)),
            Self::Dl => (Twip(12472), Twip(6236)),
            Self::C4 => (Twip(18369), Twip(12983)),
            Self::C5 => (Twip(12983), Twip(9184)),
            Self::C6 => (Twip(9184), Twip(6463)),
            Self::B5 => (Twip(14173), Twip(9978)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelSheetPreset {
    Avery5160,
    Avery5161,
    Avery5162,
    Avery5163,
    Avery5164,
    Avery5167,
    Avery5395,
    IsoL7160,
    IsoL7163,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelGeometry {
    pub cols: usize,
    pub rows: usize,
    pub label_width_twip: i32,
    pub label_height_twip: i32,
    pub h_pitch_twip: i32,
}

impl LabelSheetPreset {
    pub const ALL: [Self; 9] = [
        Self::Avery5160,
        Self::Avery5161,
        Self::Avery5162,
        Self::Avery5163,
        Self::Avery5164,
        Self::Avery5167,
        Self::Avery5395,
        Self::IsoL7160,
        Self::IsoL7163,
    ];

    pub fn geometry(self) -> LabelGeometry {
        match self {
            Self::Avery5160 => LabelGeometry {
                cols: 3,
                rows: 10,
                label_width_twip: 3780,
                label_height_twip: 1440,
                h_pitch_twip: 3960,
            },
            Self::Avery5161 => LabelGeometry {
                cols: 2,
                rows: 10,
                label_width_twip: 5760,
                label_height_twip: 1440,
                h_pitch_twip: 6030,
            },
            Self::Avery5162 => LabelGeometry {
                cols: 2,
                rows: 7,
                label_width_twip: 5760,
                label_height_twip: 1920,
                h_pitch_twip: 6030,
            },
            Self::Avery5163 => LabelGeometry {
                cols: 2,
                rows: 5,
                label_width_twip: 5760,
                label_height_twip: 2880,
                h_pitch_twip: 6030,
            },
            Self::Avery5164 => LabelGeometry {
                cols: 2,
                rows: 3,
                label_width_twip: 5760,
                label_height_twip: 4800,
                h_pitch_twip: 6030,
            },
            Self::Avery5167 => LabelGeometry {
                cols: 4,
                rows: 20,
                label_width_twip: 2520,
                label_height_twip: 720,
                h_pitch_twip: 2970,
            },
            Self::Avery5395 => LabelGeometry {
                cols: 2,
                rows: 4,
                label_width_twip: 4860,
                label_height_twip: 3360,
                h_pitch_twip: 5400,
            },
            Self::IsoL7160 => LabelGeometry {
                cols: 3,
                rows: 7,
                label_width_twip: 3600,
                label_height_twip: 2160,
                h_pitch_twip: 3744,
            },
            Self::IsoL7163 => LabelGeometry {
                cols: 2,
                rows: 7,
                label_width_twip: 5620,
                label_height_twip: 2160,
                h_pitch_twip: 5760,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct MailMergeResult {
    pub merged_document: WordDocument,
    pub per_record_documents: Vec<WordDocument>,
    pub records_emitted: usize,
    pub records_skipped: usize,
}

pub fn execute_mail_merge(template: &WordDocument, sheet: &TabularSheet) -> MailMergeResult {
    let records = sheet.record_maps();
    let mut per_doc = Vec::new();
    let mut combined_blocks: Vec<Block> = Vec::new();
    let mut cursor = 0usize;
    let mut seq_num = 0usize;
    let mut skipped = 0usize;

    while cursor < records.len() {
        let rec_idx = cursor;
        let mut local_cursor = cursor;
        let mut skip_this = false;
        let mut evaluated_blocks = Vec::new();

        for blk in &template.body.blocks {
            let b = eval_block_for_record(
                blk,
                &records,
                &mut local_cursor,
                rec_idx + 1,
                seq_num + 1,
                &mut skip_this,
            );
            if skip_this {
                break;
            }
            evaluated_blocks.push(b);
        }

        if skip_this {
            skipped += 1;
            cursor += 1;
            continue;
        }

        seq_num += 1;
        let mut single = template.clone();
        single.body.blocks = evaluated_blocks.clone();
        per_doc.push(single);

        if !combined_blocks.is_empty() {
            let mut sep_p = Paragraph::default();
            sep_p.props.present = true;
            let mut sect = template
                .body
                .final_sect_pr
                .clone()
                .unwrap_or_else(default_letter_sect);
            sect.break_kind = SectionBreakKind::NextPage;
            sep_p.props.sect_pr = Some(sect);
            sep_p.recompute_summary_mask();
            combined_blocks.push(Block::Paragraph(sep_p));
        }
        combined_blocks.extend(evaluated_blocks);
        cursor = local_cursor + 1;
    }

    let mut merged = template.clone();
    merged.body = Body {
        attrs: template.body.attrs.clone(),
        blocks: combined_blocks,
        final_sect_pr: template.body.final_sect_pr.clone(),
    };

    MailMergeResult {
        merged_document: merged,
        per_record_documents: per_doc,
        records_emitted: seq_num,
        records_skipped: skipped,
    }
}

pub fn build_envelope_document(
    base: &WordDocument,
    preset: EnvelopePreset,
    return_address: &str,
    delivery_address: &str,
) -> WordDocument {
    let (w, h) = preset.dimensions_twip();
    let mut doc = base.clone();
    let mut blocks = Vec::new();
    for line in return_address.lines() {
        blocks.push(Block::Paragraph(make_plain_para(line, 0)));
    }
    blocks.push(Block::Paragraph(make_plain_para("", 0)));
    for line in delivery_address.lines() {
        blocks.push(Block::Paragraph(make_plain_para(line, (w.0 / 2).max(1440))));
    }
    let mut sect = doc
        .body
        .final_sect_pr
        .clone()
        .unwrap_or_else(default_letter_sect);
    sect.page_width = w;
    sect.page_height = h;
    doc.body.blocks = blocks;
    doc.body.final_sect_pr = Some(sect);
    doc
}

pub fn build_mailing_labels_document(
    base: &WordDocument,
    preset: LabelSheetPreset,
    cell_template: &str,
    sheet: &TabularSheet,
) -> WordDocument {
    let geom = preset.geometry();
    let records = sheet.record_maps();
    let mut doc = base.clone();
    let mut blocks = Vec::new();
    let per_page = geom.cols * geom.rows;
    let mut rec_ptr = 0usize;
    let mut seq = 1usize;

    while rec_ptr < records.len() {
        let mut tbl = Table {
            tbl_grid: vec![Twip(geom.label_width_twip); geom.cols],
            ..Table::default()
        };
        for _r in 0..geom.rows {
            let mut tr = TableRow {
                cant_split: true,
                ..TableRow::default()
            };
            for _c in 0..geom.cols {
                let mut cell_blocks = Vec::new();
                while rec_ptr < records.len() {
                    let mut skip = false;
                    let mut local_c = rec_ptr;
                    let rendered = expand_merge_tokens_in_str(
                        cell_template,
                        &records,
                        &mut local_c,
                        rec_ptr + 1,
                        seq,
                        &mut skip,
                    );
                    rec_ptr = local_c + 1;
                    if skip {
                        continue;
                    }
                    seq += 1;
                    for ln in rendered.lines() {
                        cell_blocks.push(Block::Paragraph(make_plain_para(ln, 0)));
                    }
                    break;
                }
                if cell_blocks.is_empty() {
                    cell_blocks.push(Block::Paragraph(make_plain_para("", 0)));
                }
                tr.cells.push(TableCell {
                    attrs: Vec::new(),
                    tc_pr: None,
                    width_twip: Some(Twip(geom.label_width_twip)),
                    shading_fill_hex: None,
                    grid_span: 1,
                    v_merge: None,
                    v_align: CellVAlign::Center,
                    blocks: cell_blocks,
                });
            }
            tbl.rows.push(tr);
        }
        tbl.recompute_summary_mask();
        blocks.push(Block::Table(tbl));
        if rec_ptr < records.len() && per_page > 0 {
            let mut brk = Paragraph::default();
            brk.props.present = true;
            brk.props.page_break_before = Some(true);
            brk.recompute_summary_mask();
            blocks.push(Block::Paragraph(brk));
        }
    }
    doc.body.blocks = blocks;
    doc
}

fn default_letter_sect() -> SectPr {
    SectPr::default()
}

fn make_plain_para(text: &str, indent_left: i32) -> Paragraph {
    let mut p = Paragraph::default();
    if indent_left > 0 {
        p.props.present = true;
        p.props.indent_left = Some(Twip(indent_left));
    }
    p.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: RunProps::default(),
        items: vec![RunItem::Text(text.to_string())],
    }));
    p.recompute_summary_mask();
    p
}

fn eval_block_for_record(
    blk: &Block,
    records: &[BTreeMap<String, String>],
    cursor: &mut usize,
    rec_no: usize,
    seq_no: usize,
    skip_out: &mut bool,
) -> Block {
    match blk {
        Block::Paragraph(p) => {
            let mut np = p.clone();
            let mut new_inlines = Vec::with_capacity(p.inlines.len());
            for node in &p.inlines {
                match node {
                    InlineNode::Run(r) => {
                        let mut nr = r.clone();
                        for it in &mut nr.items {
                            if let RunItem::Text(t) = it {
                                *t = expand_merge_tokens_in_str(
                                    t, records, cursor, rec_no, seq_no, skip_out,
                                );
                                if *skip_out {
                                    return Block::Paragraph(np);
                                }
                            }
                        }
                        new_inlines.push(InlineNode::Run(nr));
                    }
                    InlineNode::SimpleField(fld) => {
                        let val = evaluate_field_instruction(
                            &fld.instr, records, cursor, rec_no, seq_no, skip_out,
                        );
                        new_inlines.push(InlineNode::Run(Run {
                            attrs: Vec::new(),
                            props: fld
                                .children
                                .iter()
                                .find_map(|c| match c {
                                    InlineNode::Run(r) => Some(r.props.clone()),
                                    _ => None,
                                })
                                .unwrap_or_default(),
                            items: vec![RunItem::Text(val)],
                        }));
                        if *skip_out {
                            return Block::Paragraph(np);
                        }
                    }
                    InlineNode::Opaque(el) if el.local_name() == "fldSimple" => {
                        let instr = el.attr("w:instr").unwrap_or("");
                        let val = evaluate_field_instruction(
                            instr, records, cursor, rec_no, seq_no, skip_out,
                        );
                        new_inlines.push(InlineNode::Run(Run {
                            attrs: Vec::new(),
                            props: RunProps::default(),
                            items: vec![RunItem::Text(val)],
                        }));
                        if *skip_out {
                            return Block::Paragraph(np);
                        }
                    }
                    other => new_inlines.push(other.clone()),
                }
            }
            np.inlines = new_inlines;
            np.recompute_summary_mask();
            Block::Paragraph(np)
        }
        Block::Table(t) => {
            let mut nt = t.clone();
            for row in &mut nt.rows {
                for cell in &mut row.cells {
                    let mut nblocks = Vec::with_capacity(cell.blocks.len());
                    for cb in &cell.blocks {
                        let eb =
                            eval_block_for_record(cb, records, cursor, rec_no, seq_no, skip_out);
                        if *skip_out {
                            return Block::Table(nt);
                        }
                        nblocks.push(eb);
                    }
                    cell.blocks = nblocks;
                }
            }
            nt.recompute_summary_mask();
            Block::Table(nt)
        }
        Block::Sdt(s) => {
            let mut ns = s.clone();
            let mut nblocks = Vec::with_capacity(s.blocks.len());
            for cb in &s.blocks {
                let eb = eval_block_for_record(cb, records, cursor, rec_no, seq_no, skip_out);
                if *skip_out {
                    return Block::Sdt(ns);
                }
                nblocks.push(eb);
            }
            ns.blocks = nblocks;
            ns.recompute_summary_mask();
            Block::Sdt(ns)
        }
        Block::Opaque(el) => Block::Opaque(el.clone()),
    }
}

pub(crate) fn expand_merge_tokens_in_str(
    input: &str,
    records: &[BTreeMap<String, String>],
    cursor: &mut usize,
    rec_no: usize,
    seq_no: usize,
    skip_out: &mut bool,
) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        if let Some(after_g) = rest.strip_prefix('\u{00AB}') {
            if let Some(end_g) = after_g.find('\u{00BB}') {
                let field_name = after_g[..end_g].trim();
                let val = lookup_record_field(records.get(*cursor), field_name);
                out.push_str(&val);
                rest = &after_g[end_g + '\u{00BB}'.len_utf8()..];
                continue;
            }
        }
        if rest.starts_with("{{") {
            if let Some(end_b) = rest[2..].find("}}") {
                let instr = rest[2..2 + end_b].trim();
                let val =
                    evaluate_field_instruction(instr, records, cursor, rec_no, seq_no, skip_out);
                if *skip_out {
                    return out;
                }
                out.push_str(&val);
                rest = &rest[2 + end_b + 2..];
                continue;
            }
        }
        let ch = rest.chars().next().unwrap_or(' ');
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

pub fn evaluate_field_instruction(
    instr: &str,
    records: &[BTreeMap<String, String>],
    cursor: &mut usize,
    rec_no: usize,
    seq_no: usize,
    skip_out: &mut bool,
) -> String {
    let toks = split_field_tokens(instr);
    if toks.is_empty() {
        return String::new();
    }
    let kw = toks[0].to_ascii_uppercase();
    let cur_rec = records.get(*cursor);
    match kw.as_str() {
        "MERGEFIELD" => {
            let name = toks.get(1).map(String::as_str).unwrap_or("");
            let mut val = lookup_record_field(cur_rec, name);
            let mut i = 2usize;
            while i < toks.len() {
                if toks[i] == "\\*" && i + 1 < toks.len() {
                    val = apply_format_switch(&val, &toks[i + 1]);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            val
        }
        "MERGEREC" => rec_no.to_string(),
        "MERGESEQ" => seq_no.to_string(),
        "NEXT" => {
            if *cursor + 1 < records.len() {
                *cursor += 1;
            }
            String::new()
        }
        "NEXTIF" => {
            if toks.len() >= 4
                && eval_comparison(
                    &resolve_operand(&toks[1], cur_rec),
                    &toks[2],
                    &resolve_operand(&toks[3], cur_rec),
                )
                && *cursor + 1 < records.len()
            {
                *cursor += 1;
            }
            String::new()
        }
        "SKIPIF" => {
            if toks.len() >= 4
                && eval_comparison(
                    &resolve_operand(&toks[1], cur_rec),
                    &toks[2],
                    &resolve_operand(&toks[3], cur_rec),
                )
            {
                *skip_out = true;
            }
            String::new()
        }
        "IF" => {
            if toks.len() >= 5 {
                let cond = eval_comparison(
                    &resolve_operand(&toks[1], cur_rec),
                    &toks[2],
                    &resolve_operand(&toks[3], cur_rec),
                );
                if cond {
                    resolve_operand(&toks[4], cur_rec)
                } else {
                    toks.get(5)
                        .map(|s| resolve_operand(s, cur_rec))
                        .unwrap_or_default()
                }
            } else {
                String::new()
            }
        }
        "ADDRESSBLOCK" => {
            let name = lookup_record_field(cur_rec, "Name");
            let company = lookup_record_field(cur_rec, "Company");
            let street = lookup_record_field(cur_rec, "Address");
            let city = lookup_record_field(cur_rec, "City");
            let mut lines = Vec::new();
            if !name.is_empty() {
                lines.push(name);
            }
            if !company.is_empty() {
                lines.push(company);
            }
            if !street.is_empty() {
                lines.push(street);
            }
            if !city.is_empty() {
                lines.push(city);
            }
            lines.join("\n")
        }
        "GREETINGLINE" => {
            let name = lookup_record_field(cur_rec, "Name");
            if name.is_empty() {
                "Dear Sir or Madam,".to_string()
            } else {
                format!("Dear {},", name)
            }
        }
        _ => lookup_record_field(cur_rec, &toks[0]),
    }
}

fn lookup_record_field(rec: Option<&BTreeMap<String, String>>, key: &str) -> String {
    let map = match rec {
        Some(m) => m,
        None => return String::new(),
    };
    if let Some(v) = map.get(key) {
        return v.clone();
    }
    for (k, v) in map {
        if k.eq_ignore_ascii_case(key) {
            return v.clone();
        }
    }
    String::new()
}

fn resolve_operand(tok: &str, rec: Option<&BTreeMap<String, String>>) -> String {
    if let Some(field) = tok.strip_prefix('$') {
        lookup_record_field(rec, field)
    } else {
        let v = lookup_record_field(rec, tok);
        if !v.is_empty() {
            v
        } else {
            tok.to_string()
        }
    }
}

fn eval_comparison(left: &str, op: &str, right: &str) -> bool {
    if let (Ok(ln), Ok(rn)) = (left.trim().parse::<f64>(), right.trim().parse::<f64>()) {
        return match op {
            "=" | "==" => (ln - rn).abs() < 1e-9,
            "<>" | "!=" => (ln - rn).abs() >= 1e-9,
            "<" => ln < rn,
            "<=" => ln <= rn,
            ">" => ln > rn,
            ">=" => ln >= rn,
            _ => false,
        };
    }
    match op {
        "=" | "==" => left == right,
        "<>" | "!=" => left != right,
        "<" => left < right,
        "<=" => left <= right,
        ">" => left > right,
        ">=" => left >= right,
        _ => false,
    }
}

fn apply_format_switch(val: &str, sw: &str) -> String {
    match sw.to_ascii_lowercase().as_str() {
        "upper" => val.to_uppercase(),
        "lower" => val.to_lowercase(),
        "firstcap" => {
            let mut chs = val.chars();
            match chs.next() {
                Some(f) => format!("{}{}", f.to_uppercase(), chs.as_str().to_lowercase()),
                None => String::new(),
            }
        }
        "caps" | "titlecap" => val
            .split_whitespace()
            .map(|w| {
                let mut chs = w.chars();
                match chs.next() {
                    Some(f) => format!("{}{}", f.to_uppercase(), chs.as_str().to_lowercase()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => val.to_string(),
    }
}

fn split_field_tokens(s: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    for ch in s.chars() {
        if ch == '"' {
            in_q = !in_q;
            if !in_q {
                toks.push(std::mem::take(&mut cur));
            }
        } else if ch.is_whitespace() && !in_q {
            if !cur.is_empty() {
                toks.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        toks.push(cur);
    }
    toks
}
