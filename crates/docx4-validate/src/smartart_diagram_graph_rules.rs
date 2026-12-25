use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

const VALID_DGM_POINT_TYPES: &[&str] = &["asst", "doc", "node", "parTrans", "pres", "sibTrans"];

const VALID_DGM_CONNECTION_TYPES: &[&str] =
    &["parOf", "presOf", "presParOf", "unknownRelationship"];

const VALID_DGM_ALGORITHMS: &[&str] = &[
    "animLvl",
    "animOne",
    "ar",
    "bend",
    "COMPOSITE",
    "chMax",
    "chPref",
    "conn",
    "contDir",
    "cycle",
    "hierChild",
    "hierRoot",
    "lin",
    "off",
    "pyra",
    "snake",
    "sp",
    "tx",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SmartArtDiagramGraphAudit {
    pub data_models_checked: usize,
    pub layout_defs_checked: usize,
    pub color_defs_checked: usize,
    pub style_defs_checked: usize,
    pub total_points_checked: usize,
    pub total_connections_checked: usize,
    pub cyclic_parent_chains_detected: usize,
}

pub fn validate_smartart_diagram_graphs(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> SmartArtDiagramGraphAudit {
    let mut audit = SmartArtDiagramGraphAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/diagrams/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        match doc.root.local_name() {
            "dataModel" => {
                audit.data_models_checked += 1;
                inspect_dgm_data_model(&doc.root, part_name, strict_mode, &mut audit, rep);
            }
            "layoutDef" => {
                audit.layout_defs_checked += 1;
                inspect_dgm_layout_def(&doc.root, part_name, rep);
            }
            "colorsDef" => {
                audit.color_defs_checked += 1;
                inspect_dgm_colors_def(&doc.root, part_name, rep);
            }
            "styleDef" => {
                audit.style_defs_checked += 1;
                inspect_dgm_style_def(&doc.root, part_name, rep);
            }
            _ => {}
        }
    }

    audit
}

fn inspect_dgm_data_model(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut SmartArtDiagramGraphAudit,
    rep: &mut ValidationReport,
) {
    let mut points_by_id: BTreeMap<String, String> = BTreeMap::new();
    let mut doc_root_points = 0usize;

    if let Some(pt_lst) = root.child_elements().find(|c| c.local_name() == "ptLst") {
        for pt in pt_lst.child_elements().filter(|c| c.local_name() == "pt") {
            audit.total_points_checked += 1;
            let model_id = match pt.attr("modelId").or_else(|| pt.attr_by_local("modelId")) {
                Some(id) if !id.is_empty() => id.to_string(),
                _ => {
                    rep.push(
                        "SMARTART_PT_MISSING_MODELID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<dgm:pt> missing required non-empty modelId",
                    );
                    continue;
                }
            };
            let pt_type = pt
                .attr("type")
                .or_else(|| pt.attr_by_local("type"))
                .unwrap_or("node")
                .to_string();

            if VALID_DGM_POINT_TYPES
                .binary_search(&pt_type.as_str())
                .is_err()
            {
                rep.push(
                    "SMARTART_INVALID_PT_TYPE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid dgm:pt type='{}'", pt_type),
                );
            }
            if pt_type == "doc" {
                doc_root_points += 1;
            }
            if points_by_id.insert(model_id.clone(), pt_type).is_some() {
                rep.push(
                    "SMARTART_DUPLICATE_PT_MODELID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("duplicate dgm:pt modelId='{}'", model_id),
                );
            }
        }
    }

    if doc_root_points == 0 && !points_by_id.is_empty() && strict_mode {
        rep.push(
            "SMARTART_MISSING_DOC_ROOT_POINT",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "dgm:ptLst has no root point with type='doc'",
        );
    }

    let mut seen_cxn_ids = BTreeSet::new();
    let mut parent_of_child: BTreeMap<String, String> = BTreeMap::new();

    if let Some(cxn_lst) = root.child_elements().find(|c| c.local_name() == "cxnLst") {
        for cxn in cxn_lst.child_elements().filter(|c| c.local_name() == "cxn") {
            audit.total_connections_checked += 1;
            if let Some(cid) = cxn.attr("modelId").or_else(|| cxn.attr_by_local("modelId")) {
                if !seen_cxn_ids.insert(cid.to_string()) {
                    rep.push(
                        "SMARTART_DUPLICATE_CXN_MODELID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("duplicate dgm:cxn modelId='{}'", cid),
                    );
                }
            }

            let ctype = cxn
                .attr("type")
                .or_else(|| cxn.attr_by_local("type"))
                .unwrap_or("parOf");
            if VALID_DGM_CONNECTION_TYPES.binary_search(&ctype).is_err() {
                rep.push(
                    "SMARTART_INVALID_CXN_TYPE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid dgm:cxn type='{}'", ctype),
                );
            }

            let src_id = cxn
                .attr("srcId")
                .or_else(|| cxn.attr_by_local("srcId"))
                .unwrap_or("");
            let dest_id = cxn
                .attr("destId")
                .or_else(|| cxn.attr_by_local("destId"))
                .unwrap_or("");

            if !points_by_id.contains_key(src_id) || !points_by_id.contains_key(dest_id) {
                rep.push(
                    "SMARTART_CXN_DANGLING_ENDPOINT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "dgm:cxn references missing endpoint srcId='{}' or destId='{}'",
                        src_id, dest_id
                    ),
                );
                continue;
            }

            if ctype == "parOf" {
                if src_id == dest_id {
                    audit.cyclic_parent_chains_detected += 1;
                    rep.push(
                        "SMARTART_SELF_PARENT_LOOP",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("dgm:cxn parOf self-loop on modelId='{}'", src_id),
                    );
                } else {
                    parent_of_child.insert(dest_id.to_string(), src_id.to_string());
                }
            }
        }
    }

    for node_id in parent_of_child.keys() {
        let mut visited = BTreeSet::new();
        let mut cur = node_id.as_str();
        while let Some(par) = parent_of_child.get(cur) {
            if !visited.insert(cur) {
                audit.cyclic_parent_chains_detected += 1;
                rep.push(
                    "SMARTART_PAROF_CYCLE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("cyclic dgm:cxn parOf hierarchy involving '{}'", node_id),
                );
                break;
            }
            cur = par.as_str();
        }
    }
}

