// SPDX-License-Identifier: MIT OR Apache-2.0
//! Document-level `BIBLIOGRAPHY` / `CITATION` field updates from `customXml`
//! `<b:Sources>` and core tabular mail-merge (`MERGEFIELD`, `IF`, `NEXT`,
//! `NEXTIF`, `SKIPIF`) over host-supplied rows.

use std::collections::BTreeMap;

use docx4_fields::{
    parse_ooxml_sources_xml, serialize_ooxml_sources_xml, BibliographyCatalog, BibliographyLimits,
    BibliographyStyle, FieldEvalContext, FieldKind, ParsedField,
};
use docx4_model::{
    Block, Body, InlineNode, Paragraph, Run, RunItem, RunProps, SectionBreakKind, WordDocument,
};
use docx4_xml::XmlElement;

use crate::{Docx, DocxDiagnostic};

const CUSTOM_XML_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
const CUSTOM_XML_PROPS_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps";
const CUSTOM_XML_PROPS_CT: &str =
    "application/vnd.openxmlformats-officedocument.customXmlProperties+xml";
const BIB_ITEM_GUID: &str = "{B8B1E43C-6B9B-4A5C-9F25-3C1D2E7A4B10}";

/// Default Fail-Closed ceiling on mail-merge input rows.
pub const DEFAULT_MAX_MAIL_MERGE_RECORDS: usize = 10_000;

/// Result of executing a tabular mail merge against a template document.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TabularMailMergeResult {
    /// Combined document with one section per emitted record.
    pub merged_document: WordDocument,
    /// Individual per-record documents in emission order.
    pub per_record_documents: Vec<WordDocument>,
    pub records_emitted: usize,
    pub records_skipped: usize,
}

