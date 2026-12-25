// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 ChartML (`c:chartSpace`) and ChartEx (`cx:chartSpace`) XML parser.

use crate::*;
use docx4_units::HalfPt;
use docx4_xml::{XmlElement, XmlError, XmlLimits};

pub fn parse_chart_space_xml(
    bytes: &[u8],
    limits: &XmlLimits,
) -> Result<ChartSpaceModel, XmlError> {
    let xdoc = parse_xml_bytes(bytes, limits)?;
    parse_chart_space_element(&xdoc.root)
}

/// Alias for `parse_chart_space_xml` parsing raw ChartML or ChartEx XML bytes.
pub fn parse_chart_xml(bytes: &[u8], limits: &XmlLimits) -> Result<ChartSpaceModel, XmlError> {
    parse_chart_space_xml(bytes, limits)
}

pub fn parse_chart_space_element(root: &XmlElement) -> Result<ChartSpaceModel, XmlError> {
    if root.qname.starts_with("cx:") || root.child_elements().any(|c| c.local_name() == "chartData")
    {
        return parse_chartex_space_element(root);
    }
    let chart_el = if root.local_name() == "chart" {
        root
    } else {
        root.child_elements()
            .find(|c| c.local_name() == "chart")
            .unwrap_or(root)
    };

    let mut title = None;
    let mut has_title_el = false;
    let mut title_size_hps = None;
    let mut title_bold = None;
    let mut title_color_hex = None;
    let mut auto_title_deleted = true;
    let mut legend_pos = LegendPos::None;
    let mut plot_kind = ChartPlotKind::ColumnClustered;
    let mut show_major_gridlines = true;
    let mut gap_width_pct = 150u16;
    let mut first_slice_deg = 0.0f64;
    let mut val_min_override = None;
    let mut val_max_override = None;
    let mut val_major_unit_override = None;
    let mut series = Vec::new();
    let mut axes: Vec<AxisConfig> = Vec::new();
    let mut radar_style = RadarStyle::Standard;
    let mut bubble_scale_pct = 100u16;
    let mut show_leader_lines = false;
    let mut plot_element_count = 0usize;
    let mut first_ax_ids: Vec<u32> = Vec::new();

    for c in chart_el.child_elements() {
        match c.local_name() {
            "autoTitleDeleted" => {
                auto_title_deleted = c
                    .attr("val")
                    .map(|v| v != "0" && v != "false")
                    .unwrap_or(true);
            }
            "title" => {
                has_title_el = true;
                let txt = extract_chart_tx_string(c);
                if !txt.trim().is_empty() {
                    title = Some(txt.trim().to_string());
                }
                let (sz, bold, col) = extract_chart_title_style(c);
                if sz.is_some() {
                    title_size_hps = sz;
                }
                if bold.is_some() {
                    title_bold = bold;
                }
                if col.is_some() {
                    title_color_hex = col;
                }
            }
            "legend" => {
                legend_pos = LegendPos::Right;
                for lc in c.child_elements() {
                    if lc.local_name() == "legendPos" {
                        legend_pos = match lc.attr("val").unwrap_or("r") {
                            "b" => LegendPos::Bottom,
                            "t" | "tr" => LegendPos::Top,
                            "l" => LegendPos::Left,
                            _ => LegendPos::Right,
                        };
                    }
                }
            }
            "plotArea" => {
                let mut found_grid = false;
                let mut saw_val_ax = false;
                for pc in c.child_elements() {
                    let prev_ser_len = series.len();
                    let cur_ax_ids = extract_plot_ax_ids(pc);
                    let mut parsed_plot_kind: Option<ChartPlotKind> = None;
                    match pc.local_name() {
                        "barChart" | "bar3DChart" => {
                            let mut is_horiz = false;
                            let mut grouping = "clustered";
                            let (dl_val, dl_pct, dl_lead) = extract_dlbls_flags_ext(pc);
                            show_leader_lines |= dl_lead;
                            for bc in pc.child_elements() {
                                match bc.local_name() {
                                    "barDir" => is_horiz = bc.attr("val") == Some("bar"),
                                    "grouping" => grouping = bc.attr("val").unwrap_or("clustered"),
                                    "gapWidth" => {
                                        if let Some(gw) =
                                            bc.attr("val").and_then(|v| v.parse::<u16>().ok())
                                        {
                                            gap_width_pct = gw.clamp(10, 500);
                                        }
                                    }
                                    "ser" => {
                                        let mut s = parse_chart_series(bc, false);
                                        s.show_data_labels_val |= dl_val;
                                        s.show_data_labels_pct |= dl_pct;
                                        series.push(s);
                                    }
                                    _ => {}
                                }
                            }
                            let pk = if is_horiz {
                                if grouping == "stacked" || grouping == "percentStacked" {
                                    ChartPlotKind::BarStacked
                                } else {
                                    ChartPlotKind::BarClustered
                                }
                            } else {
                                match grouping {
                                    "stacked" => ChartPlotKind::ColumnStacked,
                                    "percentStacked" => ChartPlotKind::ColumnPercentStacked,
                                    _ => ChartPlotKind::ColumnClustered,
                                }
                            };
                            parsed_plot_kind = Some(pk);
                        }
                        "lineChart" | "line3DChart" => {
                            let (dl_val, dl_pct, dl_lead) = extract_dlbls_flags_ext(pc);
                            show_leader_lines |= dl_lead;
                            for lc in pc.child_elements() {
                                if lc.local_name() == "ser" {
                                    let mut s = parse_chart_series(lc, true);
                                    s.show_data_labels_val |= dl_val;
                                    s.show_data_labels_pct |= dl_pct;
                                    series.push(s);
                                }
                            }
                            parsed_plot_kind = Some(ChartPlotKind::Line);
                        }
                        "areaChart" | "area3DChart" => {
                            let mut stacked = false;
                            let (dl_val, dl_pct, dl_lead) = extract_dlbls_flags_ext(pc);
                            show_leader_lines |= dl_lead;
                            for ac in pc.child_elements() {
                                if ac.local_name() == "grouping"
                                    && matches!(ac.attr("val"), Some("stacked" | "percentStacked"))
                                {
                                    stacked = true;
                                } else if ac.local_name() == "ser" {
                                    let mut s = parse_chart_series(ac, false);
                                    s.show_data_labels_val |= dl_val;
                                    s.show_data_labels_pct |= dl_pct;
                                    series.push(s);
                                }
                            }
                            parsed_plot_kind = Some(if stacked {
                                ChartPlotKind::AreaStacked
                            } else {
                                ChartPlotKind::Area
                            });
                        }
                        "pieChart" | "pie3DChart" => {
                            let (dl_val, dl_pct, dl_lead) = extract_dlbls_flags_ext(pc);
                            show_leader_lines |= dl_lead;
                            for pic in pc.child_elements() {
                                if pic.local_name() == "firstSliceAng" {
                                    if let Some(a) =
                                        pic.attr("val").and_then(|v| v.parse::<f64>().ok())
                                    {
                                        first_slice_deg = a;
                                    }
                                } else if pic.local_name() == "ser" {
                                    let mut s = parse_chart_series(pic, false);
                                    s.show_data_labels_val |= dl_val;
                                    s.show_data_labels_pct |= dl_pct;
                                    series.push(s);
                                }
                            }
                            parsed_plot_kind = Some(ChartPlotKind::Pie);
                        }
                        "doughnutChart" => {
                            let mut hole = 50u8;
                            let (dl_val, dl_pct, dl_lead) = extract_dlbls_flags_ext(pc);
                            show_leader_lines |= dl_lead;
                            for dc in pc.child_elements() {
                                match dc.local_name() {
                                    "holeSize" => {
                                        if let Some(h) =
                                            dc.attr("val").and_then(|v| v.parse::<u8>().ok())
                                        {
                                            hole = h.clamp(10, 90);
                                        }
                                    }
                                    "firstSliceAng" => {
                                        if let Some(a) =
                                            dc.attr("val").and_then(|v| v.parse::<f64>().ok())
                                        {
                                            first_slice_deg = a;
                                        }
                                    }
                                    "ser" => {
                                        let mut s = parse_chart_series(dc, false);
                                        s.show_data_labels_val |= dl_val;
                                        s.show_data_labels_pct |= dl_pct;
                                        series.push(s);
                                    }
                                    _ => {}
                                }
                            }
                            parsed_plot_kind = Some(ChartPlotKind::Doughnut { hole_pct: hole });
                        }
                        "scatterChart" => {
                            let (dl_val, dl_pct, dl_lead) = extract_dlbls_flags_ext(pc);
                            show_leader_lines |= dl_lead;
                            let style = pc
                                .child_elements()
                                .find(|e| e.local_name() == "scatterStyle")
                                .and_then(|e| e.attr("val"))
                                .unwrap_or("lineMarker");
                            let default_marker = style.contains("Marker") || style == "marker";
                            for sc in pc.child_elements() {
                                if sc.local_name() == "ser" {
                                    let mut s = parse_chart_series(sc, default_marker);
                                    s.show_data_labels_val |= dl_val;
                                    s.show_data_labels_pct |= dl_pct;
                                    series.push(s);
                                }
                            }
                            parsed_plot_kind = Some(ChartPlotKind::Scatter);
                        }
                        "bubbleChart" => {
                            let (dl_val, dl_pct, dl_lead) = extract_dlbls_flags_ext(pc);
                            show_leader_lines |= dl_lead;
                            for bc in pc.child_elements() {
                                if bc.local_name() == "bubbleScale" {
                                    if let Some(sc) =
                                        bc.attr("val").and_then(|v| v.parse::<u16>().ok())
                                    {
                                        bubble_scale_pct = sc.clamp(25, 300);
                                    }
                                } else if bc.local_name() == "ser" {
                                    let mut s = parse_chart_series(bc, true);
                                    s.show_data_labels_val |= dl_val;
                                    s.show_data_labels_pct |= dl_pct;
                                    series.push(s);
                                }
                            }
                            parsed_plot_kind = Some(ChartPlotKind::Bubble);
                        }
                        "radarChart" => {
                            let (dl_val, dl_pct, dl_lead) = extract_dlbls_flags_ext(pc);
                            show_leader_lines |= dl_lead;
                            for rc in pc.child_elements() {
                                if rc.local_name() == "radarStyle" {
                                    radar_style = match rc.attr("val").unwrap_or("standard") {
                                        "filled" => RadarStyle::Filled,
                                        "marker" => RadarStyle::Marker,
                                        _ => RadarStyle::Standard,
                                    };
                                } else if rc.local_name() == "ser" {
                                    let mut s =
                                        parse_chart_series(rc, radar_style == RadarStyle::Marker);
                                    s.show_data_labels_val |= dl_val;
                                    s.show_data_labels_pct |= dl_pct;
                                    series.push(s);
                                }
                            }
                            parsed_plot_kind = Some(ChartPlotKind::Radar);
                        }
                        "stockChart" => {
                            for sc in pc.child_elements() {
                                if sc.local_name() == "ser" {
                                    series.push(parse_chart_series(sc, false));
                                }
                            }
                            parsed_plot_kind = Some(ChartPlotKind::StockOhlc);
                        }
                        "valAx" | "catAx" | "dateAx" => {
                            let ax_cfg = parse_axis_element(pc);
                            if pc.local_name() == "valAx" {
                                saw_val_ax = true;
                                if ax_cfg.show_major_gridlines {
                                    found_grid = true;
                                }
                                if ax_cfg.position == AxisPosition::Left
                                    || val_min_override.is_none()
                                {
                                    if ax_cfg.min_override.is_some() {
                                        val_min_override = ax_cfg.min_override;
                                    }
                                    if ax_cfg.max_override.is_some() {
                                        val_max_override = ax_cfg.max_override;
                                    }
                                    if ax_cfg.major_unit.is_some() {
                                        val_major_unit_override = ax_cfg.major_unit;
                                    }
                                }
                            }
                            axes.push(ax_cfg);
                        }
                        _ => {}
                    }
                    if let Some(pk) = parsed_plot_kind {
                        let is_secondary = plot_element_count > 0
                            && !first_ax_ids.is_empty()
                            && !cur_ax_ids.is_empty()
                            && cur_ax_ids != first_ax_ids;
                        if plot_element_count == 0 {
                            plot_kind = pk;
                            first_ax_ids = cur_ax_ids;
                        } else {
                            plot_kind = ChartPlotKind::Combo;
                        }
                        for s in &mut series[prev_ser_len..] {
                            s.sub_plot_kind = Some(pk);
                            s.axis_group = if is_secondary { 1 } else { 0 };
                        }
                        plot_element_count += 1;
                    }
                }
                if saw_val_ax {
                    show_major_gridlines = found_grid;
                }
            }
            _ => {}
        }
    }

    if title.is_none() && (has_title_el || !auto_title_deleted) {
        if series.len() == 1 && !series[0].name.is_empty() {
            title = Some(series[0].name.clone());
        } else {
            title = Some("Chart Title".to_string());
            if title_bold.is_none() {
                title_bold = Some(false);
            }
            if title_size_hps.is_none() {
                title_size_hps = Some(HalfPt(28));
            }
            if title_color_hex.is_none() {
                title_color_hex = Some("595959".to_string());
            }
        }
    }

    Ok(ChartSpaceModel {
        title,
        title_size_hps,
        title_bold,
        title_color_hex,
        plot_kind,
        legend_pos,
        show_major_gridlines,
        gap_width_pct,
        first_slice_deg,
        val_min_override,
        val_max_override,
        val_major_unit_override,
        series,
        axes,
        radar_style,
        bubble_scale_pct,
        show_leader_lines,
    })
}

