// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deep `[MS-DOC]` structural validator, statistics extractor, heading outline builder,
//! table grid extractor, and hyperlink/cross-reference inventory for `DocBinDocument`.

use crate::bookmarks_fields_shapes::{parse_word_field_instruction, DocFieldKind};
use crate::cfb::CfbContainer;
use crate::fib::{FcLcb, WordFib};
use crate::tables_notes_fields::{DocBlock, DocInline, DocParagraph, DocTable};
use crate::DocBinDocument;

/// Severity level for a structural integrity check finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegritySeverity {
    Info,
    Warning,
    Error,
}

/// Single structural integrity observation on a CFB container or `[MS-DOC]` document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocIntegrityFinding {
    pub severity: IntegritySeverity,
    pub code: &'static str,
    pub detail: String,
}

/// Aggregated structural validation report for a `[MS-DOC]` binary container.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocIntegrityReport {
    pub findings: Vec<DocIntegrityFinding>,
}

impl DocIntegrityReport {
    /// Returns true if no `Error`-severity findings were recorded.
    pub fn is_valid(&self) -> bool {
        !self
            .findings
            .iter()
            .any(|f| f.severity == IntegritySeverity::Error)
    }

    fn push(&mut self, severity: IntegritySeverity, code: &'static str, detail: String) {
        self.findings.push(DocIntegrityFinding {
            severity,
            code,
            detail,
        });
    }
}

/// Quantitative statistics collected across all stories of a `DocBinDocument`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocStatistics {
    pub paragraph_count: usize,
    pub table_count: usize,
    pub table_row_count: usize,
    pub table_cell_count: usize,
    pub word_count: usize,
    pub char_count: usize,
    pub hyperlink_count: usize,
    pub field_count: usize,
    pub footnote_count: usize,
    pub endnote_count: usize,
    pub comment_count: usize,
    pub bookmark_count: usize,
    pub blip_count: usize,
    pub style_count: usize,
    pub font_count: usize,
    pub list_count: usize,
    pub section_count: usize,
}

/// Heading entry in a document outline extracted from paragraph outline levels or Heading styles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocOutlineEntry {
    pub level: u8,
    pub text: String,
    pub block_index: usize,
    pub cp_start: u32,
}

/// Extracted hyperlink or internal cross-reference from document fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocLinkEntry {
    pub kind: DocFieldKind,
    pub target: String,
    pub display_text: String,
    pub is_external: bool,
}

/// Validates a CFB container and FIB table-stream pointers against stream sizes and structural invariants.
pub fn validate_doc_binary_integrity(
    cfb: &CfbContainer,
    fib: &WordFib,
    table_stream_len: usize,
) -> DocIntegrityReport {
    let mut report = DocIntegrityReport::default();
    if let Err(e) = cfb.validate_directory_tree() {
        report.push(
            IntegritySeverity::Error,
            "CFB_DIR_TREE_INVALID",
            format!("{:?}", e),
        );
    }
    let named_pairs: [(&str, FcLcb); 14] = [
        ("stshf", fib.fc_lcb.stshf),
        ("plcfsed", fib.fc_lcb.plcfsed),
        ("plcfhdd", fib.fc_lcb.plcfhdd),
        ("plcfbte_chpx", fib.fc_lcb.plcfbte_chpx),
        ("plcfbte_papx", fib.fc_lcb.plcfbte_papx),
        ("sttbf_ffn", fib.fc_lcb.sttbf_ffn),
        ("sttbf_bkmk", fib.fc_lcb.sttbf_bkmk),
        ("plcfbkf", fib.fc_lcb.plcfbkf),
        ("plcfbkl", fib.fc_lcb.plcfbkl),
        ("dop", fib.fc_lcb.dop),
        ("clx", fib.fc_lcb.clx),
        ("dgg_info", fib.fc_lcb.dgg_info),
        ("plf_lst", fib.fc_lcb.plf_lst),
        ("plf_lfo", fib.fc_lcb.plf_lfo),
    ];
    for (name, pair) in named_pairs {
        if pair.lcb == 0 {
            continue;
        }
        let end = (pair.fc as u64).saturating_add(pair.lcb as u64);
        if end > table_stream_len as u64 {
            let sev = if name == "clx" {
                IntegritySeverity::Error
            } else {
                IntegritySeverity::Warning
            };
            report.push(
                sev,
                "FIB_FCLCB_OUT_OF_BOUNDS",
                format!(
                    "{}: fc={} lcb={} exceeds table stream len {}",
                    name, pair.fc, pair.lcb, table_stream_len
                ),
            );
        }
    }
    if fib.base.is_encrypted {
        report.push(
            IntegritySeverity::Info,
            "DOC_ENCRYPTED",
            format!(
                "xor={} l_key={}",
                fib.base.is_xor_obfuscated, fib.base.l_key
            ),
        );
    }
    report
}

