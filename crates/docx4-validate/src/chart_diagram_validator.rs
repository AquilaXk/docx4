use std::collections::BTreeSet;

use docx4_opc::{
    rel_uri_graph::{rels_path_for_owner_part, resolve_opc_relative_target},
    OpcPackage,
};
use docx4_xml::{parse_xml_bytes, XmlElement, XmlLimits};

use crate::{ValidationReport, WordConformanceTier};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChartDiagramAuditSummary {
    pub classic_charts_checked: usize,
    pub extended_charts_checked: usize,
    pub smartart_models_checked: usize,
    pub total_series_checked: usize,
}

pub(crate) fn validate_package_charts_and_diagrams(
    pkg: &OpcPackage,
    limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> ChartDiagramAuditSummary {
    let mut summary = ChartDiagramAuditSummary::default();

    for (part_name, payload) in &pkg.entries {
        if part_name.starts_with("word/charts/") && part_name.ends_with(".xml") {
            let doc = match parse_xml_bytes(payload.bytes(), limits) {
                Ok(d) => d,
                Err(e) => {
                    rep.push(
                        "CHART_XML_MALFORMED",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.clone()),
                        format!("malformed chart XML: {:?}", e),
                    );
                    continue;
                }
            };
            let root_loc = doc.root.local_name();
            if doc.root.prefix() == "cx" || part_name.contains("chartEx") {
                summary.extended_charts_checked += 1;
                validate_chartex_2016_root(part_name, &doc.root, &mut summary, rep);
            } else if root_loc == "chartSpace" {
                summary.classic_charts_checked += 1;
                validate_classic_chart_space(pkg, part_name, &doc.root, &mut summary, rep);
            }
        } else if part_name.starts_with("word/diagrams/data") && part_name.ends_with(".xml") {
            let doc = match parse_xml_bytes(payload.bytes(), limits) {
                Ok(d) => d,
                Err(e) => {
                    rep.push(
                        "SMARTART_DATA_XML_MALFORMED",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.clone()),
                        format!("malformed diagram dataModel XML: {:?}", e),
                    );
                    continue;
                }
            };
            if doc.root.local_name() == "dataModel" {
                summary.smartart_models_checked += 1;
                validate_smartart_data_model(part_name, &doc.root, rep);
            }
        }
    }

    summary
}

