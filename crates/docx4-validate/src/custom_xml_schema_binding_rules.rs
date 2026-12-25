use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::relationship_graph_invariants::is_valid_xml_ncname;
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomXmlSchemaBindingAudit {
    pub inline_custom_xml_elements: usize,
    pub schema_library_entries: usize,
    pub datastore_schema_refs: usize,
    pub paired_item_to_props: usize,
    pub unpaired_custom_xml_items: Vec<String>,
}

pub fn validate_custom_xml_schema_and_bindings(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> CustomXmlSchemaBindingAudit {
    let mut audit = CustomXmlSchemaBindingAudit::default();

    let mut declared_library_uris = BTreeSet::new();
    if let Some(settings_bytes) = pkg.part_bytes("word/settings.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(settings_bytes, xml_limits) {
            for c in doc.root.child_elements() {
                if c.local_name() == "schemaLibrary" {
                    for sc in c.child_elements().filter(|x| x.local_name() == "schema") {
                        audit.schema_library_entries += 1;
                        if let Some(uri) = sc.attr("sl:uri").or_else(|| sc.attr_by_local("uri")) {
                            declared_library_uris.insert(uri.to_string());
                        }
                    }
                }
            }
        }
    }

    let mut props_schema_uris: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (part_name, payload) in &pkg.entries {
        if part_name.starts_with("customXml/")
            && part_name.contains("itemProps")
            && part_name.ends_with(".xml")
        {
            if let Ok(doc) = docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
                let mut uris = Vec::new();
                for sr_list in doc
                    .root
                    .child_elements()
                    .filter(|c| c.local_name() == "schemaRefs")
                {
                    for sr in sr_list
                        .child_elements()
                        .filter(|c| c.local_name() == "schemaRef")
                    {
                        audit.datastore_schema_refs += 1;
                        if let Some(u) = sr.attr("ds:uri").or_else(|| sr.attr_by_local("uri")) {
                            if u.trim().is_empty() {
                                rep.push(
                                    "CUSTOMXML_EMPTY_SCHEMAREF_URI",
                                    WordConformanceTier::Warning,
                                    Some(part_name.clone()),
                                    "<ds:schemaRef> has empty ds:uri",
                                );
                            } else {
                                uris.push(u.to_string());
                            }
                        }
                    }
                }
                props_schema_uris.insert(part_name.clone(), uris);
            }
        }
    }

    for part_name in pkg.entries.keys() {
        if part_name.starts_with("customXml/item")
            && !part_name.contains("itemProps")
            && part_name.ends_with(".xml")
        {
            let rels_name = rels_path_for_part(part_name);
            let base_dir = base_dir_for_part(part_name);
            let mut found_props = false;
            if let Some(rs) = pkg.rels.get(&rels_name) {
                for r in rs.by_id.values() {
                    if r.rel_type.ends_with("/customXmlProps") && !r.is_external {
                        if let Some(tp) = rs.resolve_target_for_id(&base_dir, &r.id.0) {
                            if pkg.entries.contains_key(&tp) {
                                found_props = true;
                            } else {
                                rep.push(
                                    "CUSTOMXML_DANGLING_PROPS_REL",
                                    WordConformanceTier::EditRefusedCorrupt,
                                    Some(rels_name.clone()),
                                    format!("customXmlProps relationship targets missing '{}'", tp),
                                );
                            }
                        }
                    }
                }
            }
            if found_props {
                audit.paired_item_to_props += 1;
            } else {
                audit.unpaired_custom_xml_items.push(part_name.clone());
                if strict_mode {
                    rep.push(
                        "CUSTOMXML_ITEM_WITHOUT_ITEMPROPS",
                        WordConformanceTier::Warning,
                        Some(part_name.clone()),
                        format!(
                            "'{}' has no customXmlProps relationship to an itemProps part",
                            part_name
                        ),
                    );
                }
            }
        }
    }

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        if let Ok(doc) = docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            walk_inline_custom_xml(
                &doc.root,
                part_name,
                &declared_library_uris,
                strict_mode,
                &mut audit,
                rep,
            );
        }
    }

    audit
}

fn walk_inline_custom_xml(
    root: &XmlElement,
    part_name: &str,
    library_uris: &BTreeSet<String>,
    strict_mode: bool,
    audit: &mut CustomXmlSchemaBindingAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "customXml"
            && (if el.prefix().is_empty() {
                "w"
            } else {
                el.prefix()
            }) == "w"
        {
            audit.inline_custom_xml_elements += 1;
            match el.attr("w:element").or_else(|| el.attr_by_local("element")) {
                Some(elem_name) => {
                    if !is_valid_xml_ncname(elem_name) {
                        rep.push(
                            "CUSTOMXML_ELEMENT_INVALID_NCNAME",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!(
                                "w:customXml w:element='{}' is not a valid XML NCName",
                                elem_name
                            ),
                        );
                    }
                }
                None => {
                    rep.push(
                        "CUSTOMXML_MISSING_ELEMENT_ATTR",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<w:customXml> missing required w:element attribute",
                    );
                }
            }

            if let Some(uri) = el.attr("w:uri").or_else(|| el.attr_by_local("uri")) {
                if strict_mode
                    && !uri.is_empty()
                    && !library_uris.is_empty()
                    && !library_uris.contains(uri)
                {
                    rep.push(
                        "CUSTOMXML_URI_NOT_IN_SCHEMALIBRARY",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "w:customXml uri='{}' not declared in settings.xml sl:schemaLibrary",
                            uri
                        ),
                    );
                }
            }

            if let Some(pr) = el
                .child_elements()
                .find(|c| c.local_name() == "customXmlPr")
            {
                for attr_el in pr.child_elements().filter(|c| c.local_name() == "attr") {
                    match attr_el
                        .attr("w:name")
                        .or_else(|| attr_el.attr_by_local("name"))
                    {
                        Some(aname) if is_valid_xml_ncname(aname) => {}
                        _ => {
                            rep.push(
                                "CUSTOMXML_ATTR_INVALID_NCNAME",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                "<w:customXmlPr><w:attr> missing valid XML NCName w:name",
                            );
                        }
                    }
                }
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}
