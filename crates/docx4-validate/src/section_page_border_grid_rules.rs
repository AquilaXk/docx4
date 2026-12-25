use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectionPageBorderGridAudit {
    pub page_border_blocks_checked: usize,
    pub doc_grids_checked: usize,
    pub v_alignments_checked: usize,
    pub footnote_pr_blocks_checked: usize,
    pub endnote_pr_blocks_checked: usize,
}

pub fn validate_section_page_borders_and_grids(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> SectionPageBorderGridAudit {
    let mut audit = SectionPageBorderGridAudit::default();
    let doc_bytes = match pkg.part_bytes("word/document.xml") {
        Some(b) => b,
        None => return audit,
    };
    let doc = match docx4_xml::parse_xml_bytes(doc_bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return audit,
    };

    let mut stack = vec![&doc.root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "sectPr"
            && (if el.prefix().is_empty() {
                "w"
            } else {
                el.prefix()
            }) == "w"
        {
            inspect_sect_pr_borders_and_grid(el, "word/document.xml", &mut audit, rep);
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }

    audit
}

fn inspect_sect_pr_borders_and_grid(
    sect_pr: &XmlElement,
    part_name: &str,
    audit: &mut SectionPageBorderGridAudit,
    rep: &mut ValidationReport,
) {
    for c in sect_pr.child_elements() {
        match c.local_name() {
            "pgBorders" => {
                audit.page_border_blocks_checked += 1;
                inspect_pg_borders(c, part_name, rep);
            }
            "docGrid" => {
                audit.doc_grids_checked += 1;
                inspect_doc_grid(c, part_name, rep);
            }
            "vAlign" => {
                audit.v_alignments_checked += 1;
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(v, "top" | "center" | "both" | "bottom") {
                        rep.push(
                            "SECT_INVALID_VALIGN",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:vAlign val='{}'", v),
                        );
                    }
                }
            }
            "footnotePr" => {
                audit.footnote_pr_blocks_checked += 1;
                inspect_sect_note_pr(c, true, part_name, rep);
            }
            "endnotePr" => {
                audit.endnote_pr_blocks_checked += 1;
                inspect_sect_note_pr(c, false, part_name, rep);
            }
            _ => {}
        }
    }
}

fn inspect_pg_borders(pgb: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(off) = pgb
        .attr("w:offsetFrom")
        .or_else(|| pgb.attr_by_local("offsetFrom"))
    {
        if !matches!(off, "page" | "text") {
            rep.push(
                "SECT_PGBORDERS_INVALID_OFFSETFROM",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:pgBorders w:offsetFrom='{}'", off),
            );
        }
    }
    if let Some(zo) = pgb.attr("w:zOrder").or_else(|| pgb.attr_by_local("zOrder")) {
        if !matches!(zo, "front" | "back") {
            rep.push(
                "SECT_PGBORDERS_INVALID_ZORDER",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:pgBorders w:zOrder='{}'", zo),
            );
        }
    }
    if let Some(disp) = pgb
        .attr("w:display")
        .or_else(|| pgb.attr_by_local("display"))
    {
        if !matches!(disp, "allPages" | "firstPage" | "notFirstPage") {
            rep.push(
                "SECT_PGBORDERS_INVALID_DISPLAY",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:pgBorders w:display='{}'", disp),
            );
        }
    }

    for side in pgb.child_elements() {
        if !matches!(
            side.local_name(),
            "top" | "left" | "start" | "bottom" | "right" | "end"
        ) {
            rep.push(
                "SECT_PGBORDERS_INVALID_SIDE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("unexpected child <{}> inside <w:pgBorders>", side.qname),
            );
        }
        if let Some(sp_raw) = side.attr("w:space").or_else(|| side.attr_by_local("space")) {
            if let Ok(sp) = sp_raw.parse::<i64>() {
                if !(0..=31).contains(&sp) {
                    rep.push(
                        "SECT_PGBORDER_SPACE_OUT_OF_RANGE",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "page border w:space={} outside ECMA-376 [0..31] pt range",
                            sp
                        ),
                    );
                }
            }
        }
    }
}

fn inspect_doc_grid(grid: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(tp) = grid.attr("w:type").or_else(|| grid.attr_by_local("type")) {
        if !matches!(tp, "default" | "lines" | "linesAndChars" | "snapToChars") {
            rep.push(
                "SECT_DOCGRID_INVALID_TYPE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:docGrid w:type='{}'", tp),
            );
        }
    }
    if let Some(lp_raw) = grid
        .attr("w:linePitch")
        .or_else(|| grid.attr_by_local("linePitch"))
    {
        match lp_raw.parse::<i64>() {
            Ok(lp) if (1..=31_680).contains(&lp) => {}
            _ => {
                rep.push(
                    "SECT_DOCGRID_LINEPITCH_RANGE",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "w:docGrid w:linePitch='{}' outside [1..31680] twips",
                        lp_raw
                    ),
                );
            }
        }
    }
}

fn inspect_sect_note_pr(
    npr: &XmlElement,
    is_footnote: bool,
    part_name: &str,
    rep: &mut ValidationReport,
) {
    for c in npr.child_elements() {
        match c.local_name() {
            "pos" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    let ok = if is_footnote {
                        matches!(v, "pageBottom" | "beneathText" | "sectEnd" | "docEnd")
                    } else {
                        matches!(v, "sectEnd" | "docEnd")
                    };
                    if !ok {
                        rep.push(
                            "SECT_NOTEPR_INVALID_POS",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid {} w:pos val='{}'", npr.local_name(), v),
                        );
                    }
                }
            }
            "numRestart" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(v, "continuous" | "eachSect" | "eachPage") {
                        rep.push(
                            "SECT_NOTEPR_INVALID_RESTART",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid {} w:numRestart val='{}'", npr.local_name(), v),
                        );
                    }
                }
            }
            _ => {}
        }
    }
}
