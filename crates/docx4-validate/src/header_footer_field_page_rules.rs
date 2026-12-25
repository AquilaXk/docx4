use crate::field_rules::{parse_field_instruction, tokenize_field_tokens};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeaderFooterPaginationFieldAudit {
    pub header_stories_inspected: usize,
    pub footer_stories_inspected: usize,
    pub page_number_fields: usize,
    pub numpages_fields: usize,
    pub sectionpages_fields: usize,
    pub styleref_fields: usize,
    pub watermark_shapes_detected: usize,
}

pub fn validate_header_footer_pagination_fields(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> HeaderFooterPaginationFieldAudit {
    let mut audit = HeaderFooterPaginationFieldAudit::default();

    for (part_name, payload) in &pkg.entries {
        let lower = part_name.to_ascii_lowercase();
        if !lower.ends_with(".xml") || (!lower.contains("header") && !lower.contains("footer")) {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        if doc.root.local_name() == "hdr" {
            audit.header_stories_inspected += 1;
        } else if doc.root.local_name() == "ftr" {
            audit.footer_stories_inspected += 1;
        } else {
            continue;
        }

        inspect_hdr_ftr_tree(&doc.root, part_name, &mut audit, rep);
    }

    audit
}

fn inspect_hdr_ftr_tree(
    root: &XmlElement,
    part_name: &str,
    audit: &mut HeaderFooterPaginationFieldAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    let mut in_instr = false;
    let mut buf = String::new();

    while let Some(el) = stack.pop() {
        match el.local_name() {
            "shape" => {
                if let Some(id) = el.attr("id") {
                    if id.contains("PowerPlusWaterMarkObject")
                        || id.contains("WordPictureWatermark")
                    {
                        audit.watermark_shapes_detected += 1;
                    }
                }
            }
            "fldSimple" => {
                if let Some(instr) = el.attr("w:instr").or_else(|| el.attr_by_local("instr")) {
                    classify_hdr_ftr_field(instr, part_name, audit, rep);
                }
            }
            "fldChar" => match el
                .attr("w:fldCharType")
                .or_else(|| el.attr_by_local("fldCharType"))
            {
                Some("begin") => {
                    buf.clear();
                    in_instr = true;
                }
                Some("separate") | Some("end") => {
                    if in_instr && !buf.trim().is_empty() {
                        classify_hdr_ftr_field(&buf, part_name, audit, rep);
                    }
                    in_instr = false;
                    buf.clear();
                }
                _ => {}
            },
            "instrText" if in_instr => {
                buf.push_str(&el.text_concat());
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push(c);
        }
    }
}

fn classify_hdr_ftr_field(
    raw: &str,
    part_name: &str,
    audit: &mut HeaderFooterPaginationFieldAudit,
    rep: &mut ValidationReport,
) {
    let toks = tokenize_field_tokens(raw);
    let parsed = match parse_field_instruction(&toks.join(" ")) {
        Some(p) => p,
        None => return,
    };
    match parsed.keyword.as_str() {
        "PAGE" => audit.page_number_fields += 1,
        "NUMPAGES" => audit.numpages_fields += 1,
        "SECTIONPAGES" => audit.sectionpages_fields += 1,
        "STYLEREF" => {
            audit.styleref_fields += 1;
            if parsed.positional_args.is_empty() {
                rep.push(
                    "HDRFTR_STYLEREF_MISSING_STYLE_ARG",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "STYLEREF field in header/footer specifies no target style name",
                );
            }
        }
        "TOC" | "INDEX" | "BIBLIOGRAPHY" => {
            rep.push(
                "HDRFTR_DOCUMENT_INDEX_FIELD_IN_HEADER",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "document-level {} field placed inside header/footer story",
                    parsed.keyword
                ),
            );
        }
        _ => {}
    }
}
