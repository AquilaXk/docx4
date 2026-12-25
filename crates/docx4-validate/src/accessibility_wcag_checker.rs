use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WcagAccessibilityAudit {
    pub has_document_title: bool,
    pub has_primary_language: bool,
    pub headings_counted: usize,
    pub skipped_heading_transitions: usize,
    pub figures_with_alt_text: usize,
    pub figures_decorative: usize,
    pub figures_missing_alt_text: usize,
    pub data_tables_with_header_row: usize,
    pub data_tables_missing_header_row: usize,
    pub low_contrast_runs_detected: usize,
}

pub fn validate_wcag_and_pdfua_accessibility(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    emit_findings: bool,
    rep: &mut ValidationReport,
) -> WcagAccessibilityAudit {
    let mut audit = WcagAccessibilityAudit::default();

    if let Some(core_bytes) = pkg.part_bytes("docProps/core.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(core_bytes, xml_limits) {
            audit.has_document_title = doc
                .root
                .child_elements()
                .any(|c| c.local_name() == "title" && !c.text_concat().trim().is_empty());
        }
    }

    if let Some(styles_bytes) = pkg.part_bytes("word/styles.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(styles_bytes, xml_limits) {
            audit.has_primary_language = contains_non_empty_w_lang(&doc.root);
        }
    }

    if let Some(doc_bytes) = pkg.part_bytes("word/document.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(doc_bytes, xml_limits) {
            if !audit.has_primary_language {
                audit.has_primary_language = contains_non_empty_w_lang(&doc.root);
            }
            audit_document_accessibility_tree(&doc.root, emit_findings, &mut audit, rep);
        }
    }

    if emit_findings && !audit.has_document_title {
        rep.push(
            "WCAG_MISSING_DOCUMENT_TITLE",
            WordConformanceTier::Warning,
            Some("docProps/core.xml".to_string()),
            "PDF/UA-1 §7.1 requires non-empty dc:title in docProps/core.xml",
        );
    }

    audit
}

