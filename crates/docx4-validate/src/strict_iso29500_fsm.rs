use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrictIso29500Audit {
    pub is_strict_package: bool,
    pub strict_namespace_parts: usize,
    pub transitional_namespace_leaks: usize,
    pub transitional_rel_uri_leaks: usize,
    pub directional_alias_violations: usize,
    pub legacy_boolean_violations: usize,
    pub unpct_suffixed_measure_violations: usize,
    pub forbidden_legacy_elements: usize,
}

const TRANSITIONAL_NS_PREFIX: &str = "http://schemas.openxmlformats.org/";
const STRICT_NS_PREFIX: &str = "http://purl.oclc.org/ooxml/";

pub fn validate_iso29500_strict_automaton(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    force_strict_rules: bool,
    rep: &mut ValidationReport,
) -> StrictIso29500Audit {
    let mut audit = StrictIso29500Audit::default();

    let detected_strict = detect_strict_conformance_declaration(pkg, xml_limits);
    audit.is_strict_package = detected_strict;
    if !detected_strict && !force_strict_rules {
        return audit;
    }

    audit_strict_relationship_uris(pkg, &mut audit, rep);

    for (part_name, payload) in &pkg.entries {
        if part_name == "[Content_Types].xml"
            || part_name.ends_with(".rels")
            || !part_name.ends_with(".xml")
        {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        audit_strict_xml_tree(&doc.root, part_name, detected_strict, &mut audit, rep);
    }

    audit
}

fn detect_strict_conformance_declaration(pkg: &OpcPackage, xml_limits: &XmlLimits) -> bool {
    if let Some(rr) = pkg.rels.get("_rels/.rels") {
        for r in rr.by_id.values() {
            if r.rel_type.starts_with(STRICT_NS_PREFIX) {
                return true;
            }
        }
    }
    if let Some(doc_bytes) = pkg.part_bytes("word/document.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(doc_bytes, xml_limits) {
            if doc.root.attr("w:conformance") == Some("strict")
                || doc.root.attr_by_local("conformance") == Some("strict")
            {
                return true;
            }
            for (k, v) in &doc.root.attrs {
                if k.starts_with("xmlns") && v.starts_with(STRICT_NS_PREFIX) {
                    return true;
                }
            }
        }
    }
    false
}

fn audit_strict_relationship_uris(
    pkg: &OpcPackage,
    audit: &mut StrictIso29500Audit,
    rep: &mut ValidationReport,
) {
    for (rels_name, rel_set) in &pkg.rels {
        for rel in rel_set.by_id.values() {
            if rel.rel_type.starts_with(TRANSITIONAL_NS_PREFIX)
                && !rel.rel_type.contains("/package/2006/relationships/")
            {
                audit.transitional_rel_uri_leaks += 1;
                rep.push(
                    "STRICT_TRANSITIONAL_REL_URI",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(rels_name.clone()),
                    format!(
                        "Strict OOXML forbids Transitional relationship type '{}' on '{}'",
                        rel.rel_type, rel.id.0
                    ),
                );
            }
        }
    }
}

fn audit_strict_xml_tree(
    root: &XmlElement,
    part_name: &str,
    require_purl_ns: bool,
    audit: &mut StrictIso29500Audit,
    rep: &mut ValidationReport,
) {
    let mut part_has_purl = false;
    let mut stack: Vec<(&XmlElement, bool)> = vec![(root, false)];

    while let Some((el, in_fallback)) = stack.pop() {
        let now_fb = in_fallback || el.qname == "mc:Fallback";

        for (ak, av) in &el.attrs {
            if ak == "xmlns" || ak.starts_with("xmlns:") {
                if av.starts_with(STRICT_NS_PREFIX) {
                    part_has_purl = true;
                } else if require_purl_ns
                    && !now_fb
                    && av.starts_with(TRANSITIONAL_NS_PREFIX)
                    && !av.contains("markup-compatibility/2006")
                    && !av.contains("package/2006/")
                {
                    audit.transitional_namespace_leaks += 1;
                    rep.push(
                        "STRICT_TRANSITIONAL_XMLNS_LEAK",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "Strict part declares Transitional namespace {}='{}'",
                            ak, av
                        ),
                    );
                }
            }
        }

        if !now_fb {
            check_strict_element_and_attributes(el, part_name, audit, rep);
        }

        for c in el.child_elements() {
            stack.push((c, now_fb));
        }
    }

    if part_has_purl {
        audit.strict_namespace_parts += 1;
    }
}

