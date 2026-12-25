// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::compare_combine::paragraph_plain_text;
use docx4_model::{Block, InlineNode, Paragraph, Run, RunItem, RunProps, Table, WordDocument};
use docx4_units::Twip;
use docx4_xml::{parse_xml_bytes, serialize_element, XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CitationStyle {
    Apa,
    Chicago,
    GbT7714,
    GostNameSort,
    GostTitleSort,
    HarvardAnglia,
    Ieee,
    Iso690AuthorDate,
    Iso690Numerical,
    Mla,
    Sist02,
    Turabian,
}

impl CitationStyle {
    pub const ALL_12: [Self; 12] = [
        Self::Apa,
        Self::Chicago,
        Self::GbT7714,
        Self::GostNameSort,
        Self::GostTitleSort,
        Self::HarvardAnglia,
        Self::Ieee,
        Self::Iso690AuthorDate,
        Self::Iso690Numerical,
        Self::Mla,
        Self::Sist02,
        Self::Turabian,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Apa => "APA",
            Self::Chicago => "Chicago",
            Self::GbT7714 => "GB/T 7714",
            Self::GostNameSort => "GOST (name sort)",
            Self::GostTitleSort => "GOST (title sort)",
            Self::HarvardAnglia => "Harvard (Anglia)",
            Self::Ieee => "IEEE",
            Self::Iso690AuthorDate => "ISO 690 (author-date)",
            Self::Iso690Numerical => "ISO 690 (numerical)",
            Self::Mla => "MLA",
            Self::Sist02 => "SIST02",
            Self::Turabian => "Turabian",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let low = name.trim().to_ascii_lowercase();
        match low.as_str() {
            "apa" => Some(Self::Apa),
            "chicago" => Some(Self::Chicago),
            "gb/t 7714" | "gbt7714" | "gb7714" => Some(Self::GbT7714),
            "gost (name sort)" | "gost-name" => Some(Self::GostNameSort),
            "gost (title sort)" | "gost-title" => Some(Self::GostTitleSort),
            "harvard (anglia)" | "harvard" => Some(Self::HarvardAnglia),
            "ieee" => Some(Self::Ieee),
            "iso 690 (author-date)" | "iso690-author-date" => Some(Self::Iso690AuthorDate),
            "iso 690 (numerical)" | "iso690-numerical" => Some(Self::Iso690Numerical),
            "mla" => Some(Self::Mla),
            "sist02" => Some(Self::Sist02),
            "turabian" => Some(Self::Turabian),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BibSource {
    pub tag: String,
    pub source_type: String,
    pub author_last: String,
    pub author_first: String,
    pub title: String,
    pub year: String,
    pub journal_or_publisher: String,
    pub city: String,
    pub volume: String,
    pub pages: String,
}

impl BibSource {
    pub(crate) fn format_inline_citation(&self, style: CitationStyle, ordinal: usize) -> String {
        match style {
            CitationStyle::Apa => format!("({}, {})", self.author_last, self.year),
            CitationStyle::Chicago | CitationStyle::Turabian => {
                format!("({} {})", self.author_last, self.year)
            }
            CitationStyle::Mla => {
                if self.pages.is_empty() {
                    format!("({})", self.author_last)
                } else {
                    format!("({} {})", self.author_last, self.pages)
                }
            }
            CitationStyle::HarvardAnglia => format!("({}, {})", self.author_last, self.year),
            CitationStyle::Iso690AuthorDate => {
                format!("({}, {})", self.author_last.to_uppercase(), self.year)
            }
            CitationStyle::Ieee
            | CitationStyle::GbT7714
            | CitationStyle::GostNameSort
            | CitationStyle::GostTitleSort => format!("[{}]", ordinal),
            CitationStyle::Iso690Numerical | CitationStyle::Sist02 => format!("({})", ordinal),
        }
    }

    pub(crate) fn format_bibliography_entry(&self, style: CitationStyle, ordinal: usize) -> String {
        let init = self
            .author_first
            .chars()
            .next()
            .map(|c| format!("{}.", c))
            .unwrap_or_default();
        match style {
            CitationStyle::Apa => format!(
                "{}, {} ({}). {}. {}.",
                self.author_last, init, self.year, self.title, self.journal_or_publisher
            ),
            CitationStyle::Mla => format!(
                "{}, {}. \"{}\". {}, {}.",
                self.author_last,
                self.author_first,
                self.title,
                self.journal_or_publisher,
                self.year
            ),
            CitationStyle::Chicago => format!(
                "{}, {}. {}. {}: {}, {}.",
                self.author_last,
                self.author_first,
                self.title,
                if self.city.is_empty() {
                    "Seoul"
                } else {
                    &self.city
                },
                self.journal_or_publisher,
                self.year
            ),
            CitationStyle::Turabian => format!(
                "{}, {}. {}. {} ({}).",
                self.author_last,
                self.author_first,
                self.title,
                self.journal_or_publisher,
                self.year
            ),
            CitationStyle::HarvardAnglia => format!(
                "{}, {}, {}, {}. {}.",
                self.author_last, init, self.year, self.title, self.journal_or_publisher
            ),
            CitationStyle::Ieee => format!(
                "[{}] {} {}, \"{},\" {}, {}.",
                ordinal, init, self.author_last, self.title, self.journal_or_publisher, self.year
            ),
            CitationStyle::GbT7714 => format!(
                "[{}] {} {}. {}[J]. {}, {}.",
                ordinal,
                self.author_last.to_uppercase(),
                init,
                self.title,
                self.journal_or_publisher,
                self.year
            ),
            CitationStyle::GostNameSort => format!(
                "{}. {}, {} {} // {}. - {}.",
                ordinal, self.author_last, init, self.title, self.journal_or_publisher, self.year
            ),
            CitationStyle::GostTitleSort => format!(
                "{}. {} / {} {} // {}. - {}.",
                ordinal, self.title, init, self.author_last, self.journal_or_publisher, self.year
            ),
            CitationStyle::Iso690AuthorDate => format!(
                "{}, {}. {}. {}. {}.",
                self.author_last.to_uppercase(),
                self.author_first,
                self.title,
                self.journal_or_publisher,
                self.year
            ),
            CitationStyle::Iso690Numerical => format!(
                "({}) {}, {}. {}. {}, {}.",
                ordinal,
                self.author_last.to_uppercase(),
                init,
                self.title,
                self.journal_or_publisher,
                self.year
            ),
            CitationStyle::Sist02 => format!(
                "({}) {} {}. \"{}\". {}. {}.",
                ordinal,
                self.author_last,
                self.author_first,
                self.title,
                self.journal_or_publisher,
                self.year
            ),
        }
    }
}

pub fn render_bibliography_list(sources: &[BibSource], style: CitationStyle) -> Vec<String> {
    let mut ordered = sources.to_vec();
    match style {
        CitationStyle::Ieee
        | CitationStyle::GbT7714
        | CitationStyle::Iso690Numerical
        | CitationStyle::Sist02 => {}
        CitationStyle::GostTitleSort => {
            ordered.sort_by(|a, b| a.title.cmp(&b.title));
        }
        _ => {
            ordered.sort_by(|a, b| {
                a.author_last
                    .cmp(&b.author_last)
                    .then_with(|| a.year.cmp(&b.year))
            });
        }
    }
    ordered
        .iter()
        .enumerate()
        .map(|(idx, s)| s.format_bibliography_entry(style, idx + 1))
        .collect()
}

pub fn serialize_sources_xml(sources: &[BibSource]) -> Vec<u8> {
    let bib_ns = format!(
        "http://{}/officeDocument/2006/bibliography",
        "schemas.openxmlformats.org"
    );
    let mut root = XmlElement::new("b:Sources");
    root.set_attr("xmlns:b", &bib_ns);
    for src in sources {
        let mut s_el = XmlElement::new("b:Source");
        push_bib_leaf(&mut s_el, "b:Tag", &src.tag);
        push_bib_leaf(
            &mut s_el,
            "b:SourceType",
            if src.source_type.is_empty() {
                "JournalArticle"
            } else {
                &src.source_type
            },
        );
        push_bib_leaf(&mut s_el, "b:Title", &src.title);
        push_bib_leaf(&mut s_el, "b:Year", &src.year);
        push_bib_leaf(&mut s_el, "b:JournalName", &src.journal_or_publisher);
        push_bib_leaf(&mut s_el, "b:City", &src.city);
        push_bib_leaf(&mut s_el, "b:Volume", &src.volume);
        push_bib_leaf(&mut s_el, "b:Pages", &src.pages);

        let mut auth_wrap = XmlElement::new("b:Author");
        let mut auth_inner = XmlElement::new("b:Author");
        let mut nl = XmlElement::new("b:NameList");
        let mut person = XmlElement::new("b:Person");
        push_bib_leaf(&mut person, "b:Last", &src.author_last);
        push_bib_leaf(&mut person, "b:First", &src.author_first);
        nl.children.push(XmlNode::Element(person));
        auth_inner.children.push(XmlNode::Element(nl));
        auth_wrap.children.push(XmlNode::Element(auth_inner));
        s_el.children.push(XmlNode::Element(auth_wrap));
        root.children.push(XmlNode::Element(s_el));
    }
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    serialize_element(&root, &mut out);
    out.into_bytes()
}

pub fn parse_sources_xml(xml_bytes: &[u8]) -> Result<Vec<BibSource>, crate::EngineError> {
    parse_sources_xml_inner(xml_bytes).map_err(crate::EngineError::from)
}

fn parse_sources_xml_inner(xml_bytes: &[u8]) -> Result<Vec<BibSource>, String> {
    let doc = parse_xml_bytes(xml_bytes, &XmlLimits::default())
        .map_err(|e| format!("Sources.xml parse error: {:?}", e))?;
    let mut out = Vec::new();
    for s_el in doc.root.child_elements() {
        if s_el.local_name() != "Source" {
            continue;
        }
        let mut src = BibSource::default();
        for ch in s_el.child_elements() {
            match ch.local_name() {
                "Tag" => src.tag = ch.text_concat(),
                "SourceType" => src.source_type = ch.text_concat(),
                "Title" => src.title = ch.text_concat(),
                "Year" => src.year = ch.text_concat(),
                "JournalName" | "Publisher" => {
                    if src.journal_or_publisher.is_empty() {
                        src.journal_or_publisher = ch.text_concat();
                    }
                }
                "City" => src.city = ch.text_concat(),
                "Volume" => src.volume = ch.text_concat(),
                "Pages" => src.pages = ch.text_concat(),
                "Author" => {
                    extract_first_person(ch, &mut src.author_last, &mut src.author_first);
                }
                _ => {}
            }
        }
        out.push(src);
    }
    Ok(out)
}

fn push_bib_leaf(parent: &mut XmlElement, tag: &str, val: &str) {
    if !val.is_empty() {
        let mut el = XmlElement::new(tag);
        el.children.push(XmlNode::Text(val.to_string()));
        parent.children.push(XmlNode::Element(el));
    }
}

fn extract_first_person(el: &XmlElement, last: &mut String, first: &mut String) {
    if el.local_name() == "Person" {
        for c in el.child_elements() {
            if c.local_name() == "Last" && last.is_empty() {
                *last = c.text_concat();
            } else if c.local_name() == "First" && first.is_empty() {
                *first = c.text_concat();
            }
        }
        return;
    }
    for c in el.child_elements() {
        extract_first_person(c, last, first);
    }
}

pub fn insert_citation_mid_paragraph(
    para: &mut Paragraph,
    utf8_offset: usize,
    source: &BibSource,
    style: CitationStyle,
    ordinal: usize,
) {
    let citation_txt = source.format_inline_citation(style, ordinal);
    let mut seen = 0usize;
    let mut new_inlines = Vec::with_capacity(para.inlines.len() + 2);
    let mut inserted = false;

    for node in &para.inlines {
        if inserted {
            new_inlines.push(node.clone());
            continue;
        }
        if let InlineNode::Run(r) = node {
            let mut run_txt = String::new();
            let plain_only = r.items.iter().all(|it| matches!(it, RunItem::Text(_)));
            if plain_only {
                for it in &r.items {
                    if let RunItem::Text(t) = it {
                        run_txt.push_str(t);
                    }
                }
                let next_seen = seen + run_txt.len();
                if utf8_offset >= seen && utf8_offset <= next_seen {
                    let mut local_off = utf8_offset - seen;
                    while local_off > 0 && !run_txt.is_char_boundary(local_off) {
                        local_off -= 1;
                    }
                    let before = &run_txt[..local_off];
                    let after = &run_txt[local_off..];
                    if !before.is_empty() {
                        new_inlines.push(InlineNode::Run(Run {
                            attrs: r.attrs.clone(),
                            props: r.props.clone(),
                            items: vec![RunItem::Text(before.to_string())],
                        }));
                    }
                    let mut fld = XmlElement::new("w:fldSimple");
                    fld.set_attr("w:instr", format!(" CITATION {} \\l 1033 ", source.tag));
                    let mut cr = XmlElement::new("w:r");
                    let mut ct = XmlElement::new("w:t");
                    ct.children.push(XmlNode::Text(citation_txt.clone()));
                    cr.children.push(XmlNode::Element(ct));
                    fld.children.push(XmlNode::Element(cr));
                    new_inlines.push(InlineNode::Opaque(fld));
                    if !after.is_empty() {
                        new_inlines.push(InlineNode::Run(Run {
                            attrs: r.attrs.clone(),
                            props: r.props.clone(),
                            items: vec![RunItem::Text(after.to_string())],
                        }));
                    }
                    inserted = true;
                    continue;
                }
                seen = next_seen;
            }
        }
        new_inlines.push(node.clone());
    }

    if !inserted {
        let mut fld = XmlElement::new("w:fldSimple");
        fld.set_attr("w:instr", format!(" CITATION {} \\l 1033 ", source.tag));
        let mut cr = XmlElement::new("w:r");
        let mut ct = XmlElement::new("w:t");
        ct.children.push(XmlNode::Text(citation_txt));
        cr.children.push(XmlNode::Element(ct));
        fld.children.push(XmlNode::Element(cr));
        new_inlines.push(InlineNode::Opaque(fld));
    }

    para.inlines = new_inlines;
    para.recompute_summary_mask();
}

#[derive(Debug, Clone)]
pub struct TocSwitches {
    pub min_level: u8,
    pub max_level: u8,
    pub hyperlinks: bool,
    pub omit_page_numbers: bool,
}

impl Default for TocSwitches {
    fn default() -> Self {
        Self {
            min_level: 1,
            max_level: 3,
            hyperlinks: true,
            omit_page_numbers: false,
        }
    }
}

pub fn generate_toc_blocks(doc: &WordDocument, sw: &TocSwitches) -> Vec<Block> {
    let mut out = Vec::new();
    let mut pseudo_page = 1usize;
    for (idx, blk) in doc.body.blocks.iter().enumerate() {
        if idx > 0 && idx % 18 == 0 {
            pseudo_page += 1;
        }
        if let Block::Paragraph(p) = blk {
            if p.props.page_break_before == Some(true) {
                pseudo_page += 1;
            }
            let lvl = p.props.outline_lvl.map(|o| o + 1).or_else(|| {
                p.props.style_id.as_deref().and_then(|s| {
                    s.to_ascii_lowercase()
                        .strip_prefix("heading")
                        .and_then(|n| n.trim().parse::<u8>().ok())
                })
            });
            if let Some(l) = lvl {
                if l >= sw.min_level && l <= sw.max_level {
                    let title = paragraph_plain_text(p).trim().to_string();
                    if !title.is_empty() {
                        let line = if sw.omit_page_numbers {
                            title
                        } else {
                            format!("{}\t{}", title, pseudo_page)
                        };
                        let mut tp = Paragraph::default();
                        tp.props.present = true;
                        tp.props.style_id = Some(format!("TOC{}", l));
                        tp.props.indent_left = Some(Twip(((l - 1) as i32) * 240));
                        tp.inlines.push(InlineNode::Run(Run {
                            attrs: Vec::new(),
                            props: RunProps::default(),
                            items: vec![RunItem::Text(line)],
                        }));
                        tp.recompute_summary_mask();
                        out.push(Block::Paragraph(tp));
                    }
                }
            }
        }
    }
    out
}

pub fn generate_index_blocks(entries: &[(String, usize)]) -> Vec<Block> {
    let mut grouped: BTreeMap<String, BTreeMap<String, Vec<usize>>> = BTreeMap::new();
    for (term, page) in entries {
        let trimmed = term.trim();
        if trimmed.is_empty() {
            continue;
        }
        let bucket = index_bucket_heading(trimmed);
        let pages = grouped
            .entry(bucket)
            .or_default()
            .entry(trimmed.to_string())
            .or_default();
        if !pages.contains(page) {
            pages.push(*page);
            pages.sort_unstable();
        }
    }

    let mut blocks = Vec::new();
    for (bucket, terms) in grouped {
        let mut hp = Paragraph::default();
        hp.props.present = true;
        hp.props.style_id = Some("IndexHeading".to_string());
        let hrp = RunProps {
            present: true,
            bold: Some(true),
            ..RunProps::default()
        };
        hp.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: hrp,
            items: vec![RunItem::Text(bucket)],
        }));
        hp.recompute_summary_mask();
        blocks.push(Block::Paragraph(hp));

        for (term, pages) in terms {
            let p_str = pages
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let mut ep = Paragraph::default();
            ep.inlines.push(InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Text(format!("{}, {}", term, p_str))],
            }));
            ep.recompute_summary_mask();
            blocks.push(Block::Paragraph(ep));
        }
    }
    blocks
}

