use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

const VALID_CONNECTOR_PRESETS: &[&str] = &[
    "bentConnector2",
    "bentConnector3",
    "bentConnector4",
    "bentConnector5",
    "curvedConnector2",
    "curvedConnector3",
    "curvedConnector4",
    "curvedConnector5",
    "line",
    "straightConnector1",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectorRoutingAudit {
    pub connectors_inspected: usize,
    pub start_bindings_checked: usize,
    pub end_bindings_checked: usize,
    pub self_loop_connectors: usize,
    pub dangling_shape_bindings: usize,
}

pub fn validate_shape_connectors_and_routing(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> ConnectorRoutingAudit {
    let mut audit = ConnectorRoutingAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let known_ids = collect_part_drawing_shape_ids(&doc.root);
        walk_connectors_in_part(
            &doc.root,
            &known_ids,
            part_name,
            strict_mode,
            &mut audit,
            rep,
        );
    }

    audit
}

fn collect_part_drawing_shape_ids(root: &XmlElement) -> BTreeSet<u32> {
    let mut ids = BTreeSet::new();
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if matches!(el.local_name(), "cNvPr" | "docPr") {
            if let Some(id) = el.attr("id").and_then(|s| s.parse::<u32>().ok()) {
                ids.insert(id);
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
    ids
}

fn walk_connectors_in_part(
    root: &XmlElement,
    known_ids: &BTreeSet<u32>,
    part_name: &str,
    strict_mode: bool,
    audit: &mut ConnectorRoutingAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "cxnSp" {
            audit.connectors_inspected += 1;
            inspect_single_connector(el, known_ids, part_name, strict_mode, audit, rep);
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn inspect_single_connector(
    cxn_sp: &XmlElement,
    known_ids: &BTreeSet<u32>,
    part_name: &str,
    strict_mode: bool,
    audit: &mut ConnectorRoutingAudit,
    rep: &mut ValidationReport,
) {
    let mut start_target: Option<u32> = None;
    let mut end_target: Option<u32> = None;

    for c in cxn_sp.child_elements() {
        if c.local_name() == "nvCxnSpPr" {
            if let Some(cnv_cxn) = c.child_elements().find(|x| x.local_name() == "cNvCxnSpPr") {
                for bind in cnv_cxn.child_elements() {
                    match bind.local_name() {
                        "stCxn" => {
                            audit.start_bindings_checked += 1;
                            start_target = verify_cxn_endpoint(
                                bind,
                                known_ids,
                                part_name,
                                strict_mode,
                                audit,
                                rep,
                            );
                        }
                        "endCxn" => {
                            audit.end_bindings_checked += 1;
                            end_target = verify_cxn_endpoint(
                                bind,
                                known_ids,
                                part_name,
                                strict_mode,
                                audit,
                                rep,
                            );
                        }
                        _ => {}
                    }
                }
            }
        } else if c.local_name() == "spPr" {
            if let Some(pg) = c.child_elements().find(|x| x.local_name() == "prstGeom") {
                if let Some(prst) = pg.attr("prst") {
                    if VALID_CONNECTOR_PRESETS.binary_search(&prst).is_err() && strict_mode {
                        rep.push(
                            "DML_CXN_NON_CONNECTOR_PRESET",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "connector shape uses non-connector preset geometry '{}'",
                                prst
                            ),
                        );
                    }
                }
            }
        }
    }

    if let (Some(s), Some(e)) = (start_target, end_target) {
        if s == e {
            audit.self_loop_connectors += 1;
        }
    }
}

fn verify_cxn_endpoint(
    bind: &XmlElement,
    known_ids: &BTreeSet<u32>,
    part_name: &str,
    strict_mode: bool,
    audit: &mut ConnectorRoutingAudit,
    rep: &mut ValidationReport,
) -> Option<u32> {
    let target_id = match bind.attr("id").and_then(|s| s.parse::<u32>().ok()) {
        Some(id) => id,
        None => {
            rep.push(
                "DML_CXN_MISSING_TARGET_ID",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("<{}> missing unsigned integer id attribute", bind.qname),
            );
            return None;
        }
    };

    if bind
        .attr("idx")
        .and_then(|s| s.parse::<u32>().ok())
        .is_none()
    {
        rep.push(
            "DML_CXN_MISSING_SITE_IDX",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "<{}> missing unsigned integer connection-site idx",
                bind.qname
            ),
        );
    }

    if !known_ids.is_empty() && !known_ids.contains(&target_id) {
        audit.dangling_shape_bindings += 1;
        if strict_mode {
            rep.push(
                "DML_CXN_DANGLING_SHAPE_ID",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "<{}> targets nonexistent shape id={}",
                    bind.qname, target_id
                ),
            );
        }
    }
    Some(target_id)
}
