// SPDX-License-Identifier: MIT OR Apache-2.0
//! WCAG 2.1 and PDF/UA-1 document accessibility auditor with relative luminance contrast checks,
//! heading-hierarchy validation, table-regularity checks, alt-text verification, and remediation hints.

use crate::analytics::detect_heading_level;
use crate::compare_combine::paragraph_plain_text;
use crate::normal_session::ManagedDocumentTab;
use docx4_model::{Block, InlineNode, Paragraph, Table, WordDocument};

/// Severity level for an accessibility finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccessibilitySeverity {
    Error,
    Warning,
    Info,
}

/// Rule category aligned with WCAG 2.1 and ISO 14289-1 (PDF/UA).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessibilityRule {
    MissingDocumentTitle,
    MissingDocumentLanguage,
    MissingAltText,
    HeadingHierarchySkip,
    MissingTableHeaderRow,
    IrregularTableGrid,
    LowColorContrast,
    EmptySpacingParagraphs,
    NonDescriptiveHyperlink,
}

/// A single actionable accessibility finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibilityIssue {
    pub rule: AccessibilityRule,
    pub severity: AccessibilitySeverity,
    pub block_index: Option<usize>,
    pub message: String,
    pub remediation: String,
}

/// Aggregated accessibility audit summary for a document tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibilityReport {
    pub issues: Vec<AccessibilityIssue>,
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
    pub pdf_ua_compliant: bool,
}

/// Performs a full WCAG 2.1 / PDF/UA accessibility audit on a `ManagedDocumentTab`.
pub fn run_accessibility_audit(tab: &ManagedDocumentTab) -> AccessibilityReport {
    let mut issues = Vec::new();
    check_document_metadata(tab, &mut issues);
    check_objects_alt_text(tab, &mut issues);
    check_document_body(&tab.session.doc, &mut issues);

    let errors = issues
        .iter()
        .filter(|i| i.severity == AccessibilitySeverity::Error)
        .count();
    let warnings = issues
        .iter()
        .filter(|i| i.severity == AccessibilitySeverity::Warning)
        .count();
    let infos = issues
        .iter()
        .filter(|i| i.severity == AccessibilitySeverity::Info)
        .count();
    AccessibilityReport {
        issues,
        errors,
        warnings,
        infos,
        pdf_ua_compliant: errors == 0,
    }
}

fn check_document_metadata(tab: &ManagedDocumentTab, out: &mut Vec<AccessibilityIssue>) {
    if tab.title.trim().is_empty() || tab.title == "Untitled" {
        out.push(AccessibilityIssue {
            rule: AccessibilityRule::MissingDocumentTitle,
            severity: AccessibilitySeverity::Error,
            block_index: None,
            message: "Document title metadata is missing or default".to_string(),
            remediation: "Set a descriptive title via document.setTitle".to_string(),
        });
    }
    if tab.state.proofing_language.trim().is_empty() {
        out.push(AccessibilityIssue {
            rule: AccessibilityRule::MissingDocumentLanguage,
            severity: AccessibilitySeverity::Error,
            block_index: None,
            message: "Primary document language tag is empty".to_string(),
            remediation: "Assign a BCP-47 language tag via review.setProofingLanguage".to_string(),
        });
    }
}

fn check_objects_alt_text(tab: &ManagedDocumentTab, out: &mut Vec<AccessibilityIssue>) {
    for obj in &tab.state.objects {
        if obj.alt_text.trim().is_empty() {
            out.push(AccessibilityIssue {
                rule: AccessibilityRule::MissingAltText,
                severity: AccessibilitySeverity::Error,
                block_index: Some(obj.block_index),
                message: format!("Object #{} ({}) lacks alternative text", obj.id, obj.preset),
                remediation: "Add descriptive alternative text via picture.altTextSet".to_string(),
            });
        }
    }
}

fn check_document_body(doc: &WordDocument, out: &mut Vec<AccessibilityIssue>) {
    let mut prev_heading_lvl: Option<u8> = None;
    let mut consecutive_empty = 0usize;

    for (idx, blk) in doc.body.blocks.iter().enumerate() {
        match blk {
            Block::Paragraph(p) => {
                check_heading_sequence(idx, p, &mut prev_heading_lvl, out);
                check_paragraph_contrast(idx, p, out);
                check_paragraph_links(idx, p, out);
                if paragraph_plain_text(p).trim().is_empty() && p.inlines.len() <= 1 {
                    consecutive_empty += 1;
                    if consecutive_empty == 3 {
                        out.push(AccessibilityIssue {
                            rule: AccessibilityRule::EmptySpacingParagraphs,
                            severity: AccessibilitySeverity::Warning,
                            block_index: Some(idx),
                            message:
                                "Multiple consecutive empty paragraphs used for vertical spacing"
                                    .to_string(),
                            remediation:
                                "Use paragraph spaceBefore/spaceAfter instead of blank lines"
                                    .to_string(),
                        });
                    }
                } else {
                    consecutive_empty = 0;
                }
            }
            Block::Table(t) => {
                consecutive_empty = 0;
                check_table_accessibility(idx, t, out);
            }
            Block::Sdt(_) => consecutive_empty = 0,
            Block::Opaque(_) => consecutive_empty = 0,
        }
    }
}