impl Docx {
    /// Reads the ECMA-376 `<b:Sources>` bibliography catalog from
    /// `customXml/item*.xml` under explicit [`BibliographyLimits`].
    pub fn bibliography_with_limits(
        &self,
        limits: &BibliographyLimits,
    ) -> Result<Option<BibliographyCatalog>, DocxDiagnostic> {
        let mut total_bytes = 0usize;
        for (path, payload) in &self.package.entries {
            let Some(rest) = path.strip_prefix("customXml/item") else {
                continue;
            };
            if !rest.ends_with(".xml") || !rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                continue;
            }
            let bytes = payload.bytes();
            total_bytes = total_bytes.saturating_add(bytes.len());
            if total_bytes > limits.max_xml_bytes {
                return Err(DocxDiagnostic::new(
                    "E_BIB_LIMIT",
                    format!(
                        "customXml bibliography scan exceeded {} bytes",
                        limits.max_xml_bytes
                    ),
                    "Raise BibliographyLimits::max_xml_bytes or reduce customXml size.",
                )
                .with_part(path.clone()));
            }
            match parse_ooxml_sources_xml(bytes, limits) {
                Ok(cat) => return Ok(Some(cat)),
                Err(docx4_fields::BibliographyError::NotSourcesRoot(_)) => continue,
                Err(e) => {
                    return Err(DocxDiagnostic::new(
                        "E_BIB_PARSE",
                        e.to_string(),
                        "Inspect customXml b:Sources XML syntax and bounds.",
                    )
                    .with_part(path.clone()));
                }
            }
        }
        Ok(None)
    }

    /// Reads the ECMA-376 `<b:Sources>` bibliography catalog using default limits.
    pub fn bibliography(&self) -> Result<Option<BibliographyCatalog>, DocxDiagnostic> {
        self.bibliography_with_limits(&BibliographyLimits::default())
    }

    /// Writes `catalog` into `customXml/item1.xml` (along with `itemProps1.xml`,
    /// relationships, and content types) so `CITATION` and `BIBLIOGRAPHY` fields
    /// round-trip in OOXML packages.
    pub fn set_bibliography(
        &mut self,
        catalog: &BibliographyCatalog,
    ) -> Result<(), DocxDiagnostic> {
        let item_part = "customXml/item1.xml";
        let props_part = "customXml/itemProps1.xml";
        let item_rels_part = "customXml/_rels/item1.xml.rels";

        let sources_xml = serialize_ooxml_sources_xml(catalog);
        let props_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\
             <ds:datastoreItem ds:itemID=\"{BIB_ITEM_GUID}\" \
             xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\">\
             <ds:schemaRefs><ds:schemaRef ds:uri=\"{}\"/></ds:schemaRefs></ds:datastoreItem>",
            docx4_fields::BIBLIOGRAPHY_NAMESPACE
        );
        let item_rels_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
             <Relationship Id=\"rId1\" Type=\"{CUSTOM_XML_PROPS_REL_TYPE}\" Target=\"itemProps1.xml\"/>\
             </Relationships>"
        );

        self.package.update_part(item_part, sources_xml)?;
        self.package
            .update_part(props_part, props_xml.into_bytes())?;
        self.package
            .update_part(item_rels_part, item_rels_xml.into_bytes())?;

        let main_part = self.package.main_document_part_name();
        self.package.ensure_part_relationship(
            &main_part,
            CUSTOM_XML_REL_TYPE,
            "../customXml/item1.xml",
        )?;
        if let Some(ct) = self.package.content_types.as_mut() {
            ct.overrides
                .insert(props_part.to_string(), CUSTOM_XML_PROPS_CT.to_string());
            let ct_xml = ct.serialize_xml();
            self.package.update_part("[Content_Types].xml", ct_xml)?;
        }
        Ok(())
    }

    /// Updates all `CITATION` and `BIBLIOGRAPHY` fields (both simple `<w:fldSimple>`
    /// and complex `<w:fldChar>` + `<w:instrText>`) in the document body from the
    /// package's `customXml` `<b:Sources>` part. Returns the number of fields updated.
    pub fn update_citations_and_bibliography(
        &mut self,
        style_override: Option<BibliographyStyle>,
    ) -> Result<usize, DocxDiagnostic> {
        let Some(mut catalog) = self.bibliography()? else {
            return Ok(0);
        };
        if let Some(st) = style_override {
            catalog.style = st;
        }
        let mut fctx = FieldEvalContext::new();
        fctx.bibliography = Some(catalog);

        // Pass 1: update CITATION fields (records citation order in `fctx.cited_tags`).
        let mut updated = 0usize;
        for blk in &mut self.document.body.blocks {
            updated += update_bib_fields_in_block(blk, &mut fctx, false);
        }
        // Pass 2: update BIBLIOGRAPHY fields using collected `cited_tags`.
        for blk in &mut self.document.body.blocks {
            updated += update_bib_fields_in_block(blk, &mut fctx, true);
        }
        Ok(updated)
    }

    /// Executes a tabular mail merge (`MERGEFIELD`, `IF`, `NEXT`, `NEXTIF`,
    /// `SKIPIF`) over host-supplied `rows`, capped at `max_records`.
    pub fn execute_tabular_mail_merge(
        &self,
        rows: &[BTreeMap<String, String>],
        max_records: usize,
    ) -> Result<TabularMailMergeResult, DocxDiagnostic> {
        execute_tabular_mail_merge_doc(&self.document, rows, max_records).map_err(|msg| {
            DocxDiagnostic::new(
                "E_MAIL_MERGE_LIMIT",
                msg,
                "Reduce input row count or increase max_records.",
            )
        })
    }
}