/// Computes comprehensive structural and textual statistics for a decoded `DocBinDocument`.
pub fn compute_doc_statistics(doc: &DocBinDocument) -> DocStatistics {
    let mut stats = DocStatistics {
        footnote_count: doc.stories.footnotes.len(),
        endnote_count: doc.stories.endnotes.len(),
        comment_count: doc.stories.comments.len(),
        bookmark_count: doc.bookmarks.len(),
        blip_count: doc.blips.len(),
        style_count: doc.styles.len(),
        font_count: doc.fonts.len(),
        list_count: doc.lists.len(),
        section_count: doc.sections.len().max(1),
        ..DocStatistics::default()
    };
    accumulate_block_stats(&doc.stories.main_blocks, &mut stats);
    accumulate_block_stats(&doc.stories.textbox_blocks, &mut stats);
    stats
}

fn accumulate_block_stats(blocks: &[DocBlock], stats: &mut DocStatistics) {
    for blk in blocks {
        match blk {
            DocBlock::Paragraph(p) => accumulate_para_stats(p, stats),
            DocBlock::Table(t) => accumulate_table_stats(t, stats),
        }
    }
}

fn accumulate_para_stats(p: &DocParagraph, stats: &mut DocStatistics) {
    stats.paragraph_count += 1;
    let mut para_text = String::new();
    for inl in &p.inlines {
        match inl {
            DocInline::Text { text, .. } => para_text.push_str(text),
            DocInline::Tab(_) => para_text.push(' '),
            DocInline::LineBreak(_) => para_text.push(' '),
            DocInline::Field {
                instruction,
                cached_result,
                ..
            } => {
                stats.field_count += 1;
                let parsed = parse_word_field_instruction(instruction);
                if parsed.kind == DocFieldKind::Hyperlink {
                    stats.hyperlink_count += 1;
                }
                para_text.push_str(cached_result);
            }
            _ => {}
        }
    }
    stats.char_count += para_text.chars().count();
    stats.word_count += para_text.split_whitespace().count();
}

fn accumulate_table_stats(t: &DocTable, stats: &mut DocStatistics) {
    stats.table_count += 1;
    stats.table_row_count += t.rows.len();
    for row in &t.rows {
        stats.table_cell_count += row.cells.len();
        for cell in &row.cells {
            accumulate_block_stats(&cell.blocks, stats);
        }
    }
}

/// Extracts a hierarchical document outline from paragraph outline levels and `Heading1..Heading9` styles.
pub fn extract_document_outline(doc: &DocBinDocument) -> Vec<DocOutlineEntry> {
    let mut outline = Vec::new();
    for (idx, blk) in doc.stories.main_blocks.iter().enumerate() {
        let DocBlock::Paragraph(p) = blk else {
            continue;
        };
        let level = infer_para_heading_level(p);
        let Some(lvl) = level else { continue };
        let text = collect_paragraph_plain_text(p);
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            outline.push(DocOutlineEntry {
                level: lvl,
                text: trimmed.to_string(),
                block_index: idx,
                cp_start: p.cp_start,
            });
        }
    }
    outline
}

