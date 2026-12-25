use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

const CLASSIC_PLOT_SERIES_CHARTS: &[&str] = &[
    "area3DChart",
    "areaChart",
    "bar3DChart",
    "barChart",
    "bubbleChart",
    "doughnutChart",
    "line3DChart",
    "lineChart",
    "ofPieChart",
    "pie3DChart",
    "pieChart",
    "radarChart",
    "scatterChart",
    "stockChart",
    "surface3DChart",
    "surfaceChart",
];

const AXIS_BEARING_PLOT_CHARTS: &[&str] = &[
    "area3DChart",
    "areaChart",
    "bar3DChart",
    "barChart",
    "bubbleChart",
    "line3DChart",
    "lineChart",
    "radarChart",
    "scatterChart",
    "stockChart",
    "surface3DChart",
    "surfaceChart",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChartDataFormulaAudit {
    pub chart_parts_audited: usize,
    pub plot_groups_audited: usize,
    pub series_audited: usize,
    pub sheet_formulas_checked: usize,
    pub cached_points_checked: usize,
    pub axes_defined: usize,
    pub external_workbook_links_checked: usize,
}

pub fn validate_chart_series_axes_and_formulas(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> ChartDataFormulaAudit {
    let mut audit = ChartDataFormulaAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/charts/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        audit.chart_parts_audited += 1;
        inspect_chart_part_deep(&doc.root, part_name, pkg, strict_mode, &mut audit, rep);
    }

    audit
}

fn inspect_chart_part_deep(
    root: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    strict_mode: bool,
    audit: &mut ChartDataFormulaAudit,
    rep: &mut ValidationReport,
) {
    if root.local_name() == "chartSpace" && root.prefix() == "cx" {
        inspect_chartex_series_and_data(root, part_name, audit, rep);
        return;
    }
    if root.local_name() != "chartSpace" {
        return;
    }

    for ext_data in root
        .child_elements()
        .filter(|c| c.local_name() == "externalData")
    {
        audit.external_workbook_links_checked += 1;
        verify_chart_external_data_rel(ext_data, part_name, pkg, rep);
    }

    let chart_el = match root.child_elements().find(|c| c.local_name() == "chart") {
        Some(c) => c,
        None => return,
    };
    let plot_area = match chart_el
        .child_elements()
        .find(|c| c.local_name() == "plotArea")
    {
        Some(pa) => pa,
        None => return,
    };

    let mut defined_axis_ids = BTreeSet::new();
    for ax in plot_area.child_elements() {
        if matches!(ax.local_name(), "catAx" | "valAx" | "dateAx" | "serAx") {
            audit.axes_defined += 1;
            if let Some(ax_id_el) = ax.child_elements().find(|c| c.local_name() == "axId") {
                if let Some(val) = ax_id_el
                    .attr("val")
                    .or_else(|| ax_id_el.attr_by_local("val"))
                {
                    match val.parse::<u32>() {
                        Ok(id) => {
                            if !defined_axis_ids.insert(id) {
                                rep.push(
                                    "CHART_DUPLICATE_AXIS_ID",
                                    WordConformanceTier::EditRefusedCorrupt,
                                    Some(part_name.to_string()),
                                    format!("duplicate axis c:axId val='{}' in plotArea", id),
                                );
                            }
                        }
                        Err(_) => {
                            rep.push(
                                "CHART_NON_UINT_AXIS_ID",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("non-integer axis c:axId val='{}'", val),
                            );
                        }
                    }
                }
            }
            inspect_axis_scaling_and_crosses(ax, part_name, rep);
        }
    }

    for pg in plot_area.child_elements() {
        let loc = pg.local_name();
        if CLASSIC_PLOT_SERIES_CHARTS.binary_search(&loc).is_ok() {
            audit.plot_groups_audited += 1;
            inspect_plot_group(
                pg,
                loc,
                &defined_axis_ids,
                part_name,
                strict_mode,
                audit,
                rep,
            );
        }
    }
}

fn verify_chart_external_data_rel(
    ext_data: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    rep: &mut ValidationReport,
) {
    let rid = match ext_data
        .attr("r:id")
        .or_else(|| ext_data.attr_by_local("id"))
    {
        Some(r) if !r.is_empty() => r,
        _ => return,
    };
    let rels_path = rels_path_for_part(part_name);
    let base_dir = base_dir_for_part(part_name);
    if let Some(rs) = pkg.rels.get(&rels_path) {
        if let Some(rel) = rs.by_id.get(&docx4_opc::RelId(rid.to_string())) {
            if !rel.is_external {
                if let Some(tp) = rs.resolve_target_for_id(&base_dir, rid) {
                    if !pkg.entries.contains_key(&tp) {
                        rep.push(
                            "CHART_DANGLING_EMBEDDED_WORKBOOK",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "c:externalData r:id='{}' targets missing workbook '{}'",
                                rid, tp
                            ),
                        );
                    }
                }
            }
        }
    }
}