fn check_heading_sequence(
    idx: usize,
    p: &Paragraph,
    prev_lvl: &mut Option<u8>,
    out: &mut Vec<AccessibilityIssue>,
) {
    if let Some(cur) = detect_heading_level(p) {
        if let Some(prev) = *prev_lvl {
            if cur > prev + 1 {
                out.push(AccessibilityIssue {
                    rule: AccessibilityRule::HeadingHierarchySkip,
                    severity: AccessibilitySeverity::Warning,
                    block_index: Some(idx),
                    message: format!("Heading level skipped from H{} to H{}", prev, cur),
                    remediation: format!("Use H{} before introducing H{}", prev + 1, cur),
                });
            }
        }
        *prev_lvl = Some(cur);
    }
}

fn check_paragraph_contrast(idx: usize, p: &Paragraph, out: &mut Vec<AccessibilityIssue>) {
    let bg_hex = p.props.shading_fill_hex.as_deref().unwrap_or("FFFFFF");
    let Some(bg_rgb) = parse_hex_rgb(bg_hex) else {
        return;
    };
    for node in &p.inlines {
        if let InlineNode::Run(r) = node {
            let fg_hex = r.props.color_hex.as_deref().unwrap_or("000000");
            let Some(fg_rgb) = parse_hex_rgb(fg_hex) else {
                continue;
            };
            let ratio = wcag_contrast_ratio(fg_rgb, bg_rgb);
            let is_large = r.props.size_hps.map(|h| h.0 >= 36).unwrap_or(false);
            let min_ratio = if is_large { 3.0 } else { 4.5 };
            if ratio < min_ratio {
                out.push(AccessibilityIssue {
                    rule: AccessibilityRule::LowColorContrast,
                    severity: AccessibilitySeverity::Warning,
                    block_index: Some(idx),
                    message: format!(
                        "Contrast ratio {:.2}:1 between #{} and #{} is below WCAG AA {:.1}:1",
                        ratio, fg_hex, bg_hex, min_ratio
                    ),
                    remediation: "Increase foreground/background luminance separation".to_string(),
                });
                break;
            }
        }
    }
}

fn check_paragraph_links(idx: usize, p: &Paragraph, out: &mut Vec<AccessibilityIssue>) {
    for node in &p.inlines {
        if let InlineNode::Opaque(el) = node {
            if el.qname == "w:hyperlink" {
                let txt = el.text_concat().trim().to_ascii_lowercase();
                if matches!(txt.as_str(), "" | "click here" | "here" | "link" | "more") {
                    out.push(AccessibilityIssue {
                        rule: AccessibilityRule::NonDescriptiveHyperlink,
                        severity: AccessibilitySeverity::Info,
                        block_index: Some(idx),
                        message: format!(
                            "Hyperlink text '{}' is non-descriptive for screen readers",
                            txt
                        ),
                        remediation: "Replace link label with meaningful destination text"
                            .to_string(),
                    });
                }
            }
        }
    }
}

fn check_table_accessibility(idx: usize, t: &Table, out: &mut Vec<AccessibilityIssue>) {
    if !t.rows.first().map(|r| r.is_header).unwrap_or(false) {
        out.push(AccessibilityIssue {
            rule: AccessibilityRule::MissingTableHeaderRow,
            severity: AccessibilitySeverity::Error,
            block_index: Some(idx),
            message: format!(
                "Table at block {} does not mark a repeating header row",
                idx
            ),
            remediation: "Enable table.headerRowRepeat on the first row".to_string(),
        });
    }
    let expected_cols: Option<u32> = t
        .rows
        .first()
        .map(|r| r.cells.iter().map(|c| c.grid_span.max(1)).sum());
    if let Some(exp) = expected_cols {
        for (ri, r) in t.rows.iter().enumerate() {
            let span_sum: u32 = r.cells.iter().map(|c| c.grid_span.max(1)).sum();
            if span_sum != exp {
                out.push(AccessibilityIssue {
                    rule: AccessibilityRule::IrregularTableGrid,
                    severity: AccessibilitySeverity::Warning,
                    block_index: Some(idx),
                    message: format!(
                        "Row {} has {} grid columns instead of {}",
                        ri, span_sum, exp
                    ),
                    remediation:
                        "Normalize merged cell spans so every row aligns to the table grid"
                            .to_string(),
                });
                break;
            }
        }
    }
}

/// Parses a 6-digit hex color string (with optional leading `#`) into RGB bytes.
pub fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Computes WCAG 2.1 relative luminance (`0.0..=1.0`) for an sRGB color.
pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    let lin = |c: u8| -> f64 {
        let s = (c as f64) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

/// Computes the WCAG 2.1 contrast ratio (`1.0..=21.0`) between two sRGB colors.
pub fn wcag_contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}