fn infer_para_heading_level(p: &DocParagraph) -> Option<u8> {
    if let Some(ol) = p.pap.outline_level {
        if ol < 9 {
            return Some(ol + 1);
        }
    }
    if let Some(st) = &p.style_id {
        let lower = st.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("heading") {
            if let Ok(n) = rest.trim().parse::<u8>() {
                if (1..=9).contains(&n) {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn collect_paragraph_plain_text(p: &DocParagraph) -> String {
    let mut out = String::new();
    for inl in &p.inlines {
        match inl {
            DocInline::Text { text, .. } => out.push_str(text),
            DocInline::Tab(_) => out.push('\t'),
            DocInline::LineBreak(_) => out.push('\n'),
            DocInline::Field { cached_result, .. } => out.push_str(cached_result),
            _ => {}
        }
    }
    out
}

/// Extracts all top-level and nested tables in the main story as 2D plain-text string grids.
pub fn extract_tables_as_grids(doc: &DocBinDocument) -> Vec<Vec<Vec<String>>> {
    let mut grids = Vec::new();
    collect_tables_recursive(&doc.stories.main_blocks, &mut grids);
    grids
}

fn collect_tables_recursive(blocks: &[DocBlock], grids: &mut Vec<Vec<Vec<String>>>) {
    for blk in blocks {
        if let DocBlock::Table(t) = blk {
            let mut matrix = Vec::with_capacity(t.rows.len());
            for row in &t.rows {
                let mut r_vec = Vec::with_capacity(row.cells.len());
                for cell in &row.cells {
                    let mut c_text = String::new();
                    for cb in &cell.blocks {
                        if let DocBlock::Paragraph(p) = cb {
                            if !c_text.is_empty() {
                                c_text.push('\n');
                            }
                            c_text.push_str(collect_paragraph_plain_text(p).trim());
                        }
                    }
                    r_vec.push(c_text);
                    collect_tables_recursive(&cell.blocks, grids);
                }
                matrix.push(r_vec);
            }
            grids.push(matrix);
        }
    }
}

/// Extracts all hyperlinks and cross-references (`HYPERLINK`, `REF`, `PAGEREF`) across the main story.
pub fn extract_hyperlinks_and_refs(doc: &DocBinDocument) -> Vec<DocLinkEntry> {
    let mut links = Vec::new();
    collect_links_in_blocks(&doc.stories.main_blocks, &mut links);
    links
}

fn collect_links_in_blocks(blocks: &[DocBlock], out: &mut Vec<DocLinkEntry>) {
    for blk in blocks {
        match blk {
            DocBlock::Paragraph(p) => {
                for inl in &p.inlines {
                    if let DocInline::Field {
                        instruction,
                        cached_result,
                        ..
                    } = inl
                    {
                        let parsed = parse_word_field_instruction(instruction);
                        match parsed.kind {
                            DocFieldKind::Hyperlink => {
                                if let Some(url) = parsed.external_url {
                                    out.push(DocLinkEntry {
                                        kind: DocFieldKind::Hyperlink,
                                        target: url,
                                        display_text: cached_result.clone(),
                                        is_external: true,
                                    });
                                } else if let Some(bm) = parsed.anchor_bookmark {
                                    out.push(DocLinkEntry {
                                        kind: DocFieldKind::Hyperlink,
                                        target: bm,
                                        display_text: cached_result.clone(),
                                        is_external: false,
                                    });
                                }
                            }
                            DocFieldKind::Ref | DocFieldKind::PageRef => {
                                if let Some(arg) = parsed.primary_arg {
                                    out.push(DocLinkEntry {
                                        kind: parsed.kind,
                                        target: arg,
                                        display_text: cached_result.clone(),
                                        is_external: false,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            DocBlock::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_links_in_blocks(&cell.blocks, out);
                    }
                }
            }
        }
    }
}