fn inspect_dgm_layout_def(root: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let has_layout_node = root
        .child_elements()
        .any(|c| c.local_name() == "layoutNode");
    if !has_layout_node {
        rep.push(
            "SMARTART_LAYOUT_MISSING_ROOT_NODE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<dgm:layoutDef> missing required <dgm:layoutNode>",
        );
    }

    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "alg" {
            if let Some(t) = el.attr("type").or_else(|| el.attr_by_local("type")) {
                if VALID_DGM_ALGORITHMS
                    .iter()
                    .all(|a| !a.eq_ignore_ascii_case(t))
                {
                    rep.push(
                        "SMARTART_UNKNOWN_LAYOUT_ALGORITHM",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("unknown SmartArt layout algorithm dgm:alg type='{}'", t),
                    );
                }
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn inspect_dgm_colors_def(root: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let style_lbls = root
        .child_elements()
        .filter(|c| c.local_name() == "styleLbl")
        .count();
    if style_lbls == 0 {
        rep.push(
            "SMARTART_COLORS_NO_STYLELBL",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<dgm:colorsDef> defines zero <dgm:styleLbl> entries",
        );
    }
}

fn inspect_dgm_style_def(root: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let style_lbls = root
        .child_elements()
        .filter(|c| c.local_name() == "styleLbl")
        .count();
    if style_lbls == 0 {
        rep.push(
            "SMARTART_STYLE_NO_STYLELBL",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<dgm:styleDef> defines zero <dgm:styleLbl> entries",
        );
    }
}