fn update_bib_fields_in_block(
    block: &mut Block,
    fctx: &mut FieldEvalContext,
    bib_pass: bool,
) -> usize {
    match block {
        Block::Paragraph(p) => update_bib_fields_in_paragraph(p, fctx, bib_pass),
        Block::Table(t) => {
            let mut n = 0;
            for r in &mut t.rows {
                for c in &mut r.cells {
                    for cb in &mut c.blocks {
                        n += update_bib_fields_in_block(cb, fctx, bib_pass);
                    }
                }
            }
            n
        }
        Block::Sdt(sdt) => {
            let mut n = 0;
            for cb in &mut sdt.blocks {
                n += update_bib_fields_in_block(cb, fctx, bib_pass);
            }
            n
        }
        Block::Opaque(_) => 0,
    }
}

fn lines_to_run_items(text: &str) -> Vec<RunItem> {
    let parts: Vec<&str> = text.split('\n').collect();
    let mut items = Vec::with_capacity(parts.len() * 2);
    for (idx, line) in parts.iter().enumerate() {
        if idx > 0 {
            items.push(RunItem::Break(None));
        }
        items.push(RunItem::Text((*line).to_string()));
    }
    items
}

fn matches_bib_pass(kind: &FieldKind, bib_pass: bool) -> bool {
    if bib_pass {
        matches!(kind, FieldKind::Bibliography { .. })
    } else {
        matches!(kind, FieldKind::Citation { .. })
    }
}

