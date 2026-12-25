use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::XmlLimits;
use std::collections::BTreeMap;

const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

const SINGLETON_DOC_REL_TAILS: &[&str] = &[
    "comments",
    "commentsExtended",
    "commentsExtensible",
    "commentsIds",
    "endnotes",
    "fontTable",
    "footnotes",
    "glossaryDocument",
    "numbering",
    "people",
    "settings",
    "styles",
    "webSettings",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelationshipInvariantsAudit {
    pub rels_parts_inspected: usize,
    pub total_relationships_inspected: usize,
    pub invalid_ncname_ids: usize,
    pub invalid_type_uris: usize,
    pub rels_of_rels_violations: usize,
    pub singleton_cardinality_violations: usize,
}

pub fn validate_relationship_graph_invariants(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> RelationshipInvariantsAudit {
    let mut audit = RelationshipInvariantsAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".rels") {
            continue;
        }
        audit.rels_parts_inspected += 1;

        if part_name.ends_with(".rels.rels") {
            audit.rels_of_rels_violations += 1;
            rep.push(
                "REL_FORBIDDEN_RELS_OF_RELS",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.clone()),
                "ISO/IEC 29500-2 §9.3 forbids relationship parts targeting another .rels part",
            );
        }

        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };

        if doc.root.local_name() != "Relationships" {
            rep.push(
                "REL_WRONG_ROOT_ELEMENT",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.clone()),
                format!("expected <Relationships> root, found <{}>", doc.root.qname),
            );
            continue;
        }

        if let Some(ns) = doc.root.attr("xmlns") {
            if ns != RELS_NS {
                rep.push(
                    "REL_WRONG_XMLNS",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.clone()),
                    format!("invalid .rels namespace '{}'", ns),
                );
            }
        }

        let mut tail_counts: BTreeMap<String, usize> = BTreeMap::new();
        for c in doc.root.child_elements() {
            if c.local_name() != "Relationship" {
                rep.push(
                    "REL_UNEXPECTED_CHILD_TAG",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.clone()),
                    format!("unexpected element <{}> inside <Relationships>", c.qname),
                );
                continue;
            }
            audit.total_relationships_inspected += 1;
            inspect_single_relationship_element(
                c,
                part_name,
                strict_mode,
                &mut tail_counts,
                &mut audit,
                rep,
            );
        }

        if part_name == "word/_rels/document.xml.rels" {
            for &singleton in SINGLETON_DOC_REL_TAILS {
                if let Some(&cnt) = tail_counts.get(singleton) {
                    if cnt > 1 {
                        audit.singleton_cardinality_violations += 1;
                        rep.push(
                            "REL_SINGLETON_PART_MULTIPLICITY",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.clone()),
                            format!(
                                "document.xml.rels declares {} '{}' relationships (maximum 1 allowed)",
                                cnt, singleton
                            ),
                        );
                    }
                }
            }
        }
    }

    audit
}

fn inspect_single_relationship_element(
    el: &docx4_xml::XmlElement,
    part_name: &str,
    strict_mode: bool,
    tail_counts: &mut BTreeMap<String, usize>,
    audit: &mut RelationshipInvariantsAudit,
    rep: &mut ValidationReport,
) {
    match el.attr("Id") {
        Some(id) => {
            if !is_valid_xml_ncname(id) {
                audit.invalid_ncname_ids += 1;
                rep.push(
                    "REL_ID_NOT_XML_NCNAME",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "Relationship Id='{}' violates XML xsd:ID / NCName syntax",
                        id
                    ),
                );
            }
        }
        None => {
            rep.push(
                "REL_MISSING_ID_ATTR",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<Relationship> missing required Id attribute",
            );
        }
    }

    match el.attr("Type") {
        Some(rtype) => {
            if !is_absolute_iri(rtype) {
                audit.invalid_type_uris += 1;
                rep.push(
                    "REL_TYPE_NOT_ABSOLUTE_IRI",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("Relationship Type='{}' must be an absolute URI", rtype),
                );
            }
            if let Some(tail) = rtype.rsplit('/').next() {
                *tail_counts.entry(tail.to_string()).or_insert(0) += 1;
            }
        }
        None => {
            rep.push(
                "REL_MISSING_TYPE_ATTR",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<Relationship> missing required Type attribute",
            );
        }
    }

    let target_mode = el.attr("TargetMode").unwrap_or("Internal");
    if !matches!(target_mode, "Internal" | "External") {
        rep.push(
            "REL_INVALID_TARGET_MODE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "invalid TargetMode='{}' (expected Internal or External)",
                target_mode
            ),
        );
    }

    match el.attr("Target") {
        Some(tgt) if !tgt.is_empty() => {
            if target_mode == "Internal" && tgt.contains('#') && strict_mode {
                rep.push(
                    "REL_INTERNAL_TARGET_HAS_FRAGMENT",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "internal Relationship Target='{}' contains URI fragment",
                        tgt
                    ),
                );
            }
        }
        _ => {
            rep.push(
                "REL_EMPTY_OR_MISSING_TARGET",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<Relationship> missing non-empty Target attribute",
            );
        }
    }
}

pub fn is_valid_xml_ncname(s: &str) -> bool {
    let mut chars = s.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return false,
    };
    if !(first.is_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

pub(crate) fn is_absolute_iri(s: &str) -> bool {
    let (scheme, rest) = match s.split_once(':') {
        Some((a, b)) => (a, b),
        None => return false,
    };
    if scheme.is_empty() || rest.is_empty() {
        return false;
    }
    let mut sc = scheme.chars();
    let f = match sc.next() {
        Some(c) => c,
        None => return false,
    };
    f.is_ascii_alphabetic() && sc.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}