fn parse_chartex_space_element(root: &XmlElement) -> Result<ChartSpaceModel, XmlError> {
    type ChartExDataEntry = (Vec<String>, Vec<Vec<String>>, Vec<f64>);
    let mut data_map: std::collections::BTreeMap<String, ChartExDataEntry> =
        std::collections::BTreeMap::new();

    if let Some(cd_el) = root
        .child_elements()
        .find(|c| c.local_name() == "chartData")
    {
        for d_el in cd_el.child_elements() {
            if d_el.local_name() != "data" {
                continue;
            }
            let did = d_el.attr("id").unwrap_or("0").to_string();
            let mut cats: Vec<String> = Vec::new();
            let mut cat_levels: Vec<Vec<String>> = Vec::new();
            let mut vals: Vec<f64> = Vec::new();
            for dim in d_el.child_elements() {
                if dim.local_name() == "strDim" {
                    let mut lvls: Vec<Vec<String>> = Vec::new();
                    for lvl in dim.child_elements() {
                        if lvl.local_name() == "lvl" {
                            lvls.push(extract_cx_pt_strings(lvl));
                        }
                    }
                    let n = lvls.iter().map(|v| v.len()).max().unwrap_or(0);
                    if n > 0 {
                        for lv in &mut lvls {
                            if lv.len() < n {
                                lv.resize(n, String::new());
                            }
                        }
                        cats = (0..n)
                            .map(|i| {
                                for lv in &lvls {
                                    if let Some(s) = lv.get(i) {
                                        if !s.trim().is_empty() {
                                            return s.trim().to_string();
                                        }
                                    }
                                }
                                format!("Item {}", i + 1)
                            })
                            .collect();
                        cat_levels = lvls;
                    }
                } else if dim.local_name() == "numDim" && vals.is_empty() {
                    if let Some(lvl) = dim.child_elements().find(|c| c.local_name() == "lvl") {
                        vals = extract_cx_pt_numbers(lvl);
                    }
                }
            }
            data_map.insert(did, (cats, cat_levels, vals));
        }
    }

    let mut title = None;
    let mut legend_pos = LegendPos::None;
    let mut plot_kind = ChartPlotKind::ColumnClustered;
    let mut show_major_gridlines = true;
    let mut series = Vec::new();

    if let Some(ch_el) = root.child_elements().find(|c| c.local_name() == "chart") {
        for c in ch_el.child_elements() {
            match c.local_name() {
                "title" => {
                    let t = extract_chart_tx_string(c);
                    if !t.trim().is_empty() {
                        title = Some(t.trim().to_string());
                    }
                }
                "legend" => {
                    legend_pos = match c.attr("pos").unwrap_or("r") {
                        "b" => LegendPos::Bottom,
                        "t" | "tr" => LegendPos::Top,
                        "l" => LegendPos::Left,
                        _ => LegendPos::Right,
                    };
                }
                "plotArea" => {
                    for pc in c.child_elements() {
                        if pc.local_name() == "plotAreaRegion" {
                            for ser_el in pc.child_elements() {
                                if ser_el.local_name() != "series" {
                                    continue;
                                }
                                let layout_id =
                                    ser_el.attr("layoutId").unwrap_or("clusteredColumn");
                                match layout_id {
                                    "sunburst" => {
                                        plot_kind = ChartPlotKind::Sunburst;
                                    }
                                    "pie" => plot_kind = ChartPlotKind::Pie,
                                    "waterfall" => plot_kind = ChartPlotKind::Waterfall,
                                    "funnel" => plot_kind = ChartPlotKind::Funnel,
                                    "boxWhisker" => plot_kind = ChartPlotKind::BoxWhisker,
                                    "treemap" => plot_kind = ChartPlotKind::BarClustered,
                                    _ => plot_kind = ChartPlotKind::ColumnClustered,
                                }
                                let s_name = ser_el
                                    .child_elements()
                                    .find(|x| x.local_name() == "tx")
                                    .map(extract_chart_tx_string)
                                    .unwrap_or_default()
                                    .trim()
                                    .to_string();
                                let did = ser_el
                                    .child_elements()
                                    .find(|x| x.local_name() == "dataId")
                                    .and_then(|x| x.attr("val"))
                                    .unwrap_or("0");
                                let (cats, cat_levels, y_vals) =
                                    data_map.get(did).cloned().unwrap_or_default();
                                let subtotal_indices = extract_cx_subtotals(ser_el);

                                series.push(ChartSeries {
                                    name: s_name,
                                    categories: cats,
                                    category_levels: cat_levels,
                                    x_values: Vec::new(),
                                    y_values: y_vals,
                                    fill_hex: None,
                                    fill_scheme_clr: None,
                                    stroke_hex: None,
                                    smooth: false,
                                    marker: MarkerSymbol::None,
                                    has_linear_trendline: false,
                                    show_data_labels_val: false,
                                    show_data_labels_pct: false,
                                    trendlines: Vec::new(),
                                    error_bars: Vec::new(),
                                    bubble_sizes: Vec::new(),
                                    axis_group: 0,
                                    subtotal_indices,
                                    sub_plot_kind: Some(plot_kind),
                                });
                            }
                        } else if pc.local_name() == "axis" {
                            for ac in pc.child_elements() {
                                if ac.local_name() == "majorGridlines" {
                                    show_major_gridlines = true;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    Ok(ChartSpaceModel {
        title,
        title_size_hps: Some(HalfPt(28)),
        title_bold: Some(false),
        title_color_hex: Some("595959".to_string()),
        plot_kind,
        legend_pos,
        show_major_gridlines,
        gap_width_pct: 150,
        first_slice_deg: 0.0,
        val_min_override: None,
        val_max_override: None,
        val_major_unit_override: None,
        series,
        axes: Vec::new(),
        radar_style: RadarStyle::Standard,
        bubble_scale_pct: 100,
        show_leader_lines: false,
    })
}

fn extract_cx_subtotals(ser_el: &XmlElement) -> Vec<usize> {
    let mut out = Vec::new();
    for c in ser_el.child_elements() {
        if c.local_name() == "layoutPr" {
            for lp in c.child_elements() {
                if lp.local_name() == "subtotals" {
                    for idx_el in lp.child_elements() {
                        if let Some(i) = idx_el.attr("val").and_then(|v| v.parse::<usize>().ok()) {
                            out.push(i);
                        }
                    }
                }
            }
        }
    }
    out
}

fn extract_plot_ax_ids(plot_el: &XmlElement) -> Vec<u32> {
    plot_el
        .child_elements()
        .filter(|c| c.local_name() == "axId")
        .filter_map(|c| c.attr("val").and_then(|v| v.parse::<u32>().ok()))
        .collect()
}

fn extract_cx_pt_strings(lvl_el: &XmlElement) -> Vec<String> {
    let mut pts: Vec<(usize, String)> = Vec::new();
    for c in lvl_el.child_elements() {
        if c.local_name() == "pt" {
            if let Some(idx) = c.attr("idx").and_then(|v| v.parse::<usize>().ok()) {
                pts.push((idx, c.text_concat()));
            }
        }
    }
    if pts.is_empty() {
        return Vec::new();
    }
    pts.sort_by_key(|&(i, _)| i);
    let max_i = pts.last().map(|&(i, _)| i).unwrap_or(0);
    let mut out = vec![String::new(); max_i + 1];
    for (i, s) in pts {
        out[i] = s;
    }
    out
}

fn extract_cx_pt_numbers(lvl_el: &XmlElement) -> Vec<f64> {
    let raw = extract_cx_pt_strings(lvl_el);
    raw.into_iter()
        .map(|s| {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
        })
        .collect()
}

fn extract_dlbls_flags_ext(parent: &XmlElement) -> (bool, bool, bool) {
    let mut show_val = false;
    let mut show_pct = false;
    let mut show_leader = false;
    if let Some(dl) = parent.child_elements().find(|e| e.local_name() == "dLbls") {
        for c in dl.child_elements() {
            let on = c
                .attr("val")
                .map(|v| v != "0" && v != "false")
                .unwrap_or(true);
            match c.local_name() {
                "showVal" if on => show_val = true,
                "showPercent" if on => show_pct = true,
                "showLeaderLines" if on => show_leader = true,
                _ => {}
            }
        }
    }
    (show_val, show_pct, show_leader)
}

fn parse_chart_series(ser_el: &XmlElement, default_has_marker: bool) -> ChartSeries {
    let mut name = String::new();
    let mut categories = Vec::new();
    let mut x_values = Vec::new();
    let mut y_values = Vec::new();
    let mut bubble_sizes = Vec::new();
    let mut fill_hex = None;
    let mut fill_scheme_clr = None;
    let mut stroke_hex = None;
    let mut smooth = false;
    let mut marker = if default_has_marker {
        MarkerSymbol::Circle
    } else {
        MarkerSymbol::None
    };
    let mut has_linear_trendline = false;
    let mut trendlines = Vec::new();
    let mut error_bars = Vec::new();
    let (mut show_val, mut show_pct, _) = extract_dlbls_flags_ext(ser_el);

    for c in ser_el.child_elements() {
        match c.local_name() {
            "tx" => name = extract_chart_tx_string(c).trim().to_string(),
            "spPr" => {
                fill_hex = find_first_srgb_under(c, true);
                if fill_hex.is_none() {
                    fill_scheme_clr = find_first_scheme_clr_under(c, true);
                }
                if let Some(ln) = c.child_elements().find(|x| x.local_name() == "ln") {
                    stroke_hex = find_first_srgb_under(ln, false);
                }
            }
            "smooth" => {
                smooth = c
                    .attr("val")
                    .map(|v| v != "0" && v != "false")
                    .unwrap_or(true);
            }
            "marker" => {
                if let Some(sym) = c.child_elements().find(|x| x.local_name() == "symbol") {
                    marker = match sym.attr("val").unwrap_or("circle") {
                        "none" => MarkerSymbol::None,
                        "square" => MarkerSymbol::Square,
                        "diamond" => MarkerSymbol::Diamond,
                        "triangle" => MarkerSymbol::Triangle,
                        _ => MarkerSymbol::Circle,
                    };
                }
            }
            "trendline" => {
                let tl = parse_trendline_element(c);
                if tl.kind == TrendlineKind::Linear {
                    has_linear_trendline = true;
                }
                trendlines.push(tl);
            }
            "errBars" => error_bars.push(parse_err_bars_element(c)),
            "cat" => categories = extract_string_cache(c),
            "xVal" => {
                let nums = extract_numeric_cache(c);
                if nums.is_empty() {
                    categories = extract_string_cache(c);
                } else {
                    x_values = nums;
                }
            }
            "val" | "yVal" => y_values = extract_numeric_cache(c),
            "bubbleSize" => bubble_sizes = extract_numeric_cache(c),
            "dLbls" => {
                let (sv, sp, _) = extract_dlbls_flags_ext(ser_el);
                show_val |= sv;
                show_pct |= sp;
            }
            _ => {}
        }
    }

    ChartSeries {
        name,
        categories,
        category_levels: Vec::new(),
        x_values,
        y_values,
        fill_hex,
        fill_scheme_clr,
        stroke_hex,
        smooth,
        marker,
        has_linear_trendline,
        show_data_labels_val: show_val,
        show_data_labels_pct: show_pct,
        trendlines,
        error_bars,
        bubble_sizes,
        axis_group: 0,
        subtotal_indices: Vec::new(),
        sub_plot_kind: None,
    }
}

pub(crate) fn find_first_srgb_under(el: &XmlElement, skip_ln_branch: bool) -> Option<String> {
    for c in el.child_elements() {
        if skip_ln_branch && c.local_name() == "ln" {
            continue;
        }
        if c.local_name() == "srgbClr" {
            if let Some(v) = c.attr("val") {
                if v.len() == 6 {
                    return Some(v.to_ascii_uppercase());
                }
            }
        }
        if let Some(found) = find_first_srgb_under(c, false) {
            return Some(found);
        }
    }
    None
}

pub(crate) fn extract_chart_tx_string(el: &XmlElement) -> String {
    let mut parts = Vec::new();
    collect_tx_leaves(el, &mut parts);
    parts.join("")
}

fn collect_tx_leaves(el: &XmlElement, out: &mut Vec<String>) {
    if el.local_name() == "t" || el.local_name() == "v" {
        let s = el.text_concat();
        if !s.is_empty() {
            out.push(s);
        }
        return;
    }
    for c in el.child_elements() {
        collect_tx_leaves(c, out);
    }
}

fn find_format_code(el: &XmlElement) -> Option<String> {
    if el.local_name() == "formatCode" {
        let s = el.text_concat();
        if !s.trim().is_empty() {
            return Some(s.trim().to_string());
        }
    }
    for c in el.child_elements() {
        if let Some(fc) = find_format_code(c) {
            return Some(fc);
        }
    }
    None
}

fn format_date_serial_if_applicable(raw: &str, fmt_code: Option<&str>) -> String {
    let Some(fc) = fmt_code else {
        return raw.to_string();
    };
    let lower = fc.to_ascii_lowercase();
    let looks_date = lower.contains('y') && (lower.contains('m') || lower.contains('d'));
    if !looks_date {
        return raw.to_string();
    }
    if let Ok(serial) = raw.trim().parse::<f64>() {
        if (1.0..=2_958_465.0).contains(&serial) {
            if let Some(d) = crate::axis_scale::excel_serial_to_date(serial) {
                return format!("{}/{}/{}", d.month, d.day, d.year);
            }
        }
    }
    raw.to_string()
}

fn extract_string_cache(el: &XmlElement) -> Vec<String> {
    let fmt_code = find_format_code(el);
    let mut pts: Vec<(usize, String)> = Vec::new();
    collect_pt_values(el, &mut pts);
    if pts.is_empty() {
        return Vec::new();
    }
    pts.sort_by_key(|&(i, _)| i);
    let max_idx = pts.last().map(|&(i, _)| i).unwrap_or(0);
    let mut out = vec![String::new(); max_idx + 1];
    for (idx, val) in pts {
        if idx < out.len() {
            out[idx] = format_date_serial_if_applicable(&val, fmt_code.as_deref());
        }
    }
    out
}

fn extract_numeric_cache(el: &XmlElement) -> Vec<f64> {
    let mut pts: Vec<(usize, String)> = Vec::new();
    collect_pt_values(el, &mut pts);
    if pts.is_empty() {
        return Vec::new();
    }
    pts.sort_by_key(|&(i, _)| i);
    let max_idx = pts.last().map(|&(i, _)| i).unwrap_or(0);
    let mut out = vec![0.0; max_idx + 1];
    for (idx, val) in pts {
        if idx < out.len() {
            if let Ok(num) = val.trim().parse::<f64>() {
                if num.is_finite() {
                    out[idx] = num;
                }
            }
        }
    }
    out
}

fn collect_pt_values(el: &XmlElement, out: &mut Vec<(usize, String)>) {
    if el.local_name() == "pt" {
        if let Some(idx) = el.attr("idx").and_then(|v| v.parse::<usize>().ok()) {
            if let Some(v_el) = el.child_elements().find(|c| c.local_name() == "v") {
                out.push((idx, v_el.text_concat()));
            }
        }
        return;
    }
    for c in el.child_elements() {
        collect_pt_values(c, out);
    }
}

pub(crate) fn find_first_scheme_clr_under(el: &XmlElement, skip_ln_branch: bool) -> Option<String> {
    for c in el.child_elements() {
        if skip_ln_branch && c.local_name() == "ln" {
            continue;
        }
        if c.local_name() == "schemeClr" {
            if let Some(v) = c.attr("val").filter(|s| !s.is_empty()) {
                return Some(v.to_string());
            }
        }
        if let Some(found) = find_first_scheme_clr_under(c, false) {
            return Some(found);
        }
    }
    None
}

fn extract_chart_title_style(
    title_el: &XmlElement,
) -> (Option<HalfPt>, Option<bool>, Option<String>) {
    let mut sz = None;
    let mut bold = None;
    let mut color = None;
    let Some(tx_pr) = title_el.child_elements().find(|c| c.local_name() == "txPr") else {
        return (None, None, None);
    };
    let mut stack = vec![tx_pr];
    while let Some(el) = stack.pop() {
        if el.local_name() == "defRPr" || el.local_name() == "rPr" {
            if let Some(v) = el.attr("sz").and_then(|s| s.parse::<i32>().ok()) {
                sz = Some(HalfPt((v / 50).clamp(16, 48)));
            }
            if let Some(b) = el.attr("b") {
                bold = Some(b != "0" && b != "false");
            }
            if let Some(hex) = find_first_srgb_under(el, true) {
                color = Some(hex);
            } else if let Some(sc) = find_first_scheme_clr_under(el, true) {
                if sc == "tx1" {
                    color = Some("595959".to_string());
                }
            }
        }
        for ch in el.child_elements() {
            stack.push(ch);
        }
    }
    (sz, bold, color)
}

pub fn scheme_accent_to_default_hex(scheme: &str) -> Option<&'static str> {
    match scheme {
        "accent1" => Some(OFFICE_ACCENT_HEX[0]),
        "accent2" => Some(OFFICE_ACCENT_HEX[1]),
        "accent3" => Some(OFFICE_ACCENT_HEX[2]),
        "accent4" => Some(OFFICE_ACCENT_HEX[3]),
        "accent5" => Some(OFFICE_ACCENT_HEX[4]),
        "accent6" => Some(OFFICE_ACCENT_HEX[5]),
        _ => None,
    }
}