fn check_strict_element_and_attributes(
    el: &XmlElement,
    part_name: &str,
    audit: &mut StrictIso29500Audit,
    rep: &mut ValidationReport,
) {
    let loc = el.local_name();
    let prefix = el.prefix();

    if matches!(prefix, "v" | "o" | "w10")
        || matches!(loc, "pict" | "object" | "fldData" | "movie" | "background")
    {
        audit.forbidden_legacy_elements += 1;
        rep.push(
            "STRICT_FORBIDDEN_ELEMENT",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "ISO/IEC 29500-1 Strict forbids legacy element <{}>",
                el.qname
            ),
        );
    }

    if loc == "jc" {
        if let Some(v) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
            if matches!(v, "left" | "right") {
                audit.directional_alias_violations += 1;
                rep.push(
                    "STRICT_JC_LEFT_RIGHT_ALIAS",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "ISO/IEC 29500-1 Strict requires 'start'/'end' instead of w:jc val='{}'",
                        v
                    ),
                );
            }
        }
    }

    if loc == "ind" {
        for legacy_side in ["w:left", "w:right", "w:leftChars", "w:rightChars"] {
            if el.attr(legacy_side).is_some() {
                audit.directional_alias_violations += 1;
                rep.push(
                    "STRICT_IND_LEFT_RIGHT_ATTR",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "ISO/IEC 29500-1 Strict requires w:start/w:end instead of {}",
                        legacy_side
                    ),
                );
            }
        }
    }

    if matches!(loc, "tblCellMar" | "tcMar" | "tblBorders" | "tcBorders") {
        for child in el.child_elements() {
            if matches!(child.local_name(), "left" | "right") {
                audit.directional_alias_violations += 1;
                rep.push(
                    "STRICT_TABLE_SIDE_LEFT_RIGHT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "ISO/IEC 29500-1 Strict requires <w:start>/<w:end> instead of <{}> inside <{}>",
                        child.qname, el.qname
                    ),
                );
            }
        }
    }

    for (ak, av) in &el.attrs {
        if matches!(av.as_str(), "on" | "off")
            && matches!(
                loc,
                "b" | "bCs"
                    | "i"
                    | "iCs"
                    | "strike"
                    | "dstrike"
                    | "caps"
                    | "smallCaps"
                    | "vanish"
                    | "keepNext"
                    | "keepLines"
                    | "pageBreakBefore"
                    | "widowControl"
                    | "cantSplit"
                    | "tblHeader"
                    | "noWrap"
            )
        {
            audit.legacy_boolean_violations += 1;
            rep.push(
                "STRICT_ON_OFF_BOOLEAN_ALIAS",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!(
                    "ISO/IEC 29500-1 Strict ST_OnOff requires true/false/1/0, found {}='{}' on <{}>",
                    ak, av, el.qname
                ),
            );
        }

        if matches!(loc, "tblW" | "tcW" | "tblInd")
            && (ak == "w:type" || ak == "type")
            && av == "pct"
        {
            if let Some(w_val) = el.attr("w:w").or_else(|| el.attr_by_local("w")) {
                if !w_val.ends_with('%') {
                    audit.unpct_suffixed_measure_violations += 1;
                    rep.push(
                        "STRICT_PCT_MISSING_PERCENT_SIGN",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "ISO/IEC 29500-1 Strict ST_MeasurementOrPercent requires '%' suffix on {}='{}'",
                            el.qname, w_val
                        ),
                    );
                }
            }
        }
    }
}
