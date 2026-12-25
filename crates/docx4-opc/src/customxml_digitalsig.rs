// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use docx4_xml::{
    c14n_digest::{render_canonical_c14n, sha256_digest_bytes, C14nOptions},
    parse_xml_bytes,
    stream_writer::{XmlStreamWriter, XmlWriterConfig},
    xsd_datatypes::{decode_xsd_base64, encode_xsd_base64},
    XmlDocument, XmlLimits,
};

use crate::{
    rel_uri_graph::{owner_part_from_rels_path, resolve_opc_relative_target},
    EntryPayload, OpcError, OpcPackage,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomXmlPartEntry {
    pub item_part: String,
    pub props_part: Option<String>,
    pub store_item_id: Option<String>,
    pub schema_uris: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigitalSignatureReference {
    pub uri: String,
    pub resolved_part: String,
    pub expected_digest_b64: String,
    pub actual_digest_b64: Option<String>,
    pub digest_matches: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigitalSignatureAudit {
    pub origin_part_present: bool,
    pub signature_parts: Vec<String>,
    pub references: Vec<DigitalSignatureReference>,
    pub all_digests_valid: bool,
}

pub fn normalize_store_item_id(guid: &str) -> String {
    let trimmed = guid.trim();
    let stripped = trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(trimmed);
    format!("{{{}}}", stripped.to_ascii_uppercase())
}

pub fn discover_custom_xml_parts(
    pkg: &OpcPackage,
    limits: &XmlLimits,
) -> Result<Vec<CustomXmlPartEntry>, OpcError> {
    let item_parts: Vec<String> = pkg
        .entries
        .keys()
        .filter(|k| {
            k.starts_with("customXml/")
                && k.ends_with(".xml")
                && !k.contains("itemProps")
                && !k.ends_with(".rels")
        })
        .cloned()
        .collect();

    let mut out = Vec::with_capacity(item_parts.len());
    for item_part in item_parts {
        let rels_path = crate::rel_uri_graph::rels_path_for_owner_part(&item_part);
        let mut props_part = None;
        if let Some(store) = pkg.rels.get(&rels_path) {
            for rel in store.by_id.values() {
                if !rel.is_external && rel.rel_type.ends_with("/customXmlProps") {
                    if let Ok(resolved) = resolve_opc_relative_target(&item_part, &rel.target) {
                        if pkg.entries.contains_key(&resolved) {
                            props_part = Some(resolved);
                            break;
                        }
                    }
                }
            }
        }
        if props_part.is_none() {
            if let Some(num_suffix) = item_part
                .strip_prefix("customXml/item")
                .and_then(|s| s.strip_suffix(".xml"))
            {
                let candidate = format!("customXml/itemProps{}.xml", num_suffix);
                if pkg.entries.contains_key(&candidate) {
                    props_part = Some(candidate);
                }
            }
        }

        let mut store_item_id = None;
        let mut schema_uris = Vec::new();
        if let Some(pp) = &props_part {
            if let Some(bytes) = pkg.part_bytes(pp) {
                if let Ok(doc) = parse_xml_bytes(bytes, limits) {
                    if let Some(id) = doc
                        .root
                        .attr("ds:itemID")
                        .or_else(|| doc.root.attr_by_local("itemID"))
                    {
                        store_item_id = Some(normalize_store_item_id(id));
                    }
                    for ch in doc.root.child_elements() {
                        if ch.local_name() == "schemaRefs" {
                            for sr in ch.child_elements() {
                                if sr.local_name() == "schemaRef" {
                                    if let Some(u) =
                                        sr.attr("ds:uri").or_else(|| sr.attr_by_local("uri"))
                                    {
                                        schema_uris.push(u.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        out.push(CustomXmlPartEntry {
            item_part,
            props_part,
            store_item_id,
            schema_uris,
        });
    }
    Ok(out)
}

pub fn find_custom_xml_by_store_id(
    pkg: &OpcPackage,
    store_id: &str,
    limits: &XmlLimits,
) -> Result<Option<(String, XmlDocument)>, OpcError> {
    let want = normalize_store_item_id(store_id);
    let catalog = discover_custom_xml_parts(pkg, limits)?;
    for entry in catalog {
        if entry.store_item_id.as_deref() == Some(want.as_str()) {
            if let Some(bytes) = pkg.part_bytes(&entry.item_part) {
                let doc = parse_xml_bytes(bytes, limits)?;
                return Ok(Some((entry.item_part, doc)));
            }
        }
    }
    Ok(None)
}

pub fn insert_custom_xml_store_part(
    pkg: &mut OpcPackage,
    index_1based: usize,
    store_item_id: &str,
    schema_uri: Option<&str>,
    xml_payload: Vec<u8>,
) {
    let norm_id = normalize_store_item_id(store_item_id);
    let item_path = format!("customXml/item{}.xml", index_1based);
    let props_path = format!("customXml/itemProps{}.xml", index_1based);
    let rels_path = format!("customXml/_rels/item{}.xml.rels", index_1based);

    let mut w = XmlStreamWriter::with_config(XmlWriterConfig {
        auto_preserve_space_on_w_t: false,
        ..XmlWriterConfig::default()
    });
    w.start_element(
        "ds:datastoreItem",
        &[
            (
                "xmlns:ds",
                "http://schemas.openxmlformats.org/officeDocument/2006/customXml",
            ),
            ("ds:itemID", &norm_id),
        ],
    );
    w.start_element("ds:schemaRefs", &[]);
    if let Some(uri) = schema_uri {
        w.empty_element("ds:schemaRef", &[("ds:uri", uri)]);
    }
    w.end_element();
    w.end_element();
    let props_bytes = w.finish_bytes();

    let rels_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps\" Target=\"itemProps{}.xml\"/>\
</Relationships>",
        index_1based
    )
    .into_bytes();

    pkg.entries
        .insert(item_path, EntryPayload::DirtyUncompressed(xml_payload));
    pkg.entries.insert(
        props_path.clone(),
        EntryPayload::DirtyUncompressed(props_bytes),
    );
    pkg.entries.insert(
        rels_path.clone(),
        EntryPayload::DirtyUncompressed(rels_xml.clone()),
    );

    if let Ok(rs) = crate::RelStore::parse_rels_xml(&rels_path, &rels_xml, &XmlLimits::default()) {
        pkg.rels.insert(rels_path, rs);
    }
    if let Some(ct) = &mut pkg.content_types {
        ct.register_override(
            &props_path,
            "application/vnd.openxmlformats-officedocument.customXmlProperties+xml",
        );
    }
}

pub fn audit_package_digital_signatures(
    pkg: &OpcPackage,
    limits: &XmlLimits,
) -> Result<DigitalSignatureAudit, OpcError> {
    let origin_present = pkg
        .entries
        .keys()
        .any(|k| k.starts_with("_xmlsignatures/") && k.ends_with(".sigs"));

    let sig_parts: Vec<String> = pkg
        .entries
        .keys()
        .filter(|k| k.starts_with("_xmlsignatures/") && k.ends_with(".xml"))
        .cloned()
        .collect();

    let mut references = Vec::new();
    let mut all_valid = !sig_parts.is_empty();

    for sig_part in &sig_parts {
        let bytes = match pkg.part_bytes(sig_part) {
            Some(b) => b,
            None => continue,
        };
        let doc = parse_xml_bytes(bytes, limits)?;
        let mut ref_els = Vec::new();
        collect_reference_elements(&doc.root, &mut ref_els);

        for ref_el in ref_els {
            let uri = match ref_el.attr("URI") {
                Some(u) if u.starts_with('/') => u.to_string(),
                _ => continue,
            };
            let part_query = uri
                .split('?')
                .next()
                .unwrap_or(&uri)
                .trim_start_matches('/')
                .to_string();
            let expected_b64 = ref_el
                .child_elements()
                .find(|c| c.local_name() == "DigestValue")
                .map(|c| c.text_concat().trim().to_string())
                .unwrap_or_default();
            if expected_b64.is_empty() {
                continue;
            }

            let actual_b64 = compute_part_sha256_b64(pkg, &part_query, limits);
            let matches = match (&actual_b64, decode_xsd_base64(&expected_b64)) {
                (Some(act), Some(exp_raw)) => decode_xsd_base64(act).as_ref() == Some(&exp_raw),
                _ => false,
            };
            if !matches {
                all_valid = false;
            }
            references.push(DigitalSignatureReference {
                uri,
                resolved_part: part_query,
                expected_digest_b64: expected_b64,
                actual_digest_b64: actual_b64,
                digest_matches: matches,
            });
        }
    }

    Ok(DigitalSignatureAudit {
        origin_part_present: origin_present,
        signature_parts: sig_parts,
        references,
        all_digests_valid: all_valid,
    })
}

fn collect_reference_elements<'a>(
    el: &'a docx4_xml::XmlElement,
    out: &mut Vec<&'a docx4_xml::XmlElement>,
) {
    if el.local_name() == "Reference" {
        out.push(el);
    }
    for ch in el.child_elements() {
        collect_reference_elements(ch, out);
    }
}

fn compute_part_sha256_b64(
    pkg: &OpcPackage,
    part_name: &str,
    limits: &XmlLimits,
) -> Option<String> {
    let bytes = pkg.part_bytes(part_name)?;
    if part_name.ends_with(".xml") || part_name.ends_with(".rels") {
        if let Ok(doc) = parse_xml_bytes(bytes, limits) {
            let c14n = render_canonical_c14n(&doc, &C14nOptions::default());
            return Some(encode_xsd_base64(&sha256_digest_bytes(&c14n)));
        }
    }
    Some(encode_xsd_base64(&sha256_digest_bytes(bytes)))
}

pub fn create_package_part_digest_manifest(
    pkg: &OpcPackage,
    limits: &XmlLimits,
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for name in pkg.entries.keys() {
        if name.starts_with("_xmlsignatures/") {
            continue;
        }
        if let Some(d) = compute_part_sha256_b64(pkg, name, limits) {
            map.insert(name.clone(), d);
        }
    }
    for (rels_path, store) in &pkg.rels {
        let owner = owner_part_from_rels_path(rels_path);
        let _ = (owner, store.by_id.len());
    }
    map
}