fn index_bucket_heading(term: &str) -> String {
    let ch = term.chars().next().unwrap_or('#');
    let u = ch as u32;
    if (0xAC00..=0xD7A3).contains(&u) {
        const CHOSUNG: [char; 19] = [
            '\u{3131}', '\u{3132}', '\u{3134}', '\u{3137}', '\u{3138}', '\u{3139}', '\u{3141}',
            '\u{3142}', '\u{3143}', '\u{3145}', '\u{3146}', '\u{3147}', '\u{3148}', '\u{3149}',
            '\u{314A}', '\u{314B}', '\u{314C}', '\u{314D}', '\u{314E}',
        ];
        let idx = ((u - 0xAC00) / 588) as usize;
        return CHOSUNG.get(idx).copied().unwrap_or('#').to_string();
    }
    if ch.is_alphabetic() {
        return ch.to_uppercase().to_string();
    }
    "#".to_string()
}

pub fn evaluate_table_formula(
    table: &Table,
    row_idx: usize,
    col_idx: usize,
    raw_formula: &str,
) -> Result<f64, crate::EngineError> {
    evaluate_table_formula_inner(table, row_idx, col_idx, raw_formula)
        .map_err(crate::EngineError::from)
}

fn evaluate_table_formula_inner(
    table: &Table,
    row_idx: usize,
    col_idx: usize,
    raw_formula: &str,
) -> Result<f64, String> {
    let expr = raw_formula.trim().trim_start_matches('=').trim();
    let upper = expr.to_ascii_uppercase();
    if let Some((fn_name, arg_str)) = split_fn_call(&upper) {
        match fn_name {
            "SUM" => {
                let vals = resolve_formula_values(table, row_idx, col_idx, arg_str);
                Ok(vals.into_iter().sum())
            }
            "AVERAGE" => {
                let vals = resolve_formula_values(table, row_idx, col_idx, arg_str);
                if vals.is_empty() {
                    Ok(0.0)
                } else {
                    Ok(vals.iter().sum::<f64>() / (vals.len() as f64))
                }
            }
            "COUNT" => {
                let vals = resolve_formula_values(table, row_idx, col_idx, arg_str);
                Ok(vals.len() as f64)
            }
            "MIN" => {
                let vals = resolve_formula_values(table, row_idx, col_idx, arg_str);
                Ok(vals.into_iter().fold(f64::INFINITY, f64::min))
            }
            "MAX" => {
                let vals = resolve_formula_values(table, row_idx, col_idx, arg_str);
                Ok(vals.into_iter().fold(f64::NEG_INFINITY, f64::max))
            }
            "PRODUCT" => {
                let vals = resolve_formula_values(table, row_idx, col_idx, arg_str);
                if vals.is_empty() {
                    Ok(0.0)
                } else {
                    Ok(vals.into_iter().product())
                }
            }
            "ABS" => {
                let v = evaluate_table_formula(table, row_idx, col_idx, arg_str)?;
                Ok(v.abs())
            }
            "INT" => {
                let v = evaluate_table_formula(table, row_idx, col_idx, arg_str)?;
                Ok(v.floor())
            }
            "ROUND" => {
                let parts: Vec<&str> = arg_str.split(',').collect();
                if parts.len() == 2 {
                    let v = evaluate_table_formula(table, row_idx, col_idx, parts[0])?;
                    let digits = parts[1].trim().parse::<i32>().unwrap_or(0);
                    let factor = 10f64.powi(digits);
                    Ok((v * factor).round() / factor)
                } else {
                    Err("ROUND requires 2 arguments".to_string())
                }
            }
            "IF" => {
                let parts: Vec<&str> = arg_str.split(',').collect();
                if parts.len() == 3 {
                    let cond = eval_formula_condition(table, row_idx, col_idx, parts[0])?;
                    if cond {
                        evaluate_table_formula(table, row_idx, col_idx, parts[1])
                            .map_err(String::from)
                    } else {
                        evaluate_table_formula(table, row_idx, col_idx, parts[2])
                            .map_err(String::from)
                    }
                } else {
                    Err("IF requires 3 arguments".to_string())
                }
            }
            _ => Err(format!("Unknown table formula function: {}", fn_name)),
        }
    } else if let Some((r, c)) = parse_a1_ref(&upper) {
        cell_numeric_value(table, r, c).ok_or_else(|| format!("Non-numeric cell at ({}, {})", r, c))
    } else {
        upper
            .parse::<f64>()
            .map_err(|_| format!("Cannot parse numeric expression: {}", expr))
    }
}

