use crate::prop_constraints::is_valid_braced_guid;
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocPropsMetadataAudit {
    pub has_core_props: bool,
    pub has_app_props: bool,
    pub has_custom_props: bool,
    pub created_timestamp: Option<String>,
    pub modified_timestamp: Option<String>,
    pub revision_number: Option<u64>,
    pub custom_property_count: usize,
    pub heading_pairs_total_parts: Option<usize>,
    pub titles_of_parts_count: Option<usize>,
}

pub fn validate_docprops_metadata_parts(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> DocPropsMetadataAudit {
    let mut audit = DocPropsMetadataAudit::default();

    if let Some(core_bytes) = pkg.part_bytes("docProps/core.xml") {
        audit.has_core_props = true;
        match docx4_xml::parse_xml_bytes(core_bytes, xml_limits) {
            Ok(doc) => inspect_core_props(&doc.root, strict_mode, &mut audit, rep),
            Err(e) => {
                rep.push(
                    "DOCPROPS_CORE_XML_MALFORMED",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("docProps/core.xml".to_string()),
                    format!("malformed docProps/core.xml: {:?}", e),
                );
            }
        }
    }

    if let Some(app_bytes) = pkg.part_bytes("docProps/app.xml") {
        audit.has_app_props = true;
        match docx4_xml::parse_xml_bytes(app_bytes, xml_limits) {
            Ok(doc) => inspect_app_props(&doc.root, &mut audit, rep),
            Err(e) => {
                rep.push(
                    "DOCPROPS_APP_XML_MALFORMED",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("docProps/app.xml".to_string()),
                    format!("malformed docProps/app.xml: {:?}", e),
                );
            }
        }
    }

    if let Some(cust_bytes) = pkg.part_bytes("docProps/custom.xml") {
        audit.has_custom_props = true;
        match docx4_xml::parse_xml_bytes(cust_bytes, xml_limits) {
            Ok(doc) => inspect_custom_props(&doc.root, &mut audit, rep),
            Err(e) => {
                rep.push(
                    "DOCPROPS_CUSTOM_XML_MALFORMED",
                    WordConformanceTier::ContentLoss,
                    Some("docProps/custom.xml".to_string()),
                    format!("malformed docProps/custom.xml: {:?}", e),
                );
            }
        }
    }

    audit
}

fn inspect_core_props(
    root: &XmlElement,
    strict_mode: bool,
    audit: &mut DocPropsMetadataAudit,
    rep: &mut ValidationReport,
) {
    if root.local_name() != "coreProperties" {
        rep.push(
            "DOCPROPS_CORE_WRONG_ROOT",
            WordConformanceTier::EditRefusedCorrupt,
            Some("docProps/core.xml".to_string()),
            format!("expected cp:coreProperties root, found <{}>", root.qname),
        );
        return;
    }

    let mut created_epoch: Option<i64> = None;
    let mut modified_epoch: Option<i64> = None;

    for c in root.child_elements() {
        let txt = c.text_concat().trim().to_string();
        match c.local_name() {
            "created" | "modified" | "lastPrinted" => {
                if strict_mode
                    && matches!(c.local_name(), "created" | "modified")
                    && c.attr("xsi:type") != Some("dcterms:W3CDTF")
                {
                    rep.push(
                        "DOCPROPS_MISSING_W3CDTF_TYPE",
                        WordConformanceTier::Warning,
                        Some("docProps/core.xml".to_string()),
                        format!("<{}> missing xsi:type='dcterms:W3CDTF'", c.qname),
                    );
                }
                if !txt.is_empty() {
                    match parse_w3cdtf_approx_epoch(&txt) {
                        Some(ts) => {
                            if c.local_name() == "created" {
                                audit.created_timestamp = Some(txt);
                                created_epoch = Some(ts);
                            } else if c.local_name() == "modified" {
                                audit.modified_timestamp = Some(txt);
                                modified_epoch = Some(ts);
                            }
                        }
                        None => {
                            rep.push(
                                "DOCPROPS_INVALID_W3CDTF_TIMESTAMP",
                                WordConformanceTier::Warning,
                                Some("docProps/core.xml".to_string()),
                                format!(
                                    "<{}> contains invalid W3CDTF timestamp '{}'",
                                    c.qname, txt
                                ),
                            );
                        }
                    }
                }
            }
            "revision" if !txt.is_empty() => match txt.parse::<u64>() {
                Ok(rev) => audit.revision_number = Some(rev),
                Err(_) => {
                    rep.push(
                        "DOCPROPS_NON_INTEGER_REVISION",
                        WordConformanceTier::Warning,
                        Some("docProps/core.xml".to_string()),
                        format!("cp:revision '{}' is not a non-negative integer", txt),
                    );
                }
            },
            _ => {}
        }
    }

    if let (Some(cr), Some(mo)) = (created_epoch, modified_epoch) {
        if mo + 60 < cr && strict_mode {
            rep.push(
                "DOCPROPS_MODIFIED_PRECEDES_CREATED",
                WordConformanceTier::Warning,
                Some("docProps/core.xml".to_string()),
                "dcterms:modified timestamp precedes dcterms:created",
            );
        }
    }
}

pub fn parse_w3cdtf_approx_epoch(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 4 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    if !(1600..=9999).contains(&year) {
        return None;
    }
    if b.len() == 4 {
        return Some(year * 31_557_600);
    }
    if b.get(4) != Some(&b'-') {
        return None;
    }
    let month: i64 = s.get(5..7)?.parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    if b.len() == 7 {
        return Some(year * 31_557_600 + month * 2_629_800);
    }
    if b.get(7) != Some(&b'-') {
        return None;
    }
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let max_day = days_in_month(year, month);
    if day < 1 || day > max_day {
        return None;
    }
    let mut secs = (year * 365 + (year / 4) + month * 30 + day) * 86_400;
    if b.len() > 10 {
        if !matches!(b.get(10), Some(b'T') | Some(b't') | Some(b' ')) {
            return None;
        }
        let hour: i64 = s.get(11..13)?.parse().ok()?;
        if b.get(13) != Some(&b':') || !(0..=23).contains(&hour) {
            return None;
        }
        let minute: i64 = s.get(14..16)?.parse().ok()?;
        if !(0..=59).contains(&minute) {
            return None;
        }
        secs += hour * 3600 + minute * 60;
        if b.get(16) == Some(&b':') {
            let second: i64 = s.get(17..19)?.parse().ok()?;
            if !(0..=60).contains(&second) {
                return None;
            }
            secs += second;
        }
    }
    Some(secs)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if leap {
                29
            } else {
                28
            }
        }
        _ => 31,
    }
}

