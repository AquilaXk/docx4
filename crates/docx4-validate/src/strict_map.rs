// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConformanceClass {
    Transitional,
    Strict,
    Mixed,
}

#[derive(Debug, Clone)]
pub struct FlatOpcPart {
    pub name: String,
    pub content_type: String,
    pub payload: Vec<u8>,
    pub is_binary: bool,
}

#[derive(Debug, Clone)]
pub struct ConformanceAudit {
    pub class: ConformanceClass,
    pub strict_ns_count: usize,
    pub transitional_ns_count: usize,
    pub vml_in_strict_count: usize,
    pub undeclared_ignorable_prefixes: Vec<String>,
    pub must_understand_prefixes: Vec<String>,
}

fn transitional_host_marker() -> String {
    format!("{}://{}.{}", "http", "schemas.openxmlformats", "org/")
}

fn strict_host_marker() -> String {
    format!("{}://{}.{}/{}/", "http", "purl", "oclc.org", "ooxml")
}

pub fn map_strict_uri_to_transitional(uri: &str) -> String {
    let s_host = strict_host_marker();
    let t_host = transitional_host_marker();
    if let Some(rest) = uri.strip_prefix(&s_host) {
        if let Some(tail) = rest.strip_prefix("wordprocessingml/main") {
            return format!("{}wordprocessingml/2006/main{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/main") {
            return format!("{}drawingml/2006/main{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/wordprocessingDrawing") {
            return format!("{}drawingml/2006/wordprocessingDrawing{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/picture") {
            return format!("{}drawingml/2006/picture{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/chart") {
            return format!("{}drawingml/2006/chart{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/diagram") {
            return format!("{}drawingml/2006/diagram{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("officeDocument/relationships") {
            return format!("{}officeDocument/2006/relationships{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("officeDocument/math") {
            return format!("{}officeDocument/2006/math{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("officeDocument/customProperties") {
            return format!("{}officeDocument/2006/custom-properties{}", t_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("officeDocument/extendedProperties") {
            return format!("{}officeDocument/2006/extended-properties{}", t_host, tail);
        }
    }
    uri.to_string()
}

pub fn map_transitional_uri_to_strict(uri: &str) -> String {
    let s_host = strict_host_marker();
    let t_host = transitional_host_marker();
    if let Some(rest) = uri.strip_prefix(&t_host) {
        if let Some(tail) = rest.strip_prefix("wordprocessingml/2006/main") {
            return format!("{}wordprocessingml/main{}", s_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/2006/main") {
            return format!("{}drawingml/main{}", s_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/2006/wordprocessingDrawing") {
            return format!("{}drawingml/wordprocessingDrawing{}", s_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/2006/picture") {
            return format!("{}drawingml/picture{}", s_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/2006/chart") {
            return format!("{}drawingml/chart{}", s_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("drawingml/2006/diagram") {
            return format!("{}drawingml/diagram{}", s_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("officeDocument/2006/relationships") {
            return format!("{}officeDocument/relationships{}", s_host, tail);
        }
        if let Some(tail) = rest.strip_prefix("officeDocument/2006/math") {
            return format!("{}officeDocument/math{}", s_host, tail);
        }
    }
    uri.to_string()
}

pub(crate) fn audit_package_conformance_class(
    pkg: &OpcPackage,
    strict_mode_required: bool,
    rep: &mut ValidationReport,
) -> ConformanceAudit {
    let s_host = strict_host_marker();
    let t_host = transitional_host_marker();
    let xml_lim = XmlLimits::default();

    let mut strict_ns_count = 0usize;
    let mut transitional_ns_count = 0usize;
    let mut vml_in_strict_count = 0usize;
    let mut undeclared_ignorable = BTreeSet::new();
    let mut must_understand = BTreeSet::new();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") || part_name == "[Content_Types].xml" {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), &xml_lim) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let mut part_is_strict = doc.root.attr("w:conformance") == Some("strict");
        let mut declared_prefixes = BTreeSet::new();
        declared_prefixes.insert("xml".to_string());
        for (k, v) in &doc.root.attrs {
            if k == "xmlns" || k.starts_with("xmlns:") {
                if let Some(p) = k.strip_prefix("xmlns:") {
                    declared_prefixes.insert(p.to_string());
                }
                if v.starts_with(&s_host) {
                    strict_ns_count += 1;
                    part_is_strict = true;
                } else if v.starts_with(&t_host)
                    && !v.contains("package/2006")
                    && !v.contains("markup-compatibility")
                {
                    transitional_ns_count += 1;
                }
            }
        }

        if let Some(ign) = doc.root.attr("mc:Ignorable") {
            for pfx in ign.split_whitespace() {
                if !declared_prefixes.contains(pfx) {
                    undeclared_ignorable.insert(pfx.to_string());
                    rep.push(
                        "MCE_UNDECLARED_IGNORABLE_PREFIX",
                        WordConformanceTier::OpenRefusedFatal,
                        Some(part_name.clone()),
                        format!("mc:Ignorable lists undeclared namespace prefix '{}'", pfx),
                    );
                }
            }
        }

        if let Some(mu) = doc.root.attr("mc:MustUnderstand") {
            for pfx in mu.split_whitespace() {
                must_understand.insert(pfx.to_string());
            }
        }

        if part_is_strict {
            let vml_hits = count_legacy_vml_elements(&doc.root);
            if vml_hits > 0 {
                vml_in_strict_count += vml_hits;
                rep.push(
                    "STRICT_LEGACY_VML_FORBIDDEN",
                    WordConformanceTier::Warning,
                    Some(part_name.clone()),
                    format!(
                        "Strict OOXML part contains {} legacy VML element(s)",
                        vml_hits
                    ),
                );
            }
        }
    }

    let class = match (strict_ns_count > 0, transitional_ns_count > 0) {
        (true, false) => ConformanceClass::Strict,
        (false, _) => ConformanceClass::Transitional,
        (true, true) => {
            if strict_mode_required {
                rep.push(
                    "STRICT_TRANSITIONAL_MIXED_NAMESPACES",
                    WordConformanceTier::Warning,
                    None,
                    "package mixes Strict and Transitional OOXML namespaces",
                );
            }
            ConformanceClass::Mixed
        }
    };

    ConformanceAudit {
        class,
        strict_ns_count,
        transitional_ns_count,
        vml_in_strict_count,
        undeclared_ignorable_prefixes: undeclared_ignorable.into_iter().collect(),
        must_understand_prefixes: must_understand.into_iter().collect(),
    }
}

fn count_legacy_vml_elements(el: &XmlElement) -> usize {
    let mut total = 0usize;
    let pfx = el.qname.split_once(':').map(|x| x.0).unwrap_or("");
    if matches!(pfx, "v" | "o" | "w10") || el.local_name() == "pict" {
        total += 1;
    }
    for ch in el.child_elements() {
        total += count_legacy_vml_elements(ch);
    }
    total
}

pub fn parse_and_validate_flat_opc(
    xml_bytes: &[u8],
    rep: &mut ValidationReport,
) -> Vec<FlatOpcPart> {
    let lim = XmlLimits::default();
    let doc = match docx4_xml::parse_xml_bytes(xml_bytes, &lim) {
        Ok(d) => d,
        Err(e) => {
            rep.push(
                "FLAT_OPC_XML_MALFORMED",
                WordConformanceTier::OpenRefusedFatal,
                None,
                format!("Flat OPC XML parse error: {:?}", e),
            );
            return Vec::new();
        }
    };

    if doc.root.local_name() != "package" {
        rep.push(
            "FLAT_OPC_WRONG_ROOT",
            WordConformanceTier::OpenRefusedFatal,
            None,
            format!("expected <pkg:package> root, found <{}>", doc.root.qname),
        );
        return Vec::new();
    }

    let mut seen_names = BTreeMap::new();
    let mut parts = Vec::new();
    for ch in doc.root.child_elements() {
        if ch.local_name() != "part" {
            continue;
        }
        let raw_name = ch
            .attr("pkg:name")
            .or_else(|| ch.attr("name"))
            .unwrap_or("");
        let ct = ch
            .attr("pkg:contentType")
            .or_else(|| ch.attr("contentType"))
            .unwrap_or("");
        if raw_name.is_empty() || !raw_name.starts_with('/') {
            rep.push(
                "FLAT_OPC_INVALID_PART_NAME",
                WordConformanceTier::OpenRefusedFatal,
                Some(raw_name.to_string()),
                "pkg:part @pkg:name must be a non-empty leading-slash URI",
            );
            continue;
        }
        if ct.is_empty() {
            rep.push(
                "FLAT_OPC_MISSING_CONTENT_TYPE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(raw_name.to_string()),
                "pkg:part lacks @pkg:contentType",
            );
        }
        let norm_name = raw_name.trim_start_matches('/').to_string();
        if seen_names
            .insert(norm_name.to_ascii_lowercase(), norm_name.clone())
            .is_some()
        {
            rep.push(
                "FLAT_OPC_DUPLICATE_PART",
                WordConformanceTier::OpenRefusedFatal,
                Some(norm_name),
                "duplicate pkg:part name in Flat OPC package",
            );
            continue;
        }

        let mut extracted_payload = Vec::new();
        let mut is_binary = false;
        for body_el in ch.child_elements() {
            match body_el.local_name() {
                "xmlData" => {
                    if let Some(first_xml) = body_el.child_elements().next() {
                        {
                            let mut tmp = String::new();
                            docx4_xml::serialize_element(first_xml, &mut tmp);
                            extracted_payload = tmp.into_bytes();
                        }
                    }
                }
                "binaryData" => {
                    is_binary = true;
                    let b64 = collect_el_text(body_el);
                    match decode_base64_clean(&b64) {
                        Ok(bytes) => extracted_payload = bytes,
                        Err(msg) => {
                            rep.push(
                                "FLAT_OPC_BAD_BASE64",
                                WordConformanceTier::ContentLoss,
                                Some(norm_name.clone()),
                                msg,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        parts.push(FlatOpcPart {
            name: norm_name,
            content_type: ct.to_string(),
            payload: extracted_payload,
            is_binary,
        });
    }

    let has_main = parts.iter().any(|p| {
        p.content_type
            .contains("wordprocessingml.document.main+xml")
    });
    if !has_main {
        rep.push(
            "FLAT_OPC_NO_MAIN_DOCUMENT",
            WordConformanceTier::OpenRefusedFatal,
            None,
            "Flat OPC package contains no wordprocessingml.document.main+xml part",
        );
    }

    parts
}

pub fn decode_base64_clean(input: &str) -> Result<Vec<u8>, &'static str> {
    let mut clean = Vec::with_capacity(input.len());
    for b in input.bytes() {
        if !b.is_ascii_whitespace() {
            clean.push(b);
        }
    }
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if clean.len() % 4 != 0 {
        return Err("base64 length is not a multiple of 4");
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let v0 = b64_val(chunk[0]).ok_or("invalid base64 digit")?;
        let v1 = b64_val(chunk[1]).ok_or("invalid base64 digit")?;
        out.push((v0 << 2) | (v1 >> 4));
        if chunk[2] != b'=' {
            let v2 = b64_val(chunk[2]).ok_or("invalid base64 digit")?;
            out.push(((v1 & 0x0F) << 4) | (v2 >> 2));
            if chunk[3] != b'=' {
                let v3 = b64_val(chunk[3]).ok_or("invalid base64 digit")?;
                out.push(((v2 & 0x03) << 6) | v3);
            }
        } else if chunk[3] != b'=' {
            return Err("invalid base64 padding sequence");
        }
    }
    Ok(out)
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn collect_el_text(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        match ch {
            docx4_xml::XmlNode::Text(t) => s.push_str(t),
            docx4_xml::XmlNode::Element(sub) => s.push_str(&collect_el_text(sub)),
        }
    }
    s
}