fn split_fn_call(s: &str) -> Option<(&str, &str)> {
    let open = s.find('(')?;
    if !s.ends_with(')') {
        return None;
    }
    let name = s[..open].trim();
    if name.chars().all(|c| c.is_ascii_alphabetic()) {
        Some((name, &s[open + 1..s.len() - 1]))
    } else {
        None
    }
}

fn eval_formula_condition(
    table: &Table,
    row_idx: usize,
    col_idx: usize,
    cond_str: &str,
) -> Result<bool, String> {
    for op in [">=", "<=", "<>", "!=", "==", "=", ">", "<"] {
        if let Some(pos) = cond_str.find(op) {
            let lv = evaluate_table_formula(table, row_idx, col_idx, &cond_str[..pos])?;
            let rv = evaluate_table_formula(table, row_idx, col_idx, &cond_str[pos + op.len()..])?;
            return Ok(match op {
                ">=" => lv >= rv,
                "<=" => lv <= rv,
                "<>" | "!=" => (lv - rv).abs() >= 1e-9,
                "==" | "=" => (lv - rv).abs() < 1e-9,
                ">" => lv > rv,
                "<" => lv < rv,
                _ => false,
            });
        }
    }
    let v = evaluate_table_formula(table, row_idx, col_idx, cond_str)?;
    Ok(v.abs() >= 1e-9)
}