fn inspect_app_props(
    root: &XmlElement,
    audit: &mut DocPropsMetadataAudit,
    rep: &mut ValidationReport,
) {
    if root.local_name() != "Properties" {
        rep.push(
            "DOCPROPS_APP_WRONG_ROOT",
            WordConformanceTier::EditRefusedCorrupt,
            Some("docProps/app.xml".to_string()),
            format!("expected <Properties> root, found <{}>", root.qname),
        );
        return;
    }

    for c in root.child_elements() {
        let loc = c.local_name();
        let txt = c.text_concat().trim().to_string();
        match loc {
            "Pages"
            | "Words"
            | "Characters"
            | "CharactersWithSpaces"
            | "Lines"
            | "Paragraphs"
            | "TotalTime" => {
                if !txt.is_empty() && txt.parse::<i64>().map(|v| v < 0).unwrap_or(true) {
                    rep.push(
                        "DOCPROPS_APP_NEGATIVE_STAT",
                        WordConformanceTier::Warning,
                        Some("docProps/app.xml".to_string()),
                        format!("<{}> has invalid count '{}'", loc, txt),
                    );
                }
            }
            "DocSecurity" => {
                if !txt.is_empty() && txt.parse::<u32>().is_err() {
                    rep.push(
                        "DOCPROPS_APP_INVALID_DOCSECURITY",
                        WordConformanceTier::Warning,
                        Some("docProps/app.xml".to_string()),
                        format!("non-integer DocSecurity '{}'", txt),
                    );
                }
            }
            "HeadingPairs" => {
                if let Some(vec_el) = c.child_elements().find(|v| v.local_name() == "vector") {
                    audit.heading_pairs_total_parts = Some(sum_heading_pairs_vector(vec_el));
                }
            }
            "TitlesOfParts" => {
                if let Some(vec_el) = c.child_elements().find(|v| v.local_name() == "vector") {
                    if let Some(sz) = vec_el.attr("size").and_then(|s| s.parse::<usize>().ok()) {
                        audit.titles_of_parts_count = Some(sz);
                    }
                }
            }
            _ => {}
        }
    }

    if let (Some(hp_sum), Some(tp_cnt)) =
        (audit.heading_pairs_total_parts, audit.titles_of_parts_count)
    {
        if hp_sum > 0 && hp_sum != tp_cnt {
            rep.push(
                "DOCPROPS_HEADINGPAIRS_TITLES_MISMATCH",
                WordConformanceTier::Warning,
                Some("docProps/app.xml".to_string()),
                format!(
                    "HeadingPairs count sum {} != TitlesOfParts vector size {}",
                    hp_sum, tp_cnt
                ),
            );
        }
    }
}

