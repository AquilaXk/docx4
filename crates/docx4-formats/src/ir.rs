// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_model::OpcPackageModelExt;
use docx4_model::{
    parse_document_xml, serialize_document_xml, Block, Body, CellVAlign, FontSlots, InlineNode,
    Justification, Paragraph, ParagraphProps, Run, RunItem, RunProps, Table, TableCell, TableRow,
};
use docx4_omml::{
    format_omml_to_latex, format_omml_to_mathml, parse_latex_math_to_omml, parse_mathml_element,
    parse_mathml_to_omml, parse_omath_expr, parse_omath_para, serialize_omath_expr_xml,
    serialize_omath_para_xml, MathExpr, MathJustification, MathPara,
};
use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_units::{HalfPt, Twip};
use docx4_xml::{XmlElement, XmlLimits, XmlNode};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RichSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    pub color_hex: Option<String>,
    pub size_hps: Option<i32>,
    pub link_url: Option<String>,
    pub footnote_text: Option<String>,
    pub inline_math: Option<MathExpr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrBlock {
    Paragraph {
        heading_level: Option<u8>,
        list_ordered: Option<bool>,
        list_level: u8,
        blockquote: bool,
        code_block_lang: Option<String>,
        align: Justification,
        spans: Vec<RichSpan>,
        source_lines: Option<(usize, usize)>,
    },
    Table {
        col_widths_twip: Vec<i32>,
        rows: Vec<Vec<IrCell>>,
        header_rows: usize,
        source_lines: Option<(usize, usize)>,
    },
    DisplayMath {
        expr: MathExpr,
        source_lines: Option<(usize, usize)>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrCell {
    pub col_span: usize,
    pub is_header: bool,
    pub paragraphs: Vec<Vec<RichSpan>>,
}

#[derive(Debug, Clone, Default)]
pub struct IntermediateDoc {
    pub title: Option<String>,
    pub author: Option<String>,
    pub blocks: Vec<IrBlock>,
    pub media: Vec<(String, String, Vec<u8>)>,
}

pub fn docx_bytes_to_ir(docx_bytes: &[u8]) -> Result<IntermediateDoc, crate::FormatError> {
    docx_bytes_to_ir_inner(docx_bytes).map_err(crate::FormatError::from)
}

fn docx_bytes_to_ir_inner(docx_bytes: &[u8]) -> Result<IntermediateDoc, String> {
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(docx_bytes, &lim).map_err(|e| e.to_string())?;
    let wdoc = pkg
        .load_main_document(&lim.xml_limits)
        .map_err(|e| e.to_string())?;
    let mut fn_map = std::collections::BTreeMap::<i32, String>::new();
    if let Ok(Some(notes)) = pkg.load_footnotes(&lim.xml_limits) {
        for (fid, entry) in &notes.notes {
            let mut ftxt = String::new();
            for nb in &entry.blocks {
                if let Block::Paragraph(np) = nb {
                    for sp in extract_para_spans(&np.inlines, &std::collections::BTreeMap::new()) {
                        ftxt.push_str(&sp.text);
                    }
                }
            }
            if !ftxt.trim().is_empty() {
                fn_map.insert(*fid, ftxt.trim().to_string());
            }
        }
    }

    let mut ir = IntermediateDoc::default();
    for (name, payload) in &pkg.entries {
        if name.starts_with("word/media/") {
            let mime = pkg
                .content_types
                .as_ref()
                .and_then(|ct| ct.mime_for_part(name))
                .unwrap_or("application/octet-stream")
                .to_string();
            ir.media
                .push((name.clone(), mime, payload.bytes().to_vec()));
        }
    }

    for blk in &wdoc.body.blocks {
        match blk {
            Block::Paragraph(p) => {
                if let Some(mblock) = try_extract_display_math_from_para(p) {
                    ir.blocks.push(mblock);
                    continue;
                }
                let h_lvl = infer_heading_level(&p.props);
                let list_ord =
                    p.props
                        .num_id
                        .and_then(|nid| if nid <= 0 { None } else { Some(nid % 2 == 1) });
                let ilvl = p.props.num_ilvl.unwrap_or(0).clamp(0, 8);
                let align = p.props.justification.unwrap_or(Justification::Start);
                let spans = extract_para_spans(&p.inlines, &fn_map);
                ir.blocks.push(IrBlock::Paragraph {
                    heading_level: h_lvl,
                    list_ordered: list_ord,
                    list_level: ilvl,
                    blockquote: p.props.indent_left.map(|t| t.0 >= 720).unwrap_or(false)
                        && list_ord.is_none(),
                    code_block_lang: None,
                    align,
                    spans,
                    source_lines: None,
                });
            }
            Block::Table(t) => {
                let col_w: Vec<i32> = t.tbl_grid.iter().map(|w| w.0).collect();
                let mut hdr_cnt = 0usize;
                let mut rows = Vec::with_capacity(t.rows.len());
                for (ri, r) in t.rows.iter().enumerate() {
                    if r.is_header && ri == hdr_cnt {
                        hdr_cnt += 1;
                    }
                    let mut cells = Vec::with_capacity(r.cells.len());
                    for tc in &r.cells {
                        let mut c_paras = Vec::new();
                        for cb in &tc.blocks {
                            if let Block::Paragraph(cp) = cb {
                                c_paras.push(extract_para_spans(&cp.inlines, &fn_map));
                            }
                        }
                        if c_paras.is_empty() {
                            c_paras.push(Vec::new());
                        }
                        cells.push(IrCell {
                            col_span: tc.grid_span.max(1) as usize,
                            is_header: r.is_header,
                            paragraphs: c_paras,
                        });
                    }
                    rows.push(cells);
                }
                ir.blocks.push(IrBlock::Table {
                    col_widths_twip: col_w,
                    rows,
                    header_rows: hdr_cnt,
                    source_lines: None,
                });
            }
            Block::Sdt(sdt) => {
                for cb in &sdt.blocks {
                    if let Block::Paragraph(p) = cb {
                        let spans = extract_para_spans(&p.inlines, &fn_map);
                        if !spans.is_empty() {
                            ir.blocks.push(IrBlock::Paragraph {
                                heading_level: infer_heading_level(&p.props),
                                list_ordered: p.props.num_id.and_then(|nid| {
                                    if nid <= 0 {
                                        None
                                    } else {
                                        Some(nid % 2 == 1)
                                    }
                                }),
                                list_level: p.props.num_ilvl.unwrap_or(0).clamp(0, 8),
                                blockquote: false,
                                code_block_lang: None,
                                align: p.props.justification.unwrap_or(Justification::Start),
                                spans,
                                source_lines: None,
                            });
                        }
                    }
                }
            }
            Block::Opaque(el) => {
                if el.local_name() == "oMathPara" {
                    if let Some(mp) = parse_omath_para(el) {
                        if let Some(first) = mp.expressions.into_iter().next() {
                            ir.blocks.push(IrBlock::DisplayMath {
                                expr: first,
                                source_lines: None,
                            });
                        }
                    }
                } else if el.local_name() == "oMath" {
                    if let Some(me) = parse_omath_expr(el) {
                        ir.blocks.push(IrBlock::DisplayMath {
                            expr: me,
                            source_lines: None,
                        });
                    }
                }
            }
        }
    }
    Ok(ir)
}

fn try_extract_display_math_from_para(p: &Paragraph) -> Option<IrBlock> {
    if p.inlines.len() == 1 {
        if let InlineNode::Opaque(el) = &p.inlines[0] {
            if el.local_name() == "oMathPara" {
                let mp = parse_omath_para(el)?;
                let first = mp.expressions.into_iter().next()?;
                return Some(IrBlock::DisplayMath {
                    expr: first,
                    source_lines: None,
                });
            }
        }
    }
    None
}

fn infer_heading_level(props: &ParagraphProps) -> Option<u8> {
    if let Some(ol) = props.outline_lvl {
        if (0..=5).contains(&ol) {
            return Some(ol + 1);
        }
    }
    if let Some(st) = &props.style_id {
        let low = st.to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("heading") {
            if let Ok(n) = rest.trim().parse::<u8>() {
                if (1..=6).contains(&n) {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn extract_para_spans(
    inlines: &[InlineNode],
    fn_map: &std::collections::BTreeMap<i32, String>,
) -> Vec<RichSpan> {
    let mut out: Vec<RichSpan> = Vec::new();
    for node in inlines {
        match node {
            InlineNode::Run(r) => {
                let mut txt = String::new();
                for it in &r.items {
                    match it {
                        RunItem::Text(t) => txt.push_str(t),
                        RunItem::Tab => txt.push('\t'),
                        RunItem::Break(_) => txt.push('\n'),
                        RunItem::FootnoteReference { id, .. } => {
                            if let Some(ft) = fn_map.get(id) {
                                if let Some(last) = out.last_mut() {
                                    if last.footnote_text.is_none() && txt.is_empty() {
                                        last.footnote_text = Some(ft.clone());
                                        continue;
                                    }
                                }
                                out.push(RichSpan {
                                    text: std::mem::take(&mut txt),
                                    footnote_text: Some(ft.clone()),
                                    ..RichSpan::default()
                                });
                            }
                        }
                        _ => {}
                    }
                }
                if !txt.is_empty() {
                    let is_mono = r
                        .props
                        .fonts
                        .as_ref()
                        .and_then(|f| f.ascii.as_deref())
                        .map(|f| {
                            f.to_ascii_lowercase().contains("courier")
                                || f.to_ascii_lowercase().contains("mono")
                        })
                        .unwrap_or(false);
                    out.push(RichSpan {
                        text: txt,
                        bold: r.props.bold == Some(true),
                        italic: r.props.italic == Some(true),
                        underline: r.props.underline.as_ref().is_some_and(|u| u.is_active())
                            || r.props
                                .residual_children
                                .iter()
                                .any(|e| e.local_name() == "u" && e.attr("w:val") != Some("none")),
                        strike: r.props.strike == Some(true),
                        code: is_mono,
                        color_hex: r.props.color_hex.clone(),
                        size_hps: r.props.size_hps.map(|h| h.0),
                        link_url: None,
                        footnote_text: None,
                        inline_math: None,
                    });
                }
            }
            InlineNode::Inserted { runs, .. } | InlineNode::MovedTo { runs, .. } => {
                let wrapped: Vec<InlineNode> = runs.iter().cloned().map(InlineNode::Run).collect();
                out.extend(extract_para_spans(&wrapped, fn_map));
            }
            InlineNode::Hyperlink(hl) => {
                let txt = hl.plain_text();
                if !txt.is_empty() {
                    out.push(RichSpan {
                        text: txt,
                        underline: true,
                        link_url: Some(
                            hl.anchor
                                .as_ref()
                                .map(|a| format!("#{}", a))
                                .unwrap_or_else(|| "https://example.org".to_string()),
                        ),
                        ..RichSpan::default()
                    });
                }
            }
            InlineNode::SimpleField(fld) => {
                out.extend(extract_para_spans(&fld.children, fn_map));
            }
            InlineNode::Sdt(sdt) => {
                out.extend(extract_para_spans(&sdt.children, fn_map));
            }
            InlineNode::SmartTag(st) => {
                out.extend(extract_para_spans(&st.children, fn_map));
            }
            InlineNode::Opaque(el) => {
                if el.local_name() == "hyperlink" {
                    let txt = el.text_concat();
                    if !txt.is_empty() {
                        out.push(RichSpan {
                            text: txt,
                            underline: true,
                            link_url: Some(
                                el.attr("w:anchor")
                                    .map(|a| format!("#{}", a))
                                    .unwrap_or_else(|| "https://example.org".to_string()),
                            ),
                            ..RichSpan::default()
                        });
                    }
                } else if el.local_name() == "r" {
                    for ch in el.child_elements() {
                        if ch.local_name() == "footnoteReference" {
                            if let Some(fid) =
                                ch.attr_by_local("id").and_then(|v| v.parse::<i32>().ok())
                            {
                                if let Some(ft) = fn_map.get(&fid) {
                                    if let Some(last) = out.last_mut() {
                                        if last.footnote_text.is_none() {
                                            last.footnote_text = Some(ft.clone());
                                            continue;
                                        }
                                    }
                                    out.push(RichSpan {
                                        footnote_text: Some(ft.clone()),
                                        ..RichSpan::default()
                                    });
                                }
                            }
                        }
                    }
                } else if el.local_name() == "oMath" {
                    if let Some(me) = parse_omath_expr(el) {
                        out.push(RichSpan {
                            inline_math: Some(me),
                            ..RichSpan::default()
                        });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub fn ir_to_docx_bytes(ir: &IntermediateDoc) -> Result<Vec<u8>, crate::FormatError> {
    ir_to_docx_bytes_inner(ir).map_err(crate::FormatError::from)
}

fn ir_to_docx_bytes_inner(ir: &IntermediateDoc) -> Result<Vec<u8>, String> {
    let mut blocks = Vec::new();
    let mut footnotes: Vec<(i32, String)> = Vec::new();
    let mut next_fn_id = 1i32;

    for blk in &ir.blocks {
        match blk {
            IrBlock::Paragraph {
                heading_level,
                list_ordered,
                list_level,
                blockquote,
                code_block_lang,
                align,
                spans,
                ..
            } => {
                let mut p = Paragraph::default();
                p.props.present = true;
                p.props.justification = Some(*align);
                if let Some(hl) = heading_level {
                    let cl = (*hl).clamp(1, 6);
                    p.props.style_id = Some(format!("Heading{}", cl));
                    p.props.outline_lvl = Some(cl - 1);
                    p.props.space_before = Some(Twip(240));
                    p.props.space_after = Some(Twip(120));
                } else if let Some(ord) = list_ordered {
                    p.props.num_id = Some(if *ord { 1 } else { 2 });
                    p.props.num_ilvl = Some(*list_level);
                } else if *blockquote {
                    p.props.indent_left = Some(Twip(720));
                }
                let is_code_blk = code_block_lang.is_some();
                p.inlines = build_inlines_from_spans(
                    spans,
                    *heading_level,
                    is_code_blk,
                    &mut footnotes,
                    &mut next_fn_id,
                );
                p.recompute_summary_mask();
                blocks.push(Block::Paragraph(p));
            }
            IrBlock::Table {
                col_widths_twip,
                rows,
                header_rows,
                ..
            } => {
                let max_cols = rows
                    .iter()
                    .map(|r| r.iter().map(|c| c.col_span.max(1)).sum::<usize>())
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let grid_cols: Vec<Twip> = if col_widths_twip.len() == max_cols {
                    col_widths_twip.iter().map(|&w| Twip(w.max(400))).collect()
                } else {
                    let each = (9000 / (max_cols as i32)).max(600);
                    vec![Twip(each); max_cols]
                };

                let mut t = Table {
                    tbl_grid: grid_cols.clone(),
                    ..Table::default()
                };
                for (ri, r) in rows.iter().enumerate() {
                    let mut tr = TableRow {
                        is_header: ri < *header_rows,
                        ..TableRow::default()
                    };
                    if tr.is_header {
                        let mut tr_pr = XmlElement::new("w:trPr");
                        tr_pr
                            .children
                            .push(XmlNode::Element(XmlElement::new("w:tblHeader")));
                        tr.tr_pr = Some(tr_pr);
                    }
                    let mut col_cur = 0usize;
                    for cell in r {
                        let span = cell.col_span.max(1);
                        let w_sum: i32 = (col_cur..(col_cur + span).min(grid_cols.len()))
                            .map(|ci| grid_cols[ci].0)
                            .sum();
                        col_cur += span;
                        let mut tc_pr = XmlElement::new("w:tcPr");
                        let mut tc_w = XmlElement::new("w:tcW");
                        tc_w.set_attr("w:w", w_sum.max(400).to_string());
                        tc_w.set_attr("w:type", "dxa");
                        tc_pr.children.push(XmlNode::Element(tc_w));
                        if span > 1 {
                            let mut gs = XmlElement::new("w:gridSpan");
                            gs.set_attr("w:val", span.to_string());
                            tc_pr.children.push(XmlNode::Element(gs));
                        }
                        let mut tc = TableCell {
                            attrs: Vec::new(),
                            tc_pr: Some(tc_pr),
                            width_twip: Some(Twip(w_sum.max(400))),
                            shading_fill_hex: None,
                            grid_span: span as u32,
                            v_merge: None,
                            v_align: CellVAlign::Top,
                            blocks: Vec::new(),
                        };
                        for cp_spans in &cell.paragraphs {
                            let mut cp = Paragraph {
                                inlines: build_inlines_from_spans(
                                    cp_spans,
                                    None,
                                    false,
                                    &mut footnotes,
                                    &mut next_fn_id,
                                ),
                                ..Paragraph::default()
                            };
                            if cell.is_header {
                                for inl in &mut cp.inlines {
                                    if let InlineNode::Run(run) = inl {
                                        run.props.bold = Some(true);
                                    }
                                }
                            }
                            cp.recompute_summary_mask();
                            tc.blocks.push(Block::Paragraph(cp));
                        }
                        if tc.blocks.is_empty() {
                            tc.blocks.push(Block::Paragraph(Paragraph::default()));
                        }
                        tr.cells.push(tc);
                    }
                    t.rows.push(tr);
                }
                t.recompute_summary_mask();
                blocks.push(Block::Table(t));
            }
            IrBlock::DisplayMath { expr, .. } => {
                let mp = MathPara {
                    justification: MathJustification::CenterGroup,
                    expressions: vec![expr.clone()],
                };
                let el = serialize_omath_para_xml(&mp);
                let mut p = Paragraph::default();
                p.inlines.push(InlineNode::Opaque(el));
                p.recompute_summary_mask();
                blocks.push(Block::Paragraph(p));
            }
        }
    }

    if blocks.is_empty() {
        blocks.push(Block::Paragraph(Paragraph::default()));
    }

    let mut wdoc = parse_document_xml(
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"><w:body><w:p/></w:body></w:document>",
        &XmlLimits::default(),
    )
    .map_err(|e| format!("{:?}", e))?;
    wdoc.body = Body {
        attrs: Vec::new(),
        blocks,
        final_sect_pr: None,
    };

    let doc_xml = serialize_document_xml(&wdoc);
    let styles_xml = default_styles_xml();
    let numbering_xml = default_numbering_xml();

    let mut doc_rels_items = vec![
        (
            "rIdStyles".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles"
                .to_string(),
            "styles.xml".to_string(),
        ),
        (
            "rIdNum".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering"
                .to_string(),
            "numbering.xml".to_string(),
        ),
    ];
    let mut ct_overrides = vec![
        (
            "/word/document.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        ),
        (
            "/word/styles.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
        ),
        (
            "/word/numbering.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
        ),
    ];

    let mut parts: Vec<(String, Vec<u8>, bool)> = vec![
        ("word/document.xml".to_string(), doc_xml, true),
        ("word/styles.xml".to_string(), styles_xml.into_bytes(), true),
        (
            "word/numbering.xml".to_string(),
            numbering_xml.into_bytes(),
            true,
        ),
    ];

    if !footnotes.is_empty() {
        let mut fn_root = XmlElement::new("w:footnotes");
        fn_root.attrs.push((
            "xmlns:w".to_string(),
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
        ));
        for (fid, ftxt) in &footnotes {
            let mut f = XmlElement::new("w:footnote");
            f.attrs.push(("w:id".to_string(), fid.to_string()));
            let mut fp = XmlElement::new("w:p");
            let mut fr = XmlElement::new("w:r");
            let mut ft = XmlElement::new("w:t");
            ft.children.push(XmlNode::Text(ftxt.clone()));
            fr.children.push(XmlNode::Element(ft));
            fp.children.push(XmlNode::Element(fr));
            f.children.push(XmlNode::Element(fp));
            fn_root.children.push(XmlNode::Element(f));
        }
        let mut fn_s =
            String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        docx4_xml::serialize_element(&fn_root, &mut fn_s);
        parts.push(("word/footnotes.xml".to_string(), fn_s.into_bytes(), true));
        doc_rels_items.push((
            "rIdFootnotes".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes"
                .to_string(),
            "footnotes.xml".to_string(),
        ));
        ct_overrides.push((
            "/word/footnotes.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml",
        ));
    }

    for (idx, (mpath, _mime, mbytes)) in ir.media.iter().enumerate() {
        let clean = if mpath.starts_with("word/media/") {
            mpath.clone()
        } else {
            format!(
                "word/media/imported_{}_{}",
                idx + 1,
                mpath.rsplit('/').next().unwrap_or("img.png")
            )
        };
        let rel_tgt = clean.strip_prefix("word/").unwrap_or(&clean).to_string();
        doc_rels_items.push((
            format!("rIdImg{}", idx + 1),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image".to_string(),
            rel_tgt,
        ));
        parts.push((clean, mbytes.clone(), false));
    }

    let mut rels_s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (rid, rtype, rtgt) in doc_rels_items {
        rels_s.push_str(&format!(
            "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>",
            rid, rtype, rtgt
        ));
    }
    rels_s.push_str("</Relationships>");
    parts.push((
        "word/_rels/document.xml.rels".to_string(),
        rels_s.into_bytes(),
        true,
    ));

    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
    parts.push((
        "_rels/.rels".to_string(),
        root_rels.as_bytes().to_vec(),
        true,
    ));

    let mut ct_s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default Extension=\"gif\" ContentType=\"image/gif\"/><Default Extension=\"bmp\" ContentType=\"image/bmp\"/><Default Extension=\"svg\" ContentType=\"image/svg+xml\"/>",
    );
    for (pn, mt) in ct_overrides {
        ct_s.push_str(&format!(
            "<Override PartName=\"{}\" ContentType=\"{}\"/>",
            pn, mt
        ));
    }
    ct_s.push_str("</Types>");
    parts.insert(
        0,
        ("[Content_Types].xml".to_string(), ct_s.into_bytes(), true),
    );

    Ok(build_zip_from_named_parts(&parts))
}

fn build_inlines_from_spans(
    spans: &[RichSpan],
    heading_level: Option<u8>,
    force_mono: bool,
    footnotes: &mut Vec<(i32, String)>,
    next_fn_id: &mut i32,
) -> Vec<InlineNode> {
    let mut out = Vec::new();
    for sp in spans {
        if let Some(me) = &sp.inline_math {
            out.push(InlineNode::Opaque(serialize_omath_expr_xml(me)));
            continue;
        }
        if !sp.text.is_empty() {
            let mut rp = RunProps::default();
            if sp.bold || heading_level.is_some() {
                rp.bold = Some(true);
            }
            if sp.italic {
                rp.italic = Some(true);
            }
            rp.present = true;
            if sp.underline || sp.link_url.is_some() {
                let mut u_el = XmlElement::new("w:u");
                u_el.set_attr("w:val", "single");
                rp.residual_children.push(u_el);
            }
            if sp.strike {
                rp.strike = Some(true);
            }
            if let Some(col) = &sp.color_hex {
                rp.color_hex = Some(col.trim_start_matches('#').to_ascii_uppercase());
            } else if sp.link_url.is_some() {
                rp.color_hex = Some("0563C1".to_string());
            }
            if let Some(sz) = sp.size_hps {
                rp.size_hps = Some(HalfPt(sz));
            } else if let Some(hl) = heading_level {
                let hps = match hl {
                    1 => 36,
                    2 => 30,
                    3 => 26,
                    _ => 24,
                };
                rp.size_hps = Some(HalfPt(hps));
            }
            if sp.code || force_mono {
                let fs = FontSlots {
                    ascii: Some("Courier New".to_string()),
                    h_ansi: Some("Courier New".to_string()),
                    ..FontSlots::default()
                };
                rp.fonts = Some(fs);
            }
            let mut run = Run {
                attrs: Vec::new(),
                props: rp,
                items: Vec::new(),
            };
            let lines: Vec<&str> = sp.text.split('\n').collect();
            for (li, seg) in lines.iter().enumerate() {
                if li > 0 {
                    run.items.push(RunItem::Break(None));
                }
                if !seg.is_empty() {
                    run.items.push(RunItem::Text((*seg).to_string()));
                }
            }
            out.push(InlineNode::Run(run));
        }
        if let Some(fnt) = &sp.footnote_text {
            let fid = *next_fn_id;
            *next_fn_id += 1;
            footnotes.push((fid, fnt.clone()));
            let mut fn_el = XmlElement::new("w:footnoteReference");
            fn_el.attrs.push(("w:id".to_string(), fid.to_string()));
            let mut wrap_r = XmlElement::new("w:r");
            wrap_r.children.push(XmlNode::Element(fn_el));
            out.push(InlineNode::Opaque(wrap_r));
        }
    }
    let _ = (
        format_omml_to_latex,
        format_omml_to_mathml,
        parse_latex_math_to_omml,
        parse_mathml_element,
        parse_mathml_to_omml,
    );
    out
}

fn default_styles_xml() -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>",
    );
    for (lvl, hps) in [(1, 36), (2, 30), (3, 26), (4, 24), (5, 22), (6, 20)] {
        s.push_str(&format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{lvl}\"><w:name w:val=\"heading {lvl}\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"{ol}\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"{hps}\"/></w:rPr></w:style>",
            lvl = lvl,
            ol = lvl - 1,
            hps = hps
        ));
    }
    s.push_str("</w:styles>");
    s
}

fn default_numbering_xml() -> String {
    String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%1.\"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId=\"2\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"&#x2022;\"/></w:lvl></w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"1\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"2\"/></w:num></w:numbering>",
    )
}

pub(crate) fn unpack_zip_entries(
    zip_bytes: &[u8],
) -> Result<std::collections::BTreeMap<String, Vec<u8>>, crate::FormatError> {
    unpack_zip_entries_inner(zip_bytes).map_err(crate::FormatError::from)
}

fn unpack_zip_entries_inner(
    zip_bytes: &[u8],
) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    let raw =
        docx4_opc::zip_codec::read_zip_archive(zip_bytes, &PackageLimits::word_reader_compatible())
            .map_err(|e| format!("ZIP read error: {:?}", e))?;
    let mut map = std::collections::BTreeMap::new();
    for entry in raw {
        let data = match entry.method {
            0 => entry.compressed,
            8 => docx4_opc::zlib_ffi::inflate_raw_bounded(&entry.compressed, 64 * 1024 * 1024)
                .map_err(|e| format!("ZIP inflate error on {}: {}", entry.name, e))?,
            m => {
                return Err(format!(
                    "Unsupported ZIP compression method {} on {}",
                    m, entry.name
                ))
            }
        };
        map.insert(entry.name, data);
    }
    Ok(map)
}

pub(crate) fn pack_zip_entries(entries: &[(String, Vec<u8>, bool)]) -> Vec<u8> {
    build_zip_from_named_parts(entries)
}