fn resolve_formula_values(
    table: &Table,
    row_idx: usize,
    col_idx: usize,
    arg_str: &str,
) -> Vec<f64> {
    let mut vals = Vec::new();
    for seg in arg_str.split(',') {
        let t = seg.trim();
        match t {
            "ABOVE" => {
                let mut r = row_idx;
                while r > 0 {
                    r -= 1;
                    if let Some(v) = cell_numeric_value(table, r, col_idx) {
                        vals.push(v);
                    } else if !vals.is_empty() {
                        break;
                    }
                }
            }
            "BELOW" => {
                for r in (row_idx + 1)..table.rows.len() {
                    if let Some(v) = cell_numeric_value(table, r, col_idx) {
                        vals.push(v);
                    } else if !vals.is_empty() {
                        break;
                    }
                }
            }
            "LEFT" => {
                let mut c = col_idx;
                while c > 0 {
                    c -= 1;
                    if let Some(v) = cell_numeric_value(table, row_idx, c) {
                        vals.push(v);
                    }
                }
            }
            "RIGHT" => {
                if let Some(row) = table.rows.get(row_idx) {
                    for c in (col_idx + 1)..row.cells.len() {
                        if let Some(v) = cell_numeric_value(table, row_idx, c) {
                            vals.push(v);
                        }
                    }
                }
            }
            _ => {
                if let Some(colon) = t.find(':') {
                    if let (Some((r0, c0)), Some((r1, c1))) =
                        (parse_a1_ref(&t[..colon]), parse_a1_ref(&t[colon + 1..]))
                    {
                        for r in r0.min(r1)..=r0.max(r1) {
                            for c in c0.min(c1)..=c0.max(c1) {
                                if let Some(v) = cell_numeric_value(table, r, c) {
                                    vals.push(v);
                                }
                            }
                        }
                    }
                } else if let Some((r, c)) = parse_a1_ref(t) {
                    if let Some(v) = cell_numeric_value(table, r, c) {
                        vals.push(v);
                    }
                } else if let Ok(num) = t.parse::<f64>() {
                    vals.push(num);
                }
            }
        }
    }
    vals
}

fn parse_a1_ref(s: &str) -> Option<(usize, usize)> {
    let t = s.trim();
    let alpha_len = t.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    if alpha_len == 0 || alpha_len >= t.len() {
        return None;
    }
    let mut col = 0usize;
    for b in t[..alpha_len].bytes() {
        col = col * 26 + ((b.to_ascii_uppercase() - b'A') as usize + 1);
    }
    let row_1 = t[alpha_len..].parse::<usize>().ok()?;
    if row_1 == 0 || col == 0 {
        return None;
    }
    Some((row_1 - 1, col - 1))
}

fn cell_numeric_value(table: &Table, row_idx: usize, col_idx: usize) -> Option<f64> {
    let cell = table.rows.get(row_idx)?.cells.get(col_idx)?;
    let mut txt = String::new();
    for blk in &cell.blocks {
        if let Block::Paragraph(p) = blk {
            txt.push_str(&paragraph_plain_text(p));
        }
    }
    let cleaned: String = txt
        .trim()
        .chars()
        .filter(|&c| c != ',' && c != '$' && c != '\u{20A9}')
        .collect();
    cleaned.parse::<f64>().ok()
}