fn contains_non_empty_w_lang(root: &XmlElement) -> bool {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "lang"
            && el
                .attr("w:val")
                .or_else(|| el.attr_by_local("val"))
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        {
            return true;
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
    false
}

fn audit_document_accessibility_tree(
    root: &XmlElement,
    emit_findings: bool,
    audit: &mut WcagAccessibilityAudit,
    rep: &mut ValidationReport,
) {
    let mut prev_heading_level: Option<u8> = None;
    let mut stack = vec![root];

    while let Some(el) = stack.pop() {
        match el.local_name() {
            "p" if (if el.prefix().is_empty() {
                "w"
            } else {
                el.prefix()
            }) == "w" =>
            {
                if let Some(lvl) = extract_paragraph_heading_level(el) {
                    audit.headings_counted += 1;
                    if let Some(prev) = prev_heading_level {
                        if lvl > prev + 1 {
                            audit.skipped_heading_transitions += 1;
                            if emit_findings {
                                rep.push(
                                    "WCAG_SKIPPED_HEADING_LEVEL",
                                    WordConformanceTier::Warning,
                                    Some("word/document.xml".to_string()),
                                    format!("heading outline jumped from H{} to H{}", prev, lvl),
                                );
                            }
                        }
                    }
                    prev_heading_level = Some(lvl);
                }
                check_paragraph_run_contrast(el, emit_findings, audit, rep);
            }
            "inline" | "anchor" if el.prefix() == "wp" => {
                check_drawing_alt_text(el, emit_findings, audit, rep);
            }
            "tbl"
                if (if el.prefix().is_empty() {
                    "w"
                } else {
                    el.prefix()
                }) == "w" =>
            {
                check_table_header_accessibility(el, emit_findings, audit, rep);
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push(c);
        }
    }
}

fn extract_paragraph_heading_level(p_el: &XmlElement) -> Option<u8> {
    let ppr = p_el.child_elements().find(|c| c.local_name() == "pPr")?;
    for c in ppr.child_elements() {
        if c.local_name() == "outlineLvl" {
            if let Some(v) = c
                .attr("w:val")
                .or_else(|| c.attr_by_local("val"))
                .and_then(|s| s.parse::<u8>().ok())
            {
                if v < 9 {
                    return Some(v + 1);
                }
            }
        } else if c.local_name() == "pStyle" {
            if let Some(sid) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                let low = sid.to_ascii_lowercase();
                if let Some(rest) = low.strip_prefix("heading") {
                    if let Ok(n) = rest.trim().parse::<u8>() {
                        if (1..=9).contains(&n) {
                            return Some(n);
                        }
                    }
                }
            }
        }
    }
    None
}

fn check_drawing_alt_text(
    wp_el: &XmlElement,
    emit_findings: bool,
    audit: &mut WcagAccessibilityAudit,
    rep: &mut ValidationReport,
) {
    let doc_pr = match wp_el.child_elements().find(|c| c.local_name() == "docPr") {
        Some(d) => d,
        None => return,
    };

    if is_marked_decorative(doc_pr) {
        audit.figures_decorative += 1;
        return;
    }

    let has_alt = doc_pr
        .attr("descr")
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
        || doc_pr
            .attr("title")
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

    if has_alt {
        audit.figures_with_alt_text += 1;
    } else {
        audit.figures_missing_alt_text += 1;
        if emit_findings {
            rep.push(
                "WCAG_FIGURE_MISSING_ALT_TEXT",
                WordConformanceTier::Warning,
                Some("word/document.xml".to_string()),
                "non-decorative wp:docPr missing descriptive 'descr' or 'title' alt text",
            );
        }
    }
}

fn is_marked_decorative(doc_pr: &XmlElement) -> bool {
    let mut stack = vec![doc_pr];
    while let Some(el) = stack.pop() {
        if el.local_name() == "decorative" {
            let v = el.attr("val").unwrap_or("1");
            if matches!(v, "1" | "true") {
                return true;
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
    false
}

fn check_table_header_accessibility(
    tbl: &XmlElement,
    emit_findings: bool,
    audit: &mut WcagAccessibilityAudit,
    rep: &mut ValidationReport,
) {
    let rows: Vec<&XmlElement> = tbl
        .child_elements()
        .filter(|c| c.local_name() == "tr")
        .collect();
    if rows.len() < 2 {
        return;
    }
    let first_has_header = rows[0]
        .child_elements()
        .find(|c| c.local_name() == "trPr")
        .map(|tr_pr| {
            tr_pr.child_elements().any(|p| {
                p.local_name() == "tblHeader"
                    && !matches!(
                        p.attr("w:val").or_else(|| p.attr_by_local("val")),
                        Some("0") | Some("false")
                    )
            })
        })
        .unwrap_or(false);

    if first_has_header {
        audit.data_tables_with_header_row += 1;
    } else {
        audit.data_tables_missing_header_row += 1;
        if emit_findings {
            rep.push(
                "WCAG_TABLE_MISSING_HEADER_ROW",
                WordConformanceTier::Warning,
                Some("word/document.xml".to_string()),
                "multi-row table lacks <w:tblHeader/> on its header row for screen readers",
            );
        }
    }
}

fn check_paragraph_run_contrast(
    p_el: &XmlElement,
    emit_findings: bool,
    audit: &mut WcagAccessibilityAudit,
    rep: &mut ValidationReport,
) {
    let para_bg = p_el
        .child_elements()
        .find(|c| c.local_name() == "pPr")
        .and_then(|ppr| ppr.child_elements().find(|c| c.local_name() == "shd"))
        .and_then(|shd| shd.attr("w:fill").or_else(|| shd.attr_by_local("fill")))
        .and_then(parse_rgb_hex6);

    for r in p_el.child_elements().filter(|c| c.local_name() == "r") {
        let has_text = r
            .child_elements()
            .any(|c| c.local_name() == "t" && !c.text_concat().trim().is_empty());
        if !has_text {
            continue;
        }
        let rpr = match r.child_elements().find(|c| c.local_name() == "rPr") {
            Some(x) => x,
            None => continue,
        };
        let fg = rpr
            .child_elements()
            .find(|c| c.local_name() == "color")
            .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
            .and_then(parse_rgb_hex6);
        let run_bg = rpr
            .child_elements()
            .find(|c| c.local_name() == "shd")
            .and_then(|s| s.attr("w:fill").or_else(|| s.attr_by_local("fill")))
            .and_then(parse_rgb_hex6)
            .or(para_bg)
            .unwrap_or((255, 255, 255));

        if let Some(fg_rgb) = fg {
            let ratio = wcag21_contrast_ratio(fg_rgb, run_bg);
            let large_text = rpr
                .child_elements()
                .find(|c| c.local_name() == "sz")
                .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
                .and_then(|s| s.parse::<u32>().ok())
                .map(|hp| hp >= 36)
                .unwrap_or(false);
            let min_ratio = if large_text { 3.0 } else { 4.5 };
            if ratio < min_ratio {
                audit.low_contrast_runs_detected += 1;
                if emit_findings {
                    rep.push(
                        "WCAG_LOW_COLOR_CONTRAST",
                        WordConformanceTier::Warning,
                        Some("word/document.xml".to_string()),
                        format!(
                            "WCAG 2.1 contrast ratio {:.2}:1 below {:.1}:1 threshold",
                            ratio, min_ratio
                        ),
                    );
                }
            }
        }
    }
}

pub fn parse_rgb_hex6(hex: &str) -> Option<(u8, u8, u8)> {
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn wcag21_relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    let lin = |chan: u8| -> f64 {
        let s = (chan as f64) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb.0) + 0.7152 * lin(rgb.1) + 0.0722 * lin(rgb.2)
}

pub fn wcag21_contrast_ratio(fg: (u8, u8, u8), bg: (u8, u8, u8)) -> f64 {
    let l1 = wcag21_relative_luminance(fg);
    let l2 = wcag21_relative_luminance(bg);
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}
