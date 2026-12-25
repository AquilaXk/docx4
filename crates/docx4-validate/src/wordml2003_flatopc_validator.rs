use crate::strict_map::decode_base64_clean;
use crate::{validate_docx_bytes, ValidationReport, WordConformanceTier};
use docx4_opc::build_zip_from_named_parts;
use docx4_xml::{serialize_xml_document, XmlDocument, XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XmlSingleFileContainerAudit {
    pub container_kind: &'static str,
    pub extracted_parts_count: usize,
    pub binary_bindata_count: usize,
    pub wordml_paragraphs_counted: usize,
    pub wordml_tables_counted: usize,
}

pub fn validate_flat_opc_or_wordml2003_xml(
    xml_bytes: &[u8],
    xml_limits: &XmlLimits,
) -> (ValidationReport, XmlSingleFileContainerAudit) {
    let mut rep = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let mut audit = XmlSingleFileContainerAudit {
        container_kind: "unknown",
        ..XmlSingleFileContainerAudit::default()
    };

    let doc = match docx4_xml::parse_xml_bytes(xml_bytes, xml_limits) {
        Ok(d) => d,
        Err(e) => {
            rep.push(
                "XML_CONTAINER_MALFORMED",
                WordConformanceTier::OpenRefusedFatal,
                None,
                format!("malformed single-file XML document: {:?}", e),
            );
            return (rep, audit);
        }
    };

    match doc.root.local_name() {
        "package" => {
            audit.container_kind = "flat_opc";
            validate_flat_opc_tree(&doc.root, &mut audit, &mut rep);
        }
        "wordDocument" => {
            audit.container_kind = "wordml_2003";
            validate_wordml2003_tree(&doc.root, &mut audit, &mut rep);
        }
        other => {
            rep.push(
                "XML_CONTAINER_UNRECOGNIZED_ROOT",
                WordConformanceTier::OpenRefusedFatal,
                None,
                format!(
                    "expected pkg:package or w:wordDocument root, got <{}>",
                    other
                ),
            );
        }
    }

    (rep, audit)
}

fn validate_flat_opc_tree(
    root: &XmlElement,
    audit: &mut XmlSingleFileContainerAudit,
    rep: &mut ValidationReport,
) {
    let mut parts_map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut content_types_overrides: Vec<(String, String)> = Vec::new();

    for part_el in root.child_elements().filter(|c| c.local_name() == "part") {
        let raw_name = match part_el
            .attr("pkg:name")
            .or_else(|| part_el.attr_by_local("name"))
        {
            Some(n) if n.starts_with('/') && n.len() > 1 => n,
            Some(n) => {
                rep.push(
                    "FLATOPC_INVALID_PART_NAME",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(n.to_string()),
                    "pkg:part pkg:name must begin with '/'",
                );
                continue;
            }
            None => {
                rep.push(
                    "FLATOPC_MISSING_PART_NAME",
                    WordConformanceTier::OpenRefusedFatal,
                    None,
                    "<pkg:part> missing required pkg:name attribute",
                );
                continue;
            }
        };

        let ctype = match part_el
            .attr("pkg:contentType")
            .or_else(|| part_el.attr_by_local("contentType"))
        {
            Some(ct) if !ct.is_empty() => ct.to_string(),
            _ => {
                rep.push(
                    "FLATOPC_MISSING_CONTENT_TYPE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(raw_name.to_string()),
                    "<pkg:part> missing required pkg:contentType attribute",
                );
                continue;
            }
        };

        let norm_key = raw_name.trim_start_matches('/').to_string();
        let mut payload_bytes: Option<Vec<u8>> = None;

        for c in part_el.child_elements() {
            match c.local_name() {
                "xmlData" => {
                    if let Some(inner_root) = c.child_elements().next() {
                        let sub_doc = XmlDocument {
                            declaration: Some(String::from(
                                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
                            )),
                            root_namespaces: Default::default(),
                            root: inner_root.clone(),
                        };
                        payload_bytes = Some(serialize_xml_document(&sub_doc));
                    } else {
                        rep.push(
                            "FLATOPC_EMPTY_XMLDATA",
                            WordConformanceTier::OpenRefusedFatal,
                            Some(norm_key.clone()),
                            "<pkg:xmlData> contains no root XML element",
                        );
                    }
                }
                "binaryData" => {
                    audit.binary_bindata_count += 1;
                    let b64 = c.text_concat();
                    match decode_base64_clean(&b64) {
                        Ok(decoded) => payload_bytes = Some(decoded),
                        Err(_) => {
                            rep.push(
                                "FLATOPC_INVALID_BASE64",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(norm_key.clone()),
                                "invalid Base64 stream inside <pkg:binaryData>",
                            );
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some(bytes) = payload_bytes {
            audit.extracted_parts_count += 1;
            if parts_map.insert(norm_key.clone(), bytes).is_some() {
                rep.push(
                    "FLATOPC_DUPLICATE_PART",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(norm_key),
                    "duplicate pkg:part name in Flat OPC package",
                );
            } else {
                content_types_overrides.push((raw_name.to_string(), ctype));
            }
        }
    }

    if !parts_map.contains_key("[Content_Types].xml") {
        let mut ct = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>",
        );
        for (pn, mime) in &content_types_overrides {
            if !pn.ends_with(".rels") {
                ct.push_str(&format!(
                    "<Override PartName=\"{}\" ContentType=\"{}\"/>",
                    pn, mime
                ));
            }
        }
        ct.push_str("</Types>");
        parts_map.insert("[Content_Types].xml".to_string(), ct.into_bytes());
    }

    let vec_parts: Vec<(String, Vec<u8>)> = parts_map.into_iter().collect();
    let triples: Vec<(String, Vec<u8>, bool)> =
        vec_parts.into_iter().map(|(n, b)| (n, b, true)).collect();
    let zip_bytes = build_zip_from_named_parts(&triples);
    let inner_rep = validate_docx_bytes(&zip_bytes);
    for f in inner_rep.findings {
        rep.push(f.code, f.tier, f.part, f.detail);
    }
}

fn validate_wordml2003_tree(
    root: &XmlElement,
    audit: &mut XmlSingleFileContainerAudit,
    rep: &mut ValidationReport,
) {
    let has_body = root.child_elements().any(|c| c.local_name() == "body");
    if !has_body {
        rep.push(
            "WORDML2003_MISSING_BODY",
            WordConformanceTier::OpenRefusedFatal,
            None,
            "<w:wordDocument> missing required <w:body> child",
        );
        return;
    }

    let mut defined_bindata_uris = BTreeSet::new();
    let mut referenced_bindata_uris = Vec::new();
    let mut defined_styles = BTreeSet::new();

    if let Some(styles_el) = root.child_elements().find(|c| c.local_name() == "styles") {
        for st in styles_el
            .child_elements()
            .filter(|c| c.local_name() == "style")
        {
            if let Some(sid) = st.attr("w:styleId").or_else(|| st.attr_by_local("styleId")) {
                if !defined_styles.insert(sid.to_string()) {
                    rep.push(
                        "WORDML2003_DUPLICATE_STYLE_ID",
                        WordConformanceTier::Warning,
                        None,
                        format!("duplicate WordprocessingML 2003 XML styleId '{}'", sid),
                    );
                }
            }
        }
    }

    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "p" => audit.wordml_paragraphs_counted += 1,
            "tbl" => audit.wordml_tables_counted += 1,
            "binData" => {
                audit.binary_bindata_count += 1;
                if let Some(nm) = el.attr("w:name").or_else(|| el.attr_by_local("name")) {
                    if !nm.starts_with("wordml://") {
                        rep.push(
                            "WORDML2003_BINDATA_BAD_SCHEME",
                            WordConformanceTier::Warning,
                            None,
                            format!("w:binData w:name='{}' should use wordml:// URI scheme", nm),
                        );
                    }
                    defined_bindata_uris.insert(nm.to_string());
                }
                let b64 = el.text_concat();
                if decode_base64_clean(&b64).is_err() {
                    rep.push(
                        "WORDML2003_INVALID_BINDATA_BASE64",
                        WordConformanceTier::ContentLoss,
                        None,
                        "corrupt Base64 payload in <w:binData>",
                    );
                }
            }
            "imagedata" => {
                if let Some(src) = el.attr("src") {
                    if src.starts_with("wordml://") {
                        referenced_bindata_uris.push(src.to_string());
                    }
                }
            }
            "tc" => {
                let has_p = el
                    .child_elements()
                    .any(|c| matches!(c.local_name(), "p" | "tbl"));
                if !has_p {
                    rep.push(
                        "WORDML2003_TC_NO_PARAGRAPH",
                        WordConformanceTier::Warning,
                        None,
                        "WordprocessingML 2003 XML <w:tc> contains no <w:p>",
                    );
                }
            }
            _ => {}
        }

        for c in el.child_elements() {
            stack.push(c);
        }
    }

    for src in referenced_bindata_uris {
        if !defined_bindata_uris.contains(&src) {
            rep.push(
                "WORDML2003_DANGLING_BINDATA_REF",
                WordConformanceTier::ContentLoss,
                None,
                format!("<v:imagedata src='{}'> has no matching <w:binData>", src),
            );
        }
    }
}
