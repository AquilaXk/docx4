// SPDX-License-Identifier: MIT OR Apache-2.0
//! WCAG 2.1 AA and PDF/UA-1 document accessibility analyzer and structure-tree auditor.

use docx4_model::{Block, InlineNode, Paragraph, Run, Table, WordDocument};

/// Severity of an accessibility diagnostic under WCAG 2.1 / PDF/UA-1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum A11ySeverity {
    Error,
    Warning,
    Notice,
}

/// Single accessibility finding tied to a specific block index and WCAG criterion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A11yIssue {
    pub code: &'static str,
    pub wcag_criterion: &'static str,
    pub severity: A11ySeverity,
    pub block_index: usize,
    pub message: String,
    pub remediation: &'static str,
}

/// Node in a PDF/UA-1 logical reading-order structure tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureTreeNode {
    pub role: &'static str,
    pub block_index: usize,
    pub text_preview: String,
    pub alt_text: Option<String>,
}

/// Complete WCAG 2.1 AA & PDF/UA-1 audit result.
#[derive(Debug, Clone)]
pub struct AccessibilityReport {
    pub issues: Vec<A11yIssue>,
    pub structure_tree: Vec<StructureTreeNode>,
    pub headings_count: usize,
    pub tables_count: usize,
    pub images_count: usize,
    pub score_percent: u8,
}

impl AccessibilityReport {
    pub fn is_wcag_aa_compliant(&self) -> bool {
        !self
            .issues
            .iter()
            .any(|i| i.severity == A11ySeverity::Error)
    }
}

fn srgb_channel_linear(c: u8) -> f64 {
    let v = (c as f64) / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Compute WCAG 2.1 relative luminance for an sRGB triplet.
pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    0.2126 * srgb_channel_linear(rgb[0])
        + 0.7152 * srgb_channel_linear(rgb[1])
        + 0.0722 * srgb_channel_linear(rgb[2])
}

/// Compute WCAG 2.1 contrast ratio in `[1.0, 21.0]`.
pub fn wcag_contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([r, g, b])
}

fn detect_heading_level(p: &Paragraph) -> Option<u8> {
    if let Some(lvl) = p.props.outline_lvl {
        return Some((lvl + 1).min(6));
    }
    let st = p.props.style_id.as_deref()?;
    let lower = st.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("heading") {
        let digits = rest.trim();
        if let Ok(n) = digits.parse::<u8>() {
            if (1..=6).contains(&n) {
                return Some(n);
            }
        }
    }
    None
}

fn heading_role(level: u8) -> &'static str {
    match level {
        1 => "H1",
        2 => "H2",
        3 => "H3",
        4 => "H4",
        5 => "H5",
        _ => "H6",
    }
}

fn inspect_run_contrast(r: &Run, bg_rgb: [u8; 3], block_index: usize, issues: &mut Vec<A11yIssue>) {
    let fg_hex = match &r.props.color_hex {
        Some(h) if !h.eq_ignore_ascii_case("auto") => h.as_str(),
        _ => return,
    };
    let fg_rgb = match parse_hex_rgb(fg_hex) {
        Some(rgb) => rgb,
        None => return,
    };
    let ratio = wcag_contrast_ratio(fg_rgb, bg_rgb);
    let size_pt = r.props.size_hps.map(|h| (h.0 as f64) / 2.0).unwrap_or(11.0);
    let is_bold = r.props.bold.unwrap_or(false);
    let is_large = size_pt >= 18.0 || (is_bold && size_pt >= 14.0);
    let min_ratio = if is_large { 3.0 } else { 4.5 };
    if ratio < min_ratio {
        issues.push(A11yIssue {
            code: "WCAG_1_4_3_LOW_CONTRAST",
            wcag_criterion: "1.4.3 Contrast (Minimum)",
            severity: A11ySeverity::Error,
            block_index,
            message: format!(
                "text color #{} has contrast ratio {:.2}:1 (minimum {:.1}:1)",
                fg_hex, ratio, min_ratio
            ),
            remediation: "Darken foreground text or lighten background shading to meet WCAG AA.",
        });
    }
}

fn inspect_table_a11y(tbl: &Table, block_index: usize, issues: &mut Vec<A11yIssue>) {
    if tbl.rows.is_empty() {
        issues.push(A11yIssue {
            code: "PDFUA_EMPTY_TABLE",
            wcag_criterion: "1.3.1 Info and Relationships",
            severity: A11ySeverity::Error,
            block_index,
            message: "table contains zero rows".to_string(),
            remediation: "Remove empty layout tables or populate structured rows.",
        });
        return;
    }
    let has_header = tbl.rows.iter().any(|r| r.is_header);
    if !has_header && tbl.rows.len() >= 2 {
        issues.push(A11yIssue {
            code: "WCAG_1_3_1_MISSING_TBL_HEADER",
            wcag_criterion: "1.3.1 Info and Relationships",
            severity: A11ySeverity::Warning,
            block_index,
            message: "multi-row data table lacks a marked w:tblHeader row".to_string(),
            remediation:
                "Mark the first row with w:tblHeader so screen readers announce column headers.",
        });
    }
}