fn inspect_axis_scaling_and_crosses(ax: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(sc) = ax.child_elements().find(|c| c.local_name() == "scaling") {
        let mut min_v: Option<f64> = None;
        let mut max_v: Option<f64> = None;
        let mut log_base: Option<f64> = None;
        for c in sc.child_elements() {
            match c.local_name() {
                "min" => min_v = c.attr("val").and_then(|s| s.parse::<f64>().ok()),
                "max" => max_v = c.attr("val").and_then(|s| s.parse::<f64>().ok()),
                "logBase" => log_base = c.attr("val").and_then(|s| s.parse::<f64>().ok()),
                "orientation" => {
                    if let Some(o) = c.attr("val") {
                        if !matches!(o, "maxMin" | "minMax") {
                            rep.push(
                                "CHART_INVALID_AXIS_ORIENTATION",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("invalid c:orientation val='{}'", o),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        if let (Some(mn), Some(mx)) = (min_v, max_v) {
            if mn >= mx {
                rep.push(
                    "CHART_AXIS_MIN_GTE_MAX",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("axis scaling c:min ({}) >= c:max ({})", mn, mx),
                );
            }
        }
        if let Some(lb) = log_base {
            if !(2.0..=1000.0).contains(&lb) {
                rep.push(
                    "CHART_AXIS_LOGBASE_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("axis c:logBase val={} outside [2..1000]", lb),
                );
            }
        }
    }
}

fn inspect_plot_group(
    pg: &XmlElement,
    chart_kind: &str,
    defined_axis_ids: &BTreeSet<u32>,
    part_name: &str,
    strict_mode: bool,
    audit: &mut ChartDataFormulaAudit,
    rep: &mut ValidationReport,
) {
    let requires_axes = AXIS_BEARING_PLOT_CHARTS.binary_search(&chart_kind).is_ok();
    let mut ref_axes = Vec::new();
    let mut seen_ser_idx = BTreeSet::new();

    for c in pg.child_elements() {
        match c.local_name() {
            "axId" => {
                if let Some(v) = c.attr("val").and_then(|s| s.parse::<u32>().ok()) {
                    ref_axes.push(v);
                    if !defined_axis_ids.contains(&v) {
                        rep.push(
                            "CHART_PLOT_DANGLING_AXID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("{} references undefined c:axId val='{}'", chart_kind, v),
                        );
                    }
                }
            }
            "ser" => {
                audit.series_audited += 1;
                inspect_single_series(c, part_name, &mut seen_ser_idx, strict_mode, audit, rep);
            }
            "gapWidth" => {
                if let Some(raw) = c.attr("val") {
                    let trimmed = raw.strip_suffix('%').unwrap_or(raw);
                    if let Ok(gw) = trimmed.parse::<i64>() {
                        if !(0..=500).contains(&gw) {
                            rep.push(
                                "CHART_GAPWIDTH_OUT_OF_RANGE",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("c:gapWidth val='{}' outside [0..500]%", raw),
                            );
                        }
                    }
                }
            }
            "overlap" => {
                if let Some(raw) = c.attr("val") {
                    let trimmed = raw.strip_suffix('%').unwrap_or(raw);
                    if let Ok(ov) = trimmed.parse::<i64>() {
                        if !(-100..=100).contains(&ov) {
                            rep.push(
                                "CHART_OVERLAP_OUT_OF_RANGE",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("c:overlap val='{}' outside [-100..100]%", raw),
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if requires_axes && ref_axes.len() < 2 {
        rep.push(
            "CHART_MISSING_PLOT_AXIDS",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "{} requires at least 2 <c:axId> bindings, found {}",
                chart_kind,
                ref_axes.len()
            ),
        );
    }
}

fn inspect_single_series(
    ser: &XmlElement,
    part_name: &str,
    seen_ser_idx: &mut BTreeSet<u32>,
    strict_mode: bool,
    audit: &mut ChartDataFormulaAudit,
    rep: &mut ValidationReport,
) {
    if let Some(idx_el) = ser.child_elements().find(|c| c.local_name() == "idx") {
        if let Some(idx_val) = idx_el.attr("val").and_then(|s| s.parse::<u32>().ok()) {
            if !seen_ser_idx.insert(idx_val) && strict_mode {
                rep.push(
                    "CHART_DUPLICATE_SERIES_IDX",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("duplicate c:ser c:idx val='{}' within plot group", idx_val),
                );
            }
        }
    }

    for dim in ser.child_elements() {
        if matches!(
            dim.local_name(),
            "cat" | "val" | "xVal" | "yVal" | "bubbleSize" | "tx"
        ) {
            inspect_chart_data_source_tree(dim, part_name, audit, rep);
        }
    }
}

fn inspect_chart_data_source_tree(
    dim: &XmlElement,
    part_name: &str,
    audit: &mut ChartDataFormulaAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![dim];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "f" => {
                audit.sheet_formulas_checked += 1;
                let ftxt = el.text_concat();
                let trimmed = ftxt.trim();
                if !trimmed.is_empty() && !is_plausible_chart_sheet_formula(trimmed) {
                    rep.push(
                        "CHART_MALFORMED_SHEET_FORMULA",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!("malformed chart range formula <c:f>{}</c:f>", trimmed),
                    );
                }
            }
            "numCache" | "numLit" => {
                inspect_point_cache(el, true, part_name, audit, rep);
            }
            "strCache" | "strLit" => {
                inspect_point_cache(el, false, part_name, audit, rep);
            }
            _ => {}
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

pub fn is_plausible_chart_sheet_formula(formula: &str) -> bool {
    if formula.starts_with('{') && formula.ends_with('}') {
        return true;
    }
    if let Some((_, rhs)) = formula.rsplit_once('!') {
        !rhs.trim().is_empty()
    } else {
        !formula.contains('\0')
    }
}

fn inspect_point_cache(
    cache_el: &XmlElement,
    numeric: bool,
    part_name: &str,
    audit: &mut ChartDataFormulaAudit,
    rep: &mut ValidationReport,
) {
    let declared_count = cache_el
        .child_elements()
        .find(|c| c.local_name() == "ptCount")
        .and_then(|c| c.attr("val"))
        .and_then(|s| s.parse::<u32>().ok());

    for pt in cache_el.child_elements().filter(|c| c.local_name() == "pt") {
        audit.cached_points_checked += 1;
        match pt.attr("idx").and_then(|s| s.parse::<u32>().ok()) {
            Some(idx) => {
                if let Some(cnt) = declared_count {
                    if cnt > 0 && idx >= cnt {
                        rep.push(
                            "CHART_PT_IDX_EXCEEDS_PTCOUNT",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("c:pt idx={} >= declared c:ptCount val={}", idx, cnt),
                        );
                    }
                }
            }
            None => {
                rep.push(
                    "CHART_PT_MISSING_UINT_IDX",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    "<c:pt> missing unsigned integer idx attribute",
                );
            }
        }

        if numeric {
            if let Some(v_el) = pt.child_elements().find(|c| c.local_name() == "v") {
                let raw = v_el.text_concat();
                let t = raw.trim();
                if !t.is_empty() && !t.starts_with('#') {
                    match t.parse::<f64>() {
                        Ok(num) if num.is_finite() => {}
                        _ => {
                            rep.push(
                                "CHART_NUMCACHE_NON_FINITE_VALUE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("non-finite numeric cache value '{}'", t),
                            );
                        }
                    }
                }
            }
        }
    }
}

fn inspect_chartex_series_and_data(
    root: &XmlElement,
    part_name: &str,
    audit: &mut ChartDataFormulaAudit,
    rep: &mut ValidationReport,
) {
    let mut defined_data_ids = BTreeSet::new();
    if let Some(chart_data) = root
        .child_elements()
        .find(|c| c.local_name() == "chartData")
    {
        for d in chart_data
            .child_elements()
            .filter(|c| c.local_name() == "data")
        {
            if let Some(id) = d.attr("id").and_then(|s| s.parse::<u32>().ok()) {
                defined_data_ids.insert(id);
            }
        }
    }

    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "series" {
            audit.series_audited += 1;
            if let Some(did_el) = el.child_elements().find(|c| c.local_name() == "dataId") {
                if let Some(did) = did_el.attr("val").and_then(|s| s.parse::<u32>().ok()) {
                    if !defined_data_ids.is_empty() && !defined_data_ids.contains(&did) {
                        rep.push(
                            "CHARTEX_SERIES_DANGLING_DATAID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("cx:series references undefined cx:data id={}", did),
                        );
                    }
                }
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}
