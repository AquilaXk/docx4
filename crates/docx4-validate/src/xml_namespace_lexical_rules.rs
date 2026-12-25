use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const CANONICAL_OOXML_NAMESPACES: &[&str] = &[
    "http://purl.oclc.org/ooxml/drawingml/chart",
    "http://purl.oclc.org/ooxml/drawingml/diagram",
    "http://purl.oclc.org/ooxml/drawingml/main",
    "http://purl.oclc.org/ooxml/drawingml/picture",
    "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing",
    "http://purl.oclc.org/ooxml/officeDocument/math",
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
    "http://purl.oclc.org/ooxml/wordprocessingml/main",
    "http://schemas.microsoft.com/office/drawing/2014/chartex",
    "http://schemas.microsoft.com/office/word/2010/wordml",
    "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas",
    "http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing",
    "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup",
    "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
    "http://schemas.microsoft.com/office/word/2012/wordml",
    "http://schemas.microsoft.com/office/word/2015/wordml/symex",
    "http://schemas.openxmlformats.org/drawingml/2006/chart",
    "http://schemas.openxmlformats.org/drawingml/2006/diagram",
    "http://schemas.openxmlformats.org/drawingml/2006/main",
    "http://schemas.openxmlformats.org/drawingml/2006/picture",
    "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
    "http://schemas.openxmlformats.org/markup-compatibility/2006",
    "http://schemas.openxmlformats.org/officeDocument/2006/bibliography",
    "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties",
    "http://schemas.openxmlformats.org/officeDocument/2006/customXml",
    "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes",
    "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties",
    "http://schemas.openxmlformats.org/officeDocument/2006/math",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "http://schemas.openxmlformats.org/package/2006/content-types",
    "http://schemas.openxmlformats.org/package/2006/digital-signature",
    "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
    "http://schemas.openxmlformats.org/package/2006/relationships",
    "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    "urn:schemas-microsoft-com:office:office",
    "urn:schemas-microsoft-com:office:word",
    "urn:schemas-microsoft-com:vml",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XmlLexicalHygieneAudit {
    pub xml_parts_inspected: usize,
    pub text_nodes_with_edge_whitespace: usize,
    pub missing_xml_space_preserve: usize,
    pub suspicious_near_miss_namespaces: Vec<(String, String)>,
    pub invalid_xml_space_values: usize,
}

pub fn validate_xml_lexical_and_namespace_hygiene(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> XmlLexicalHygieneAudit {
    let mut audit = XmlLexicalHygieneAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") && !part_name.ends_with(".rels") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        audit.xml_parts_inspected += 1;
        walk_lexical_hygiene(&doc.root, part_name, strict_mode, &mut audit, rep);
    }

    audit
}

fn walk_lexical_hygiene(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut XmlLexicalHygieneAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        for (ak, av) in &el.attrs {
            if ak == "xml:space" && !matches!(av.as_str(), "default" | "preserve") {
                audit.invalid_xml_space_values += 1;
                rep.push(
                    "XML_INVALID_SPACE_ATTR",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("xml:space='{}' must be 'default' or 'preserve'", av),
                );
            }
            if (ak == "xmlns" || ak.starts_with("xmlns:")) && is_near_miss_ooxml_namespace(av) {
                audit
                    .suspicious_near_miss_namespaces
                    .push((part_name.to_string(), av.clone()));
                rep.push(
                    "XML_SUSPICIOUS_OOXML_NAMESPACE_TYPO",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.to_string()),
                    format!("malformed or misspelled OOXML namespace URI '{}'", av),
                );
            }
        }

        if matches!(
            el.local_name(),
            "t" | "delText" | "instrText" | "delInstrText"
        ) && matches!(el.prefix(), "w" | "m")
        {
            let text = el.text_concat();
            if has_leading_or_trailing_ascii_space(&text) {
                audit.text_nodes_with_edge_whitespace += 1;
                if el.attr("xml:space") != Some("preserve") {
                    audit.missing_xml_space_preserve += 1;
                    if strict_mode {
                        rep.push(
                            "XML_MISSING_SPACE_PRESERVE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "<{}> has leading/trailing space without xml:space='preserve'",
                                el.qname
                            ),
                        );
                    }
                }
            }
        }

        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn has_leading_or_trailing_ascii_space(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let b = s.as_bytes();
    matches!(b[0], b' ' | b'\t' | b'\n' | b'\r')
        || matches!(b[b.len() - 1], b' ' | b'\t' | b'\n' | b'\r')
}

fn is_near_miss_ooxml_namespace(uri: &str) -> bool {
    if CANONICAL_OOXML_NAMESPACES.binary_search(&uri).is_ok() {
        return false;
    }
    if uri.starts_with("http://schemas.openxmlformats.org/wordprocessingml/")
        || uri.starts_with("http://purl.oclc.org/ooxml/wordprocessingml/")
    {
        return true;
    }
    false
}