fn find_descendant_by_local<'a>(
    el: &'a docx4_xml::XmlElement,
    local: &str,
) -> Option<&'a docx4_xml::XmlElement> {
    if el.local_name() == local {
        return Some(el);
    }
    for c in el.child_elements() {
        if let Some(hit) = find_descendant_by_local(c, local) {
            return Some(hit);
        }
    }
    None
}

/// Audit a `WordDocument` for WCAG 2.1 AA and PDF/UA-1 compliance, returning issues and structure tree.
pub fn audit_document_accessibility(doc: &WordDocument) -> AccessibilityReport {
    let mut issues = Vec::new();
    let mut structure_tree = Vec::new();
    let mut headings_count = 0usize;
    let mut tables_count = 0usize;
    let mut images_count = 0usize;
    let mut last_heading_level: Option<u8> = None;

    for (idx, block) in doc.body.blocks.iter().enumerate() {
        match block {
            Block::Paragraph(p) => {
                let text = crate::diff_merge::paragraph_plain_text(p);
                let preview: String = text.chars().take(64).collect();
                let bg_rgb = p
                    .props
                    .shading_fill_hex
                    .as_deref()
                    .and_then(parse_hex_rgb)
                    .unwrap_or([255, 255, 255]);

                if let Some(lvl) = detect_heading_level(p) {
                    headings_count += 1;
                    if let Some(prev) = last_heading_level {
                        if lvl > prev + 1 {
                            issues.push(A11yIssue {
                                code: "WCAG_1_3_1_HEADING_SKIP",
                                wcag_criterion: "1.3.1 Info and Relationships",
                                severity: A11ySeverity::Warning,
                                block_index: idx,
                                message: format!("heading level jumped from H{} to H{}", prev, lvl),
                                remediation:
                                    "Use sequential heading levels without skipping levels.",
                            });
                        }
                    }
                    last_heading_level = Some(lvl);
                    structure_tree.push(StructureTreeNode {
                        role: heading_role(lvl),
                        block_index: idx,
                        text_preview: preview,
                        alt_text: None,
                    });
                } else if !text.trim().is_empty() {
                    structure_tree.push(StructureTreeNode {
                        role: "P",
                        block_index: idx,
                        text_preview: preview,
                        alt_text: None,
                    });
                }

                for node in &p.inlines {
                    if let InlineNode::Run(r) = node {
                        inspect_run_contrast(r, bg_rgb, idx, &mut issues);
                        for item in &r.items {
                            if let docx4_model::RunItem::Opaque(el) = item {
                                if el.local_name() == "drawing" {
                                    images_count += 1;
                                    let doc_pr = find_descendant_by_local(el, "docPr");
                                    let alt = doc_pr
                                        .and_then(|dp| dp.attr("descr").or_else(|| dp.attr("name")))
                                        .unwrap_or("")
                                        .trim();
                                    if alt.is_empty() || alt.starts_with("Picture ") {
                                        issues.push(A11yIssue {
                                            code: "WCAG_1_1_1_MISSING_ALT_TEXT",
                                            wcag_criterion: "1.1.1 Non-text Content",
                                            severity: A11ySeverity::Error,
                                            block_index: idx,
                                            message:
                                                "drawing/image lacks descriptive alternative text"
                                                    .to_string(),
                                            remediation:
                                                "Set wp:docPr/@descr with meaningful alt text.",
                                        });
                                    }
                                    structure_tree.push(StructureTreeNode {
                                        role: "Figure",
                                        block_index: idx,
                                        text_preview: String::new(),
                                        alt_text: if alt.is_empty() {
                                            None
                                        } else {
                                            Some(alt.to_string())
                                        },
                                    });
                                }
                            }
                        }
                    }
                }
            }
            Block::Table(t) => {
                tables_count += 1;
                inspect_table_a11y(t, idx, &mut issues);
                structure_tree.push(StructureTreeNode {
                    role: "Table",
                    block_index: idx,
                    text_preview: format!("{}x{} table", t.rows.len(), t.tbl_grid.len()),
                    alt_text: None,
                });
            }
            Block::Opaque(_) => {}
        }
    }

    let err_count = issues
        .iter()
        .filter(|i| i.severity == A11ySeverity::Error)
        .count();
    let warn_count = issues
        .iter()
        .filter(|i| i.severity == A11ySeverity::Warning)
        .count();
    let penalty = (err_count * 15 + warn_count * 5).min(100);
    let score_percent = (100 - penalty) as u8;

    AccessibilityReport {
        issues,
        structure_tree,
        headings_count,
        tables_count,
        images_count,
        score_percent,
    }
}