fn validate_classic_chart_space(
    pkg: &OpcPackage,
    part_name: &str,
    root: &XmlElement,
    summary: &mut ChartDiagramAuditSummary,
    rep: &mut ValidationReport,
) {
    if let Some(ext_data) = root
        .child_elements()
        .find(|c| c.local_name() == "externalData")
    {
        if let Some(rid) = ext_data
            .attr("r:id")
            .or_else(|| ext_data.attr_by_local("id"))
        {
            let rels_path = rels_path_for_owner_part(part_name);
            let exists = pkg
                .rels
                .get(&rels_path)
                .and_then(|s| s.by_id.get(&docx4_opc::RelId(rid.to_string())))
                .map(|r| {
                    if r.is_external {
                        true
                    } else {
                        resolve_opc_relative_target(part_name, &r.target)
                            .map(|tp| pkg.entries.contains_key(&tp))
                            .unwrap_or(false)
                    }
                })
                .unwrap_or(false);
            if !exists {
                rep.push(
                    "CHART_DANGLING_EXTERNAL_DATA",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "c:externalData r:id='{}' does not resolve to an embedded workbook",
                        rid
                    ),
                );
            }
        }
    }

    let chart_el = match root.child_elements().find(|c| c.local_name() == "chart") {
        Some(c) => c,
        None => {
            rep.push(
                "CHART_MISSING_CHART_CHILD",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<c:chartSpace> lacks required <c:chart> child",
            );
            return;
        }
    };

    let plot_area = match chart_el
        .child_elements()
        .find(|c| c.local_name() == "plotArea")
    {
        Some(p) => p,
        None => {
            rep.push(
                "CHART_MISSING_PLOT_AREA",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<c:chart> lacks required <c:plotArea> child",
            );
            return;
        }
    };

    let mut declared_axis_ids = BTreeSet::new();
    let mut cross_axis_refs = Vec::new();
    let mut chart_axis_refs = Vec::new();
    let mut plot_series_groups = 0usize;

    for child in plot_area.child_elements() {
        let loc = child.local_name();
        if matches!(loc, "catAx" | "valAx" | "dateAx" | "serAx") {
            if let Some(ax_id) = find_val_child(child, "axId") {
                if !declared_axis_ids.insert(ax_id.clone()) {
                    rep.push(
                        "CHART_DUPLICATE_AXIS_ID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("duplicate chart axis c:axId '{}'", ax_id),
                    );
                }
            } else {
                rep.push(
                    "CHART_AXIS_MISSING_ID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("<c:{}> missing required <c:axId>", loc),
                );
            }
            if let Some(cross_id) = find_val_child(child, "crossAx") {
                cross_axis_refs.push((loc.to_string(), cross_id));
            }
        } else if loc.ends_with("Chart") {
            plot_series_groups += 1;
            for sub in child.child_elements() {
                if sub.local_name() == "axId" {
                    if let Some(v) = sub.attr("val").or_else(|| sub.attr_by_local("val")) {
                        chart_axis_refs.push((loc.to_string(), v.to_string()));
                    }
                } else if sub.local_name() == "ser" {
                    summary.total_series_checked += 1;
                    validate_chart_series_cache(part_name, sub, rep);
                }
            }
        }
    }

    if plot_series_groups == 0 {
        rep.push(
            "CHART_EMPTY_PLOT_AREA",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<c:plotArea> contains no *Chart series groups",
        );
    }

    for (ax_kind, cross_id) in cross_axis_refs {
        if !declared_axis_ids.contains(&cross_id) {
            rep.push(
                "CHART_DANGLING_CROSS_AXIS",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!(
                    "<c:{}> references undeclared crossAx '{}'",
                    ax_kind, cross_id
                ),
            );
        }
    }

    for (chart_kind, ref_ax) in chart_axis_refs {
        if !declared_axis_ids.contains(&ref_ax) {
            rep.push(
                "CHART_SERIES_UNDECLARED_AXIS",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("<c:{}> references undeclared axis '{}'", chart_kind, ref_ax),
            );
        }
    }
}