fn sum_heading_pairs_vector(vec_el: &XmlElement) -> usize {
    let mut sum = 0usize;
    let mut stack = vec![vec_el];
    while let Some(el) = stack.pop() {
        if el.local_name() == "i4" {
            if let Ok(n) = el.text_concat().trim().parse::<usize>() {
                sum = sum.saturating_add(n);
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
    sum
}

fn inspect_custom_props(
    root: &XmlElement,
    audit: &mut DocPropsMetadataAudit,
    rep: &mut ValidationReport,
) {
    if root.local_name() != "Properties" {
        rep.push(
            "DOCPROPS_CUSTOM_WRONG_ROOT",
            WordConformanceTier::ContentLoss,
            Some("docProps/custom.xml".to_string()),
            format!(
                "expected <Properties> root in custom.xml, found <{}>",
                root.qname
            ),
        );
        return;
    }

    let mut seen_pids = BTreeSet::new();
    let mut seen_names = BTreeSet::new();

    for prop in root
        .child_elements()
        .filter(|c| c.local_name() == "property")
    {
        audit.custom_property_count += 1;

        match prop.attr("fmtid") {
            Some(g) if is_valid_braced_guid(g) => {}
            Some(g) => {
                rep.push(
                    "DOCPROPS_CUSTOM_INVALID_FMTID",
                    WordConformanceTier::ContentLoss,
                    Some("docProps/custom.xml".to_string()),
                    format!("custom property has invalid fmtid GUID '{}'", g),
                );
            }
            None => {
                rep.push(
                    "DOCPROPS_CUSTOM_MISSING_FMTID",
                    WordConformanceTier::ContentLoss,
                    Some("docProps/custom.xml".to_string()),
                    "custom <property> missing required fmtid attribute",
                );
            }
        }

        match prop.attr("pid").and_then(|s| s.parse::<i64>().ok()) {
            Some(pid) if pid >= 2 => {
                if !seen_pids.insert(pid) {
                    rep.push(
                        "DOCPROPS_CUSTOM_DUPLICATE_PID",
                        WordConformanceTier::ContentLoss,
                        Some("docProps/custom.xml".to_string()),
                        format!("duplicate custom property pid={}", pid),
                    );
                }
            }
            Some(pid) => {
                rep.push(
                    "DOCPROPS_CUSTOM_PID_BELOW_2",
                    WordConformanceTier::ContentLoss,
                    Some("docProps/custom.xml".to_string()),
                    format!(
                        "custom property pid={} violates ECMA-376 pid >= 2 rule",
                        pid
                    ),
                );
            }
            None => {
                rep.push(
                    "DOCPROPS_CUSTOM_MISSING_PID",
                    WordConformanceTier::ContentLoss,
                    Some("docProps/custom.xml".to_string()),
                    "custom <property> missing integer pid attribute",
                );
            }
        }

        if let Some(nm) = prop.attr("name") {
            let low = nm.to_ascii_lowercase();
            if !low.is_empty() && !seen_names.insert(low) {
                rep.push(
                    "DOCPROPS_CUSTOM_DUPLICATE_NAME",
                    WordConformanceTier::Warning,
                    Some("docProps/custom.xml".to_string()),
                    format!("duplicate case-insensitive custom property name '{}'", nm),
                );
            }
        }

        if prop.child_elements().count() != 1 {
            rep.push(
                "DOCPROPS_CUSTOM_VALUE_ARITY",
                WordConformanceTier::ContentLoss,
                Some("docProps/custom.xml".to_string()),
                "custom <property> must contain exactly 1 typed vt:* value element",
            );
        }
    }
}