fn update_bib_fields_in_paragraph(
    p: &mut Paragraph,
    fctx: &mut FieldEvalContext,
    bib_pass: bool,
) -> usize {
    let mut updated = 0usize;

    // 1. Simple fields (<w:fldSimple>).
    for node in &mut p.inlines {
        if let InlineNode::SimpleField(fld) = node {
            let pf = ParsedField::parse(&fld.instr);
            if matches_bib_pass(&pf.kind, bib_pass) {
                let cached = fld.plain_text();
                let eval = fctx.evaluate(&pf, Some(&cached));
                if !eval.is_empty() {
                    let props = fld
                        .children
                        .iter()
                        .find_map(|c| match c {
                            InlineNode::Run(r) => Some(r.props.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    fld.children = vec![InlineNode::Run(Run {
                        attrs: Vec::new(),
                        props,
                        items: lines_to_run_items(&eval),
                    })];
                    updated += 1;
                }
            }
        }
    }

    // 2. Complex fields (<w:fldChar w:fldCharType="begin|separate|end"> + <w:instrText>).
    let ranges = find_top_level_complex_fields(&p.inlines);
    if !ranges.is_empty() {
        let mut rebuilt = Vec::with_capacity(p.inlines.len());
        let mut pos = 0usize;
        for range in ranges {
            rebuilt.extend_from_slice(&p.inlines[pos..range.begin_idx]);
            let pf = ParsedField::parse(&range.instr);
            if matches_bib_pass(&pf.kind, bib_pass) {
                let eval = fctx.evaluate(&pf, Some(&range.cached));
                if !eval.is_empty() {
                    // Keep begin..=separate intact, replace display runs before end.
                    let sep = range.separate_idx.unwrap_or(range.end_idx);
                    if range.separate_idx.is_some() {
                        rebuilt.extend_from_slice(&p.inlines[range.begin_idx..=sep]);
                    } else {
                        rebuilt.extend_from_slice(&p.inlines[range.begin_idx..range.end_idx]);
                        rebuilt.push(make_fld_char_run("separate"));
                    }
                    rebuilt.push(InlineNode::Run(Run {
                        attrs: Vec::new(),
                        props: range.display_props,
                        items: lines_to_run_items(&eval),
                    }));
                    rebuilt.push(p.inlines[range.end_idx].clone());
                    updated += 1;
                    pos = range.end_idx + 1;
                    continue;
                }
            }
            rebuilt.extend_from_slice(&p.inlines[range.begin_idx..=range.end_idx]);
            pos = range.end_idx + 1;
        }
        rebuilt.extend_from_slice(&p.inlines[pos..]);
        p.inlines = rebuilt;
    }

    if updated > 0 {
        p.recompute_summary_mask();
    }
    updated
}

struct ComplexFieldRange {
    begin_idx: usize,
    separate_idx: Option<usize>,
    end_idx: usize,
    instr: String,
    cached: String,
    display_props: RunProps,
}

fn run_fld_char_type(run: &Run) -> Option<&str> {
    for item in &run.items {
        if let RunItem::Opaque(el) = item {
            if el.local_name() == "fldChar" {
                return el.attr("w:fldCharType").or_else(|| el.attr("fldCharType"));
            }
        }
    }
    None
}

fn run_instr_text(run: &Run) -> String {
    let mut out = String::new();
    for item in &run.items {
        if let RunItem::Opaque(el) = item {
            if el.local_name() == "instrText" {
                out.push_str(&el.text_concat());
            }
        }
    }
    out
}

fn run_plain_text(run: &Run) -> String {
    let mut out = String::new();
    for item in &run.items {
        if let RunItem::Text(t) = item {
            out.push_str(t);
        }
    }
    out
}

fn make_fld_char_run(kind: &str) -> InlineNode {
    let mut el = XmlElement::new("w:fldChar");
    el.set_attr("w:fldCharType", kind);
    InlineNode::Run(Run {
        attrs: Vec::new(),
        props: RunProps::default(),
        items: vec![RunItem::Opaque(el)],
    })
}

/// Locates top-level complex fields (handling nested `{ ... }` field instructions).
fn find_top_level_complex_fields(inlines: &[InlineNode]) -> Vec<ComplexFieldRange> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut begin_idx = 0usize;
    let mut separate_idx: Option<usize> = None;
    let mut instr = String::new();
    let mut cached = String::new();
    let mut display_props: Option<RunProps> = None;

    for (idx, node) in inlines.iter().enumerate() {
        let InlineNode::Run(run) = node else {
            continue;
        };
        match run_fld_char_type(run) {
            Some("begin") => {
                if depth == 0 {
                    begin_idx = idx;
                    separate_idx = None;
                    instr.clear();
                    cached.clear();
                    display_props = None;
                } else if separate_idx.is_none() {
                    instr.push('{');
                }
                depth += 1;
            }
            Some("separate") => {
                if depth == 1 && separate_idx.is_none() {
                    separate_idx = Some(idx);
                }
            }
            Some("end") => {
                if depth == 0 {
                    continue;
                }
                depth -= 1;
                if depth == 0 {
                    out.push(ComplexFieldRange {
                        begin_idx,
                        separate_idx,
                        end_idx: idx,
                        instr: instr.trim().to_string(),
                        cached: cached.clone(),
                        display_props: display_props.take().unwrap_or_default(),
                    });
                } else if separate_idx.is_none() {
                    instr.push('}');
                }
            }
            _ => {
                if depth > 0 {
                    if separate_idx.is_none() {
                        instr.push_str(&run_instr_text(run));
                    } else if depth == 1 {
                        if display_props.is_none() && !run_plain_text(run).is_empty() {
                            display_props = Some(run.props.clone());
                        }
                        cached.push_str(&run_plain_text(run));
                    }
                }
            }
        }
    }
    out
}

/// Core tabular mail-merge engine supporting `<w:fldSimple>`, complex
/// `<w:fldChar>` fields (including nested `IF` + `MERGEFIELD`), `«Field»`
/// guillemets, and `{{ MERGEFIELD/IF/NEXT/NEXTIF/SKIPIF }}` placeholders.
pub fn execute_tabular_mail_merge_doc(
    template: &WordDocument,
    rows: &[BTreeMap<String, String>],
    max_records: usize,
) -> Result<TabularMailMergeResult, String> {
    if rows.len() > max_records {
        return Err(format!(
            "mail-merge row count {} exceeds max_records limit {}",
            rows.len(),
            max_records
        ));
    }

    let mut per_record = Vec::new();
    let mut combined_blocks: Vec<Block> = Vec::new();
    let mut cursor = 0usize;
    let mut emitted = 0usize;
    let mut skipped = 0usize;

    while cursor < rows.len() {
        let mut fctx = FieldEvalContext::new();
        fctx.merge_records = rows.to_vec();
        fctx.merge_record_index = cursor;
        fctx.merge_record_skipped = false;

        let mut evaluated_blocks = Vec::with_capacity(template.body.blocks.len());
        for blk in &template.body.blocks {
            let eb = merge_block(blk, &mut fctx);
            if fctx.merge_record_skipped {
                break;
            }
            evaluated_blocks.push(eb);
        }

        if fctx.merge_record_skipped {
            skipped += 1;
            cursor = fctx.merge_record_index.max(cursor) + 1;
            continue;
        }

        emitted += 1;
        let mut single = template.clone();
        single.body.blocks = evaluated_blocks.clone();
        per_record.push(single);

        if !combined_blocks.is_empty() {
            let mut sep = Paragraph::default();
            sep.props.present = true;
            let mut sect = template.body.final_sect_pr.clone().unwrap_or_default();
            sect.break_kind = SectionBreakKind::NextPage;
            sep.props.sect_pr = Some(sect);
            sep.recompute_summary_mask();
            combined_blocks.push(Block::Paragraph(sep));
        }
        combined_blocks.extend(evaluated_blocks);
        cursor = fctx.merge_record_index.max(cursor) + 1;
    }

    let mut merged = template.clone();
    merged.body = Body {
        attrs: template.body.attrs.clone(),
        blocks: combined_blocks,
        final_sect_pr: template.body.final_sect_pr.clone(),
    };

    Ok(TabularMailMergeResult {
        merged_document: merged,
        per_record_documents: per_record,
        records_emitted: emitted,
        records_skipped: skipped,
    })
}

fn is_mail_merge_field(kind: &FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::MergeField { .. }
            | FieldKind::If { .. }
            | FieldKind::Next
            | FieldKind::NextIf { .. }
            | FieldKind::SkipIf { .. }
    )
}

fn merge_block(blk: &Block, fctx: &mut FieldEvalContext) -> Block {
    match blk {
        Block::Paragraph(p) => Block::Paragraph(merge_paragraph(p, fctx)),
        Block::Table(t) => {
            let mut nt = t.clone();
            for row in &mut nt.rows {
                for cell in &mut row.cells {
                    let mut out = Vec::with_capacity(cell.blocks.len());
                    for cb in &cell.blocks {
                        let eb = merge_block(cb, fctx);
                        if fctx.merge_record_skipped {
                            return Block::Table(nt);
                        }
                        out.push(eb);
                    }
                    cell.blocks = out;
                }
            }
            nt.recompute_summary_mask();
            Block::Table(nt)
        }
        Block::Sdt(sdt) => {
            let mut ns = sdt.clone();
            let mut out = Vec::with_capacity(sdt.blocks.len());
            for cb in &sdt.blocks {
                let eb = merge_block(cb, fctx);
                if fctx.merge_record_skipped {
                    return Block::Sdt(ns);
                }
                out.push(eb);
            }
            ns.blocks = out;
            ns.recompute_summary_mask();
            Block::Sdt(ns)
        }
        Block::Opaque(el) => Block::Opaque(el.clone()),
    }
}

fn merge_paragraph(p: &Paragraph, fctx: &mut FieldEvalContext) -> Paragraph {
    let mut np = p.clone();

    // First expand complex mail-merge fields (which may nest IF + MERGEFIELD).
    let ranges = find_top_level_complex_fields(&np.inlines);
    if !ranges.is_empty() {
        let mut rebuilt = Vec::with_capacity(np.inlines.len());
        let mut pos = 0usize;
        for range in ranges {
            rebuilt.extend_from_slice(&np.inlines[pos..range.begin_idx]);
            let pf = ParsedField::parse(&range.instr);
            if is_mail_merge_field(&pf.kind) {
                let val = fctx.evaluate(&pf, Some(&range.cached));
                if fctx.merge_record_skipped {
                    return np;
                }
                if !val.is_empty() {
                    rebuilt.push(InlineNode::Run(Run {
                        attrs: Vec::new(),
                        props: range.display_props,
                        items: lines_to_run_items(&val),
                    }));
                }
            } else {
                rebuilt.extend_from_slice(&np.inlines[range.begin_idx..=range.end_idx]);
            }
            pos = range.end_idx + 1;
        }
        rebuilt.extend_from_slice(&np.inlines[pos..]);
        np.inlines = rebuilt;
    }

    // Then expand SimpleField, inline text `«Field»` / `{{ ... }}`, and legacy Opaque fldSimple.
    let mut final_inlines = Vec::with_capacity(np.inlines.len());
    for node in &np.inlines {
        match node {
            InlineNode::SimpleField(fld) => {
                let pf = ParsedField::parse(&fld.instr);
                if is_mail_merge_field(&pf.kind) {
                    let cached = fld.plain_text();
                    let val = fctx.evaluate(&pf, Some(&cached));
                    if fctx.merge_record_skipped {
                        return np;
                    }
                    if !val.is_empty() {
                        let props = fld
                            .children
                            .iter()
                            .find_map(|c| match c {
                                InlineNode::Run(r) => Some(r.props.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        final_inlines.push(InlineNode::Run(Run {
                            attrs: Vec::new(),
                            props,
                            items: lines_to_run_items(&val),
                        }));
                    }
                } else {
                    final_inlines.push(node.clone());
                }
            }
            InlineNode::Run(r) => {
                let mut nr = r.clone();
                for it in &mut nr.items {
                    if let RunItem::Text(t) = it {
                        *t = expand_inline_merge_placeholders(t, fctx);
                        if fctx.merge_record_skipped {
                            return np;
                        }
                    }
                }
                final_inlines.push(InlineNode::Run(nr));
            }
            InlineNode::Opaque(el) if el.local_name() == "fldSimple" => {
                let instr = el.attr("w:instr").unwrap_or("");
                let pf = ParsedField::parse(instr);
                if is_mail_merge_field(&pf.kind) {
                    let val = fctx.evaluate(&pf, None);
                    if fctx.merge_record_skipped {
                        return np;
                    }
                    if !val.is_empty() {
                        final_inlines.push(InlineNode::Run(Run {
                            attrs: Vec::new(),
                            props: RunProps::default(),
                            items: lines_to_run_items(&val),
                        }));
                    }
                } else {
                    final_inlines.push(node.clone());
                }
            }
            other => final_inlines.push(other.clone()),
        }
    }
    np.inlines = final_inlines;
    np.recompute_summary_mask();
    np
}

fn expand_inline_merge_placeholders(input: &str, fctx: &mut FieldEvalContext) -> String {
    if !input.contains('\u{00AB}') && !input.contains("{{") {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        if let Some(after_g) = rest.strip_prefix('\u{00AB}') {
            if let Some(end_g) = after_g.find('\u{00BB}') {
                let name = after_g[..end_g].trim();
                if let Some(val) = fctx.current_merge_value(name) {
                    out.push_str(val);
                }
                rest = &after_g[end_g + '\u{00BB}'.len_utf8()..];
                continue;
            }
        }
        if let Some(after_b) = rest.strip_prefix("{{") {
            if let Some(end_b) = after_b.find("}}") {
                let instr = after_b[..end_b].trim();
                let pf = ParsedField::parse(instr);
                let val = if is_mail_merge_field(&pf.kind) {
                    fctx.evaluate(&pf, None)
                } else {
                    fctx.current_merge_value(instr).unwrap_or("").to_string()
                };
                if fctx.merge_record_skipped {
                    return out;
                }
                out.push_str(&val);
                rest = &after_b[end_b + 2..];
                continue;
            }
        }
        if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    out
}