fn validate_chart_series_cache(part_name: &str, ser_el: &XmlElement, rep: &mut ValidationReport) {
    for dim_tag in ["cat", "val", "xVal", "yVal", "bubbleSize"] {
        let dim_el = match ser_el.child_elements().find(|c| c.local_name() == dim_tag) {
            Some(dim_el) => dim_el,
            _ => {
                continue;
            }
        };
        for ref_el in dim_el.child_elements() {
            for cache_el in ref_el.child_elements() {
                let cloc = cache_el.local_name();
                if cloc != "numCache" && cloc != "strCache" {
                    continue;
                }
                let declared_cnt =
                    find_val_child(cache_el, "ptCount").and_then(|s| s.parse::<usize>().ok());
                for pt in cache_el.child_elements().filter(|c| c.local_name() == "pt") {
                    if let Some(idx_str) = pt.attr("idx").or_else(|| pt.attr_by_local("idx")) {
                        if let Ok(idx_val) = idx_str.parse::<usize>() {
                            if let Some(max_cnt) = declared_cnt {
                                if idx_val >= max_cnt {
                                    rep.push(
                                        "CHART_CACHE_IDX_OUT_OF_RANGE",
                                        WordConformanceTier::Warning,
                                        Some(part_name.to_string()),
                                        format!(
                                            "c:pt idx={} exceeds declared c:ptCount={}",
                                            idx_val, max_cnt
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    if cloc == "numCache" {
                        if let Some(v_el) = pt.child_elements().find(|c| c.local_name() == "v") {
                            let v_txt = v_el.deep_text_concat();
                            let trimmed = v_txt.trim();
                            if !trimmed.is_empty()
                                && trimmed != "#N/A"
                                && trimmed.parse::<f64>().is_err()
                            {
                                rep.push(
                                    "CHART_NUMCACHE_NON_NUMERIC",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!("c:numCache point value '{}' is not numeric", trimmed),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

fn validate_chartex_2016_root(
    part_name: &str,
    root: &XmlElement,
    summary: &mut ChartDiagramAuditSummary,
    rep: &mut ValidationReport,
) {
    let mut data_ids = BTreeSet::new();
    if let Some(chart_data) = root
        .child_elements()
        .find(|c| c.local_name() == "chartData")
    {
        for data_el in chart_data
            .child_elements()
            .filter(|c| c.local_name() == "data")
        {
            if let Some(id) = data_el.attr("id").or_else(|| data_el.attr_by_local("id")) {
                if !data_ids.insert(id.to_string()) {
                    rep.push(
                        "CHARTEX_DUP_DATA_ID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("duplicate cx:data @id='{}'", id),
                    );
                }
            }
        }
    }

    let chart_el = match root.child_elements().find(|c| c.local_name() == "chart") {
        Some(chart_el) => chart_el,
        _ => {
            rep.push(
                "CHARTEX_MISSING_CHART",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<cx:chartSpace> missing <cx:chart>",
            );
            return;
        }
    };

    if let Some(pa) = chart_el
        .child_elements()
        .find(|c| c.local_name() == "plotArea")
    {
        if let Some(reg) = pa
            .child_elements()
            .find(|c| c.local_name() == "plotAreaRegion")
        {
            for ser in reg.child_elements().filter(|c| c.local_name() == "series") {
                summary.total_series_checked += 1;
                if let Some(layout_id) = ser
                    .attr("layoutId")
                    .or_else(|| ser.attr_by_local("layoutId"))
                {
                    let known = matches!(
                        layout_id,
                        "waterfall"
                            | "funnel"
                            | "boxWhisker"
                            | "treemap"
                            | "sunburst"
                            | "paretoLine"
                            | "clusteredColumn"
                            | "regionMap"
                    );
                    if !known {
                        rep.push(
                            "CHARTEX_UNKNOWN_LAYOUT_ID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("unrecognized cx:series @layoutId='{}'", layout_id),
                        );
                    }
                }
                if let Some(did) = ser.attr("dataId").or_else(|| ser.attr_by_local("dataId")) {
                    if !data_ids.is_empty() && !data_ids.contains(did) {
                        rep.push(
                            "CHARTEX_DANGLING_DATA_ID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("cx:series references missing cx:data @id='{}'", did),
                        );
                    }
                }
            }
        }
    }
}

fn validate_smartart_data_model(part_name: &str, root: &XmlElement, rep: &mut ValidationReport) {
    let mut pt_ids = BTreeSet::new();
    if let Some(pt_lst) = root.child_elements().find(|c| c.local_name() == "ptLst") {
        for pt in pt_lst.child_elements().filter(|c| c.local_name() == "pt") {
            if let Some(mid) = pt.attr("modelId").or_else(|| pt.attr_by_local("modelId")) {
                if !pt_ids.insert(mid.to_string()) {
                    rep.push(
                        "SMARTART_DUP_POINT_MODEL_ID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("duplicate dgm:pt @modelId='{}'", mid),
                    );
                }
            }
        }
    }

    if let Some(cxn_lst) = root.child_elements().find(|c| c.local_name() == "cxnLst") {
        let mut cxn_ids = BTreeSet::new();
        for cxn in cxn_lst.child_elements().filter(|c| c.local_name() == "cxn") {
            if let Some(mid) = cxn.attr("modelId").or_else(|| cxn.attr_by_local("modelId")) {
                if !cxn_ids.insert(mid.to_string()) {
                    rep.push(
                        "SMARTART_DUP_CXN_MODEL_ID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("duplicate dgm:cxn @modelId='{}'", mid),
                    );
                }
            }
            for endpoint_attr in ["srcId", "destId"] {
                if let Some(target_id) = cxn.attr_by_local(endpoint_attr) {
                    if target_id != "0" && !pt_ids.contains(target_id) {
                        rep.push(
                            "SMARTART_DANGLING_CXN_ENDPOINT",
                            WordConformanceTier::ContentLoss,
                            Some(part_name.to_string()),
                            format!(
                                "dgm:cxn @{}='{}' does not match any dgm:pt @modelId",
                                endpoint_attr, target_id
                            ),
                        );
                    }
                }
            }
        }
    }
}

fn find_val_child(parent: &XmlElement, child_local: &str) -> Option<String> {
    parent
        .child_elements()
        .find(|c| c.local_name() == child_local)
        .and_then(|c| c.attr("val").or_else(|| c.attr_by_local("val")))
        .map(str::to_string)
}
