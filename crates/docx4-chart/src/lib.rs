// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room pure-Rust ECMA-376 DrawingML ChartML (`c:chartSpace` / `word/charts/chart*.xml`)
//! parser, Wilkinson/Heckbert nice-number axis compiler, Ordinary Least Squares (`c:trendline`)
//! solver, vector primitive layout engine, and 8x8 `u64` bitboard + `O(log N)` monotonic series
//! 2D data-point hit-tester.

#![forbid(unsafe_code)]

pub mod advanced_plots;
pub mod annotations;
pub mod axis_scale;
pub mod trendline_stats;

pub use advanced_plots::{
    compile_box_whisker_chart, compile_bubble_chart, compile_combo_chart, compile_funnel_chart,
    compile_radar_chart, compile_stock_chart, compile_waterfall_chart, BubbleCircleMeta,
    BubbleCollisionReport, BubbleOverlapPair, PlotRect, RadarStyle,
};
pub use annotations::{
    build_legend_entries, compute_error_bar_deltas, emit_data_labels_with_leaders,
    emit_error_bars_cartesian, emit_trendline_callout, estimate_label_size_twip,
    layout_and_emit_legend, parse_err_bars_element, resolve_data_label_collisions,
    DataLabelCandidate, DataLabelPlacement, ErrorBarDirection, ErrorBarSpec, ErrorBarType,
    ErrorBarValueType, LegendEntry, LegendSwatchKind, PlacedDataLabel,
};
pub use axis_scale::{
    build_axis_pair_registry, emit_horizontal_numeric_axis_primitives,
    emit_vertical_axis_primitives, excel_serial_to_date, extended_wilkinson_ticks,
    group_date_categories, parse_axis_element, parse_date_category, resolve_logarithmic_axis,
    resolve_value_axis, AxisConfig, AxisOrientation, AxisPairRegistry, AxisPosition, AxisScaleKind,
    CalendarDate, ChartNumberFormat, DateAxisUnit, NumberFormatKind, ResolvedAxis, TickMarkPos,
    WilkinsonLabeling,
};
pub use trendline_stats::{
    compute_descriptive_stats, compute_linear_regression_with_r2, fit_exponential, fit_logarithmic,
    fit_moving_average, fit_polynomial_qr, fit_power, fit_trendline, parse_trendline_element,
    percentile_sorted, solve_least_squares_householder_qr, solve_linear_ols_forced_intercept,
    solve_linear_system_pivoted, DescriptiveStats, LinearRegressionResult, QuartileMethod,
    TrendlineFit, TrendlineKind, TrendlineSpec,
};

use docx4_units::{AabbTwip, DashPatternBits, HalfPt, PointTwip, Twip};
use docx4_xml::{parse_xml_bytes, XmlElement, XmlError, XmlLimits};

pub const OFFICE_ACCENT_HEX: [&str; 6] =
    ["4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartPlotKind {
    ColumnClustered,
    ColumnStacked,
    ColumnPercentStacked,
    BarClustered,
    BarStacked,
    Line,
    Area,
    AreaStacked,
    Pie,
    Doughnut { hole_pct: u8 },
    Scatter,
    Bubble,
    Radar,
    StockOhlc,
    Waterfall,
    Funnel,
    BoxWhisker,
    Combo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendPos {
    None,
    Bottom,
    Right,
    Top,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerSymbol {
    None,
    Circle,
    Square,
    Diamond,
    Triangle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeries {
    pub name: String,
    pub categories: Vec<String>,
    pub x_values: Vec<f64>,
    pub y_values: Vec<f64>,
    pub fill_hex: Option<String>,
    pub stroke_hex: Option<String>,
    pub smooth: bool,
    pub marker: MarkerSymbol,
    pub has_linear_trendline: bool,
    pub show_data_labels_val: bool,
    pub show_data_labels_pct: bool,
    pub trendlines: Vec<TrendlineSpec>,
    pub error_bars: Vec<ErrorBarSpec>,
    pub bubble_sizes: Vec<f64>,
    pub axis_group: u8,
    pub subtotal_indices: Vec<usize>,
    pub sub_plot_kind: Option<ChartPlotKind>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartSpaceModel {
    pub title: Option<String>,
    pub plot_kind: ChartPlotKind,
    pub legend_pos: LegendPos,
    pub show_major_gridlines: bool,
    pub gap_width_pct: u16,
    pub first_slice_deg: f64,
    pub val_min_override: Option<f64>,
    pub val_max_override: Option<f64>,
    pub val_major_unit_override: Option<f64>,
    pub series: Vec<ChartSeries>,
    pub axes: Vec<AxisConfig>,
    pub radar_style: RadarStyle,
    pub bubble_scale_pct: u16,
    pub show_leader_lines: bool,
}

impl ChartSpaceModel {
    pub fn plain_tokens(&self) -> String {
        let mut out = String::new();
        if let Some(t) = &self.title {
            out.push_str(t);
        }
        for s in &self.series {
            if !s.name.is_empty() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(&s.name);
            }
            for cat in &s.categories {
                if !cat.is_empty() {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(cat);
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartTextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartPrimitive {
    FillRect {
        x: Twip,
        y: Twip,
        w: Twip,
        h: Twip,
        fill_hex: String,
    },
    StrokeRect {
        x: Twip,
        y: Twip,
        w: Twip,
        h: Twip,
        stroke_twip: Twip,
        stroke_hex: String,
    },
    FillPolygon {
        points: Vec<PointTwip>,
        fill_hex: String,
    },
    StrokePolyline {
        points: Vec<PointTwip>,
        closed: bool,
        stroke_twip: Twip,
        dash: DashPatternBits,
        stroke_hex: String,
    },
    Text {
        x: Twip,
        baseline_y: Twip,
        align: ChartTextAlign,
        size_hps: HalfPt,
        bold: bool,
        color_hex: String,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartDataHitBox {
    pub series_index: u16,
    pub point_index: u32,
    pub series_name: String,
    pub label: String,
    pub x_value: f64,
    pub y_value: f64,
    pub bounds: AabbTwip,
    pub grid_mask64: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonotonicSeriesSpan {
    pub series_index: u16,
    pub xs_twip: Vec<i32>,
    pub ys_twip: Vec<i32>,
    pub hit_indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartPointHit {
    pub series_index: u16,
    pub point_index: u32,
    pub series_name: String,
    pub label: String,
    pub x_value: f64,
    pub y_value: f64,
    pub bounds: AabbTwip,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledChart {
    pub width_twip: Twip,
    pub height_twip: Twip,
    pub domain_bounds: AabbTwip,
    pub occupied_grid_mask64: u64,
    pub primitives: Vec<ChartPrimitive>,
    pub hit_points: Vec<ChartDataHitBox>,
    pub monotonic_series: Vec<MonotonicSeriesSpan>,
}

impl CompiledChart {
    /// 8x8 `u64` spatial bitboard + `O(log N)` `partition_point` monotonic series fast-path
    /// resolving interactive data-point hover/click in `O(1)`..`O(log N)`.
    pub fn hit_test_local(&self, local_pt: PointTwip) -> Option<ChartPointHit> {
        let bit = AabbTwip::point_bit_8x8(local_pt, self.domain_bounds);
        if bit == 0 || (self.occupied_grid_mask64 & bit) == 0 {
            return None;
        }

        for ms in self.monotonic_series.iter().rev() {
            if ms.xs_twip.is_empty() {
                continue;
            }
            let pos = ms.xs_twip.partition_point(|&x| x < local_pt.x.0);
            for cand in [pos, pos.saturating_sub(1)] {
                if cand < ms.xs_twip.len() {
                    let hidx = ms.hit_indices[cand] as usize;
                    let hb = &self.hit_points[hidx];
                    if hb.bounds.inflate(Twip(24)).contains(local_pt) {
                        return Some(ChartPointHit {
                            series_index: hb.series_index,
                            point_index: hb.point_index,
                            series_name: hb.series_name.clone(),
                            label: hb.label.clone(),
                            x_value: hb.x_value,
                            y_value: hb.y_value,
                            bounds: hb.bounds,
                        });
                    }
                }
            }
        }

        for hb in self.hit_points.iter().rev() {
            if (hb.grid_mask64 & bit) != 0 && hb.bounds.inflate(Twip(24)).contains(local_pt) {
                return Some(ChartPointHit {
                    series_index: hb.series_index,
                    point_index: hb.point_index,
                    series_name: hb.series_name.clone(),
                    label: hb.label.clone(),
                    x_value: hb.x_value,
                    y_value: hb.y_value,
                    bounds: hb.bounds,
                });
            }
        }
        None
    }

    /// Unpruned `O(P)` linear scan retained for differential equivalence verification & benchmarking.
    pub fn hit_test_linear_baseline(&self, local_pt: PointTwip) -> Option<ChartPointHit> {
        for hb in self.hit_points.iter().rev() {
            if hb.bounds.inflate(Twip(24)).contains(local_pt) {
                return Some(ChartPointHit {
                    series_index: hb.series_index,
                    point_index: hb.point_index,
                    series_name: hb.series_name.clone(),
                    label: hb.label.clone(),
                    x_value: hb.x_value,
                    y_value: hb.y_value,
                    bounds: hb.bounds,
                });
            }
        }
        None
    }
}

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
                let txt = extract_chart_tx_string(c);
                if !txt.trim().is_empty() {
                    title = Some(txt.trim().to_string());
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

    if title.is_none() && !auto_title_deleted && series.len() == 1 && !series[0].name.is_empty() {
        title = Some(series[0].name.clone());
    }

    Ok(ChartSpaceModel {
        title,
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
    let mut data_map: std::collections::BTreeMap<String, (Vec<String>, Vec<f64>)> =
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
            let mut vals: Vec<f64> = Vec::new();
            for dim in d_el.child_elements() {
                if dim.local_name() == "strDim" {
                    let mut lvls: Vec<Vec<String>> = Vec::new();
                    for lvl in dim.child_elements() {
                        if lvl.local_name() == "lvl" {
                            lvls.push(extract_cx_pt_strings(lvl));
                        }
                    }
                    if let Some(first) = lvls.first() {
                        let n = first.len();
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
                    }
                } else if dim.local_name() == "numDim" && vals.is_empty() {
                    if let Some(lvl) = dim.child_elements().find(|c| c.local_name() == "lvl") {
                        vals = extract_cx_pt_numbers(lvl);
                    }
                }
            }
            data_map.insert(did, (cats, vals));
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
                                        plot_kind = ChartPlotKind::Doughnut { hole_pct: 38 };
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
                                let (cats, y_vals) = data_map.get(did).cloned().unwrap_or_default();
                                let subtotal_indices = extract_cx_subtotals(ser_el);

                                series.push(ChartSeries {
                                    name: s_name,
                                    categories: cats,
                                    x_values: Vec::new(),
                                    y_values: y_vals,
                                    fill_hex: None,
                                    stroke_hex: None,
                                    smooth: false,
                                    marker: MarkerSymbol::None,
                                    has_linear_trendline: false,
                                    show_data_labels_val: false,
                                    show_data_labels_pct: layout_id == "sunburst",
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
        x_values,
        y_values,
        fill_hex,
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

fn find_first_srgb_under(el: &XmlElement, skip_ln_branch: bool) -> Option<String> {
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

fn extract_chart_tx_string(el: &XmlElement) -> String {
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

fn extract_string_cache(el: &XmlElement) -> Vec<String> {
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
            out[idx] = val;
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

pub fn compute_nice_axis(min_val: f64, max_val: f64, target_ticks: usize) -> (f64, f64, f64) {
    let mut lo = if min_val.is_finite() { min_val } else { 0.0 };
    let mut hi = if max_val.is_finite() { max_val } else { 1.0 };
    if lo > 0.0 {
        lo = 0.0;
    }
    if hi < 0.0 {
        hi = 0.0;
    }
    if (hi - lo).abs() < 1e-9 {
        hi = lo + 1.0;
    }
    let raw_range = hi - lo;
    let rough_step = raw_range / (target_ticks.max(2) as f64);
    let exp = rough_step.abs().log10().floor();
    let base = 10.0f64.powf(exp);
    let frac = rough_step / base;
    let eps = 1e-9;
    let nice_frac = if frac <= 1.25 + eps {
        1.0
    } else if frac <= 2.25 + eps {
        2.0
    } else if frac <= 3.0 + eps {
        2.5
    } else if frac <= 6.0 + eps {
        5.0
    } else {
        10.0
    };
    let step = (nice_frac * base).max(1e-9);
    let nice_min = (lo / step + 1e-9).floor() * step;
    let mut nice_max = (hi / step - 1e-9).ceil() * step;
    if (nice_max - nice_min) < step {
        nice_max = nice_min + step;
    }
    (nice_min, nice_max, step)
}

pub fn solve_linear_ols(xs: &[f64], ys: &[f64]) -> Option<(f64, f64)> {
    let n = xs.len().min(ys.len());
    if n < 2 {
        return None;
    }
    let nf = n as f64;
    let mean_x = xs[..n].iter().sum::<f64>() / nf;
    let mean_y = ys[..n].iter().sum::<f64>() / nf;
    let mut num = 0.0f64;
    let mut den = 0.0f64;
    for i in 0..n {
        let dx = xs[i] - mean_x;
        num += dx * (ys[i] - mean_y);
        den += dx * dx;
    }
    if den.abs() < 1e-12 {
        return None;
    }
    let slope = num / den;
    let intercept = mean_y - slope * mean_x;
    Some((intercept, slope))
}

pub fn format_axis_number(val: f64) -> String {
    if val.abs() < 1e-9 {
        return "0".to_string();
    }
    let rounded = (val * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 1e-6 {
        format!("{}", rounded.round() as i64)
    } else if (rounded * 10.0 - (rounded * 10.0).round()).abs() < 1e-6 {
        format!("{:.1}", rounded)
    } else {
        format!("{:.2}", rounded)
    }
}

pub fn compile_chart_layout(
    model: &ChartSpaceModel,
    width_twip: Twip,
    height_twip: Twip,
) -> CompiledChart {
    let w = width_twip.0.max(1200);
    let h = height_twip.0.max(900);
    let domain_bounds = AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, Twip(w), Twip(h));
    let mut prims = Vec::with_capacity(96);
    let mut hit_points: Vec<ChartDataHitBox> = Vec::new();
    let mut monotonic_series: Vec<MonotonicSeriesSpan> = Vec::new();

    prims.push(ChartPrimitive::FillRect {
        x: Twip::ZERO,
        y: Twip::ZERO,
        w: Twip(w),
        h: Twip(h),
        fill_hex: "FFFFFF".to_string(),
    });
    prims.push(ChartPrimitive::StrokeRect {
        x: Twip::ZERO,
        y: Twip::ZERO,
        w: Twip(w),
        h: Twip(h),
        stroke_twip: Twip(15),
        stroke_hex: "D9D9D9".to_string(),
    });

    let mut top_pad = 220i32;
    if let Some(title) = &model.title {
        prims.push(ChartPrimitive::Text {
            x: Twip(w / 2),
            baseline_y: Twip(455),
            align: ChartTextAlign::Center,
            size_hps: HalfPt(32),
            bold: true,
            color_hex: "262626".to_string(),
            text: title.clone(),
        });
        top_pad = 840;
    }

    let mut bottom_pad = 400i32;
    let mut right_pad = 200i32;
    let mut left_pad = 640i32;

    if model
        .axes
        .iter()
        .any(|a| a.position == AxisPosition::Right && !a.deleted)
        || model.series.iter().any(|s| s.axis_group == 1)
    {
        right_pad += 520;
    }

    match model.legend_pos {
        LegendPos::Bottom => bottom_pad += 320,
        LegendPos::Top => top_pad += 280,
        LegendPos::Right => right_pad += (w * 22 / 100).clamp(900, 1650),
        LegendPos::Left => left_pad += (w * 22 / 100).clamp(900, 1650),
        LegendPos::None => {}
    }

    let is_pie_family = matches!(
        model.plot_kind,
        ChartPlotKind::Pie | ChartPlotKind::Doughnut { .. } | ChartPlotKind::Radar
    );
    if is_pie_family {
        left_pad = if model.legend_pos == LegendPos::Left {
            left_pad - 420
        } else {
            160
        };
        if model.legend_pos != LegendPos::Bottom {
            bottom_pad = 160;
        } else {
            bottom_pad = 440;
        }
    }

    let plot_x = left_pad;
    let plot_y = top_pad;
    let plot_w = (w - left_pad - right_pad).max(400);
    let plot_h = (h - top_pad - bottom_pad).max(320);
    let rect = PlotRect {
        x: plot_x,
        y: plot_y,
        w: plot_w,
        h: plot_h,
    };

    match model.plot_kind {
        ChartPlotKind::Pie | ChartPlotKind::Doughnut { .. } => {
            let hole_pct = match model.plot_kind {
                ChartPlotKind::Doughnut { hole_pct } => hole_pct,
                _ => 0,
            };
            compile_pie_or_doughnut(
                model,
                plot_x,
                plot_y,
                plot_w,
                plot_h,
                hole_pct,
                domain_bounds,
                &mut prims,
                &mut hit_points,
            );
        }
        ChartPlotKind::Scatter => {
            compile_xy_scatter(
                model,
                plot_x,
                plot_y,
                plot_w,
                plot_h,
                domain_bounds,
                &mut prims,
                &mut hit_points,
                &mut monotonic_series,
            );
        }
        ChartPlotKind::Bubble => {
            let _report =
                compile_bubble_chart(model, rect, domain_bounds, &mut prims, &mut hit_points);
        }
        ChartPlotKind::Radar => {
            compile_radar_chart(model, rect, domain_bounds, &mut prims, &mut hit_points);
        }
        ChartPlotKind::StockOhlc => {
            compile_stock_chart(model, rect, domain_bounds, &mut prims, &mut hit_points);
        }
        ChartPlotKind::Waterfall => {
            compile_waterfall_chart(model, rect, domain_bounds, &mut prims, &mut hit_points);
        }
        ChartPlotKind::Funnel => {
            compile_funnel_chart(model, rect, domain_bounds, &mut prims, &mut hit_points);
        }
        ChartPlotKind::BoxWhisker => {
            compile_box_whisker_chart(model, rect, domain_bounds, &mut prims, &mut hit_points);
        }
        ChartPlotKind::Combo => {
            compile_combo_chart(model, rect, domain_bounds, &mut prims, &mut hit_points);
        }
        _ => {
            compile_cartesian_category_chart(
                model,
                plot_x,
                plot_y,
                plot_w,
                plot_h,
                domain_bounds,
                &mut prims,
                &mut hit_points,
                &mut monotonic_series,
            );
        }
    }

    emit_legend(model, w, h, plot_x, plot_w, &mut prims);

    let mut occupied = 0u64;
    for hb in &hit_points {
        occupied |= hb.grid_mask64;
    }

    CompiledChart {
        width_twip: Twip(w),
        height_twip: Twip(h),
        domain_bounds,
        occupied_grid_mask64: occupied,
        primitives: prims,
        hit_points,
        monotonic_series,
    }
}

fn series_color(ser: &ChartSeries, s_idx: usize) -> String {
    ser.fill_hex
        .clone()
        .or_else(|| ser.stroke_hex.clone())
        .unwrap_or_else(|| OFFICE_ACCENT_HEX[s_idx % OFFICE_ACCENT_HEX.len()].to_string())
}

#[allow(clippy::too_many_arguments)]
fn compile_pie_or_doughnut(
    model: &ChartSpaceModel,
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    plot_h: i32,
    hole_pct: u8,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let ser = match model.series.first() {
        Some(v) => v,
        None => {
            return;
        }
    };
    let total: f64 = ser.y_values.iter().map(|v| v.max(0.0)).sum();
    if total <= 1e-12 {
        return;
    }
    let cx = plot_x + plot_w / 2;
    let cy = plot_y + plot_h / 2;
    let outer_r = ((plot_w.min(plot_h) * 43) / 100).max(200) as f64;
    let inner_r = outer_r * (hole_pct as f64) / 100.0;

    let mut cur_deg = model.first_slice_deg - 90.0;
    for (p_idx, &raw_v) in ser.y_values.iter().enumerate() {
        let v = raw_v.max(0.0);
        if v <= 0.0 {
            continue;
        }
        let frac = v / total;
        let sweep_deg = frac * 360.0;
        let steps = ((sweep_deg.abs() / 5.0).ceil() as usize).clamp(4, 72);
        let mut poly = Vec::with_capacity(steps * 2 + 4);

        if hole_pct == 0 {
            poly.push(PointTwip::new(cx, cy));
        }
        for k in 0..=steps {
            let ang = (cur_deg + sweep_deg * (k as f64) / (steps as f64)).to_radians();
            let px = (cx as f64 + outer_r * ang.cos()).round() as i32;
            let py = (cy as f64 + outer_r * ang.sin()).round() as i32;
            poly.push(PointTwip::new(px, py));
        }
        if hole_pct > 0 {
            for k in (0..=steps).rev() {
                let ang = (cur_deg + sweep_deg * (k as f64) / (steps as f64)).to_radians();
                let px = (cx as f64 + inner_r * ang.cos()).round() as i32;
                let py = (cy as f64 + inner_r * ang.sin()).round() as i32;
                poly.push(PointTwip::new(px, py));
            }
        }

        let slice_col = OFFICE_ACCENT_HEX[p_idx % OFFICE_ACCENT_HEX.len()].to_string();
        let bounds = AabbTwip::from_points(&poly);
        let mask = bounds.inflate(Twip(24)).occupancy_mask_8x8(domain);
        prims.push(ChartPrimitive::FillPolygon {
            points: poly.clone(),
            fill_hex: slice_col,
        });
        prims.push(ChartPrimitive::StrokePolyline {
            points: poly,
            closed: true,
            stroke_twip: Twip(20),
            dash: DashPatternBits::SOLID,
            stroke_hex: "FFFFFF".to_string(),
        });

        let mid_ang = (cur_deg + sweep_deg * 0.5).to_radians();
        let lbl_r = if hole_pct > 0 {
            (outer_r + inner_r) * 0.5
        } else {
            outer_r * 0.66
        };
        let lx = (cx as f64 + lbl_r * mid_ang.cos()).round() as i32;
        let ly = (cy as f64 + lbl_r * mid_ang.sin()).round() as i32 + 65;

        if ser.show_data_labels_pct || ser.show_data_labels_val {
            let lbl = if ser.show_data_labels_pct {
                format!("{:.0}%", frac * 100.0)
            } else {
                format_axis_number(v)
            };
            prims.push(ChartPrimitive::Text {
                x: Twip(lx),
                baseline_y: Twip(ly),
                align: ChartTextAlign::Center,
                size_hps: HalfPt(18),
                bold: true,
                color_hex: "FFFFFF".to_string(),
                text: lbl,
            });
        }

        let cat = ser
            .categories
            .get(p_idx)
            .cloned()
            .unwrap_or_else(|| format!("Slice {}", p_idx + 1));
        hits.push(ChartDataHitBox {
            series_index: 0,
            point_index: p_idx as u32,
            series_name: ser.name.clone(),
            label: cat,
            x_value: p_idx as f64,
            y_value: v,
            bounds,
            grid_mask64: mask,
        });

        cur_deg += sweep_deg;
    }
}

#[allow(clippy::too_many_arguments)]
fn compile_xy_scatter(
    model: &ChartSpaceModel,
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    plot_h: i32,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
    mono_out: &mut Vec<MonotonicSeriesSpan>,
) {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for s in &model.series {
        let n = s.y_values.len();
        for i in 0..n {
            let xv = s.x_values.get(i).copied().unwrap_or((i + 1) as f64);
            let yv = s.y_values[i];
            min_x = min_x.min(xv);
            max_x = max_x.max(xv);
            min_y = min_y.min(yv);
            max_y = max_y.max(yv);
        }
    }
    if !min_x.is_finite() {
        min_x = 0.0;
        max_x = 10.0;
        min_y = 0.0;
        max_y = 10.0;
    }
    let (ax_x0, ax_x1, step_x) = compute_nice_axis(min_x.min(0.0), max_x, 5);
    let (mut ax_y0, mut ax_y1, mut step_y) = compute_nice_axis(min_y.min(0.0), max_y, 5);
    if let Some(lo) = model.val_min_override {
        ax_y0 = lo;
    }
    if let Some(hi) = model.val_max_override {
        ax_y1 = hi.max(ax_y0 + 1e-6);
    }
    if let Some(st) = model.val_major_unit_override {
        step_y = st;
    }

    draw_value_grid_and_y_axis(
        plot_x,
        plot_y,
        plot_w,
        plot_h,
        ax_y0,
        ax_y1,
        step_y,
        model.show_major_gridlines,
        prims,
    );

    let mut tx_v = ax_x0;
    let span_x = (ax_x1 - ax_x0).max(1e-9);
    while tx_v <= ax_x1 + step_x * 0.05 {
        let frac = ((tx_v - ax_x0) / span_x).clamp(0.0, 1.0);
        let px = plot_x + ((plot_w as f64) * frac).round() as i32;
        if model.show_major_gridlines {
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![
                    PointTwip::new(px, plot_y),
                    PointTwip::new(px, plot_y + plot_h),
                ],
                closed: false,
                stroke_twip: Twip(12),
                dash: DashPatternBits::SOLID,
                stroke_hex: "E5E7EB".to_string(),
            });
        }
        prims.push(ChartPrimitive::Text {
            x: Twip(px),
            baseline_y: Twip(plot_y + plot_h + 210),
            align: ChartTextAlign::Center,
            size_hps: HalfPt(18),
            bold: false,
            color_hex: "595959".to_string(),
            text: format_axis_number(tx_v),
        });
        tx_v += step_x;
    }

    let span_y = (ax_y1 - ax_y0).max(1e-9);
    for (s_idx, ser) in model.series.iter().enumerate() {
        let col = series_color(ser, s_idx);
        let n = ser.y_values.len();
        if n == 0 {
            continue;
        }
        let mut xs_f = Vec::with_capacity(n);
        let mut pts = Vec::with_capacity(n);
        let mut is_strict_mono = true;
        let mut hit_ids = Vec::with_capacity(n);

        for i in 0..n {
            let xv = ser.x_values.get(i).copied().unwrap_or((i + 1) as f64);
            let yv = ser.y_values[i];
            xs_f.push(xv);
            let fx = ((xv - ax_x0) / span_x).clamp(0.0, 1.0);
            let fy = ((yv - ax_y0) / span_y).clamp(0.0, 1.0);
            let px = plot_x + ((plot_w as f64) * fx).round() as i32;
            let py = plot_y + plot_h - ((plot_h as f64) * fy).round() as i32;
            if let Some(prev) = pts.last() as Option<&PointTwip> {
                if px <= prev.x.0 + 160 {
                    is_strict_mono = false;
                }
            }
            pts.push(PointTwip::new(px, py));
            let hb_bounds = AabbTwip::from_xywh(Twip(px - 65), Twip(py - 65), Twip(130), Twip(130));
            let mask = hb_bounds.inflate(Twip(24)).occupancy_mask_8x8(domain);
            let hid = hits.len() as u32;
            hits.push(ChartDataHitBox {
                series_index: s_idx as u16,
                point_index: i as u32,
                series_name: ser.name.clone(),
                label: format!("({}, {})", format_axis_number(xv), format_axis_number(yv)),
                x_value: xv,
                y_value: yv,
                bounds: hb_bounds,
                grid_mask64: mask,
            });
            hit_ids.push(hid);
        }

        if ser.stroke_hex.is_some() && pts.len() >= 2 {
            let poly = if ser.smooth {
                catmull_rom_subdivide(&pts)
            } else {
                pts.clone()
            };
            prims.push(ChartPrimitive::StrokePolyline {
                points: poly,
                closed: false,
                stroke_twip: Twip(32),
                dash: DashPatternBits::SOLID,
                stroke_hex: col.clone(),
            });
        }

        let sym = if ser.marker == MarkerSymbol::None {
            MarkerSymbol::Circle
        } else {
            ser.marker
        };
        for &pt in &pts {
            emit_marker_symbol(pt, sym, &col, prims);
        }

        let plot_aabb = AabbTwip::from_xywh(Twip(plot_x), Twip(plot_y), Twip(plot_w), Twip(plot_h));
        for eb in &ser.error_bars {
            let (vals, a0, a1) = match eb.direction {
                ErrorBarDirection::X => (xs_f.as_slice(), ax_x0, ax_x1),
                ErrorBarDirection::Y => (ser.y_values.as_slice(), ax_y0, ax_y1),
            };
            emit_error_bars_cartesian(eb, &pts, vals, a0, a1, plot_aabb, &col, prims);
        }

        emit_scatter_trendlines(
            s_idx, ser, &xs_f, &pts, ax_x0, ax_x1, ax_y0, ax_y1, plot_aabb, &col, prims,
        );

        if is_strict_mono && pts.len() >= 16 {
            mono_out.push(MonotonicSeriesSpan {
                series_index: s_idx as u16,
                xs_twip: pts.iter().map(|p| p.x.0).collect(),
                ys_twip: pts.iter().map(|p| p.y.0).collect(),
                hit_indices: hit_ids,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compile_cartesian_category_chart(
    model: &ChartSpaceModel,
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    plot_h: i32,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
    mono_out: &mut Vec<MonotonicSeriesSpan>,
) {
    let n_cats = model
        .series
        .iter()
        .map(|s| s.y_values.len().max(s.categories.len()))
        .max()
        .unwrap_or(0);
    if n_cats == 0 || model.series.is_empty() {
        return;
    }

    let is_stacked = matches!(
        model.plot_kind,
        ChartPlotKind::ColumnStacked
            | ChartPlotKind::ColumnPercentStacked
            | ChartPlotKind::BarStacked
            | ChartPlotKind::AreaStacked
    );
    let is_pct_stacked = model.plot_kind == ChartPlotKind::ColumnPercentStacked;
    let is_horiz_bar = matches!(
        model.plot_kind,
        ChartPlotKind::BarClustered | ChartPlotKind::BarStacked
    );

    let mut data_min = 0.0f64;
    let mut data_max = 0.0f64;
    if is_pct_stacked {
        data_max = 100.0;
    } else if is_stacked {
        for ci in 0..n_cats {
            let mut pos_sum = 0.0;
            let mut neg_sum = 0.0;
            for s in &model.series {
                let v = s.y_values.get(ci).copied().unwrap_or(0.0);
                if v >= 0.0 {
                    pos_sum += v;
                } else {
                    neg_sum += v;
                }
            }
            data_max = data_max.max(pos_sum);
            data_min = data_min.min(neg_sum);
        }
    } else {
        for s in &model.series {
            for &v in &s.y_values {
                data_min = data_min.min(v);
                data_max = data_max.max(v);
            }
        }
    }

    let (mut ax_min, mut ax_max, mut ax_step) = if is_pct_stacked {
        (0.0, 100.0, 20.0)
    } else {
        compute_nice_axis(data_min, data_max, 5)
    };
    if let Some(lo) = model.val_min_override {
        ax_min = lo;
    }
    if let Some(hi) = model.val_max_override {
        ax_max = hi.max(ax_min + 1e-6);
    }
    if let Some(st) = model.val_major_unit_override {
        ax_step = st;
    }
    let val_span = (ax_max - ax_min).max(1e-9);

    if is_horiz_bar {
        let mut tv = ax_min;
        while tv <= ax_max + ax_step * 0.05 {
            let fx = ((tv - ax_min) / val_span).clamp(0.0, 1.0);
            let px = plot_x + ((plot_w as f64) * fx).round() as i32;
            if model.show_major_gridlines {
                prims.push(ChartPrimitive::StrokePolyline {
                    points: vec![
                        PointTwip::new(px, plot_y),
                        PointTwip::new(px, plot_y + plot_h),
                    ],
                    closed: false,
                    stroke_twip: Twip(12),
                    dash: DashPatternBits::SOLID,
                    stroke_hex: "D9D9D9".to_string(),
                });
            }
            prims.push(ChartPrimitive::Text {
                x: Twip(px),
                baseline_y: Twip(plot_y + plot_h + 210),
                align: ChartTextAlign::Center,
                size_hps: HalfPt(18),
                bold: false,
                color_hex: "595959".to_string(),
                text: format_axis_number(tv),
            });
            tv += ax_step;
        }
        let slot_h = (plot_h as f64) / (n_cats as f64);
        let n_ser = model.series.len();
        let zero_fx = ((0.0 - ax_min) / val_span).clamp(0.0, 1.0);
        let zero_x = plot_x + ((plot_w as f64) * zero_fx).round() as i32;

        for ci in 0..n_cats {
            let cat_lbl = model
                .series
                .iter()
                .find_map(|s| s.categories.get(ci).cloned())
                .unwrap_or_else(|| format!("{}", ci + 1));
            let slot_top = plot_y + ((ci as f64) * slot_h).round() as i32;
            let slot_cy = slot_top + (slot_h * 0.5).round() as i32;
            prims.push(ChartPrimitive::Text {
                x: Twip(plot_x - 80),
                baseline_y: Twip(slot_cy + 55),
                align: ChartTextAlign::Right,
                size_hps: HalfPt(18),
                bold: false,
                color_hex: "595959".to_string(),
                text: cat_lbl.clone(),
            });

            let cluster_h = (slot_h * 0.66).max(60.0);
            let mut stack_acc = 0.0f64;
            for (si, ser) in model.series.iter().enumerate() {
                let col = series_color(ser, si);
                let v = ser.y_values.get(ci).copied().unwrap_or(0.0);
                let (by, bh, x0, x1) = if is_stacked {
                    let fx0 = ((stack_acc - ax_min) / val_span).clamp(0.0, 1.0);
                    stack_acc += v;
                    let fx1 = ((stack_acc - ax_min) / val_span).clamp(0.0, 1.0);
                    let px0 = plot_x + ((plot_w as f64) * fx0).round() as i32;
                    let px1 = plot_x + ((plot_w as f64) * fx1).round() as i32;
                    (
                        slot_cy - (cluster_h * 0.5).round() as i32,
                        cluster_h.round() as i32,
                        px0.min(px1),
                        px0.max(px1),
                    )
                } else {
                    let each_h = (cluster_h / (n_ser as f64)).max(30.0);
                    let top_y =
                        (slot_cy as f64 - cluster_h * 0.5 + (si as f64) * each_h).round() as i32;
                    let fx = ((v - ax_min) / val_span).clamp(0.0, 1.0);
                    let px = plot_x + ((plot_w as f64) * fx).round() as i32;
                    (
                        top_y,
                        (each_h - 10.0).max(20.0).round() as i32,
                        zero_x.min(px),
                        zero_x.max(px),
                    )
                };
                let bw = (x1 - x0).max(16);
                let rect = AabbTwip::from_xywh(Twip(x0), Twip(by), Twip(bw), Twip(bh));
                prims.push(ChartPrimitive::FillRect {
                    x: Twip(x0),
                    y: Twip(by),
                    w: Twip(bw),
                    h: Twip(bh),
                    fill_hex: col,
                });
                hits.push(ChartDataHitBox {
                    series_index: si as u16,
                    point_index: ci as u32,
                    series_name: ser.name.clone(),
                    label: cat_lbl.clone(),
                    x_value: ci as f64,
                    y_value: v,
                    bounds: rect,
                    grid_mask64: rect.inflate(Twip(24)).occupancy_mask_8x8(domain),
                });
            }
        }
        return;
    }

    draw_value_grid_and_y_axis(
        plot_x,
        plot_y,
        plot_w,
        plot_h,
        ax_min,
        ax_max,
        ax_step,
        model.show_major_gridlines,
        prims,
    );

    let slot_w = (plot_w as f64) / (n_cats as f64);
    let label_stride = n_cats.div_ceil(12).max(1);
    for ci in 0..n_cats {
        if ci % label_stride == 0 {
            let cat_lbl = model
                .series
                .iter()
                .find_map(|s| s.categories.get(ci).cloned())
                .unwrap_or_else(|| format!("{}", ci + 1));
            let cx = plot_x + (((ci as f64) + 0.5) * slot_w).round() as i32;
            prims.push(ChartPrimitive::Text {
                x: Twip(cx),
                baseline_y: Twip(plot_y + plot_h + 210),
                align: ChartTextAlign::Center,
                size_hps: HalfPt(18),
                bold: false,
                color_hex: "595959".to_string(),
                text: cat_lbl,
            });
        }
    }

    let zero_fy = ((0.0 - ax_min) / val_span).clamp(0.0, 1.0);
    let zero_y = plot_y + plot_h - ((plot_h as f64) * zero_fy).round() as i32;

    match model.plot_kind {
        ChartPlotKind::ColumnClustered
        | ChartPlotKind::ColumnStacked
        | ChartPlotKind::ColumnPercentStacked => {
            let n_ser = model.series.len();
            let gap_ratio = (model.gap_width_pct as f64) / 100.0;
            let cluster_w = if is_stacked {
                (slot_w / (1.0 + gap_ratio)).clamp(40.0, slot_w * 0.82)
            } else {
                (slot_w * (n_ser as f64) / ((n_ser as f64) + gap_ratio)).clamp(60.0, slot_w * 0.82)
            };

            for ci in 0..n_cats {
                let cat_lbl = model
                    .series
                    .iter()
                    .find_map(|s| s.categories.get(ci).cloned())
                    .unwrap_or_else(|| format!("{}", ci + 1));
                let slot_cx = plot_x as f64 + ((ci as f64) + 0.5) * slot_w;
                let cat_sum: f64 = if is_pct_stacked {
                    model
                        .series
                        .iter()
                        .map(|s| s.y_values.get(ci).copied().unwrap_or(0.0).abs())
                        .sum::<f64>()
                        .max(1e-9)
                } else {
                    1.0
                };
                let mut stack_acc = 0.0f64;

                for (si, ser) in model.series.iter().enumerate() {
                    let col = series_color(ser, si);
                    let raw_v = ser.y_values.get(ci).copied().unwrap_or(0.0);
                    let v = if is_pct_stacked {
                        (raw_v / cat_sum) * 100.0
                    } else {
                        raw_v
                    };

                    let (bx, bw, y_top, y_bot) = if is_stacked {
                        let fy0 = ((stack_acc - ax_min) / val_span).clamp(0.0, 1.0);
                        stack_acc += v;
                        let fy1 = ((stack_acc - ax_min) / val_span).clamp(0.0, 1.0);
                        let py0 = plot_y + plot_h - ((plot_h as f64) * fy0).round() as i32;
                        let py1 = plot_y + plot_h - ((plot_h as f64) * fy1).round() as i32;
                        (
                            (slot_cx - cluster_w * 0.5).round() as i32,
                            cluster_w.round() as i32,
                            py0.min(py1),
                            py0.max(py1),
                        )
                    } else {
                        let each_w = (cluster_w / (n_ser as f64)).max(24.0);
                        let left_x =
                            (slot_cx - cluster_w * 0.5 + (si as f64) * each_w).round() as i32;
                        let fy = ((v - ax_min) / val_span).clamp(0.0, 1.0);
                        let py = plot_y + plot_h - ((plot_h as f64) * fy).round() as i32;
                        let bar_w = (each_w - (if n_ser > 1 { 14.0 } else { 0.0 }))
                            .max(20.0)
                            .round() as i32;
                        (left_x, bar_w, py.min(zero_y), py.max(zero_y))
                    };
                    let bh = (y_bot - y_top).max(12);
                    let rect = AabbTwip::from_xywh(Twip(bx), Twip(y_top), Twip(bw), Twip(bh));
                    prims.push(ChartPrimitive::FillRect {
                        x: Twip(bx),
                        y: Twip(y_top),
                        w: Twip(bw),
                        h: Twip(bh),
                        fill_hex: col,
                    });
                    if ser.show_data_labels_val {
                        prims.push(ChartPrimitive::Text {
                            x: Twip(bx + bw / 2),
                            baseline_y: Twip((y_top - 45).max(plot_y + 120)),
                            align: ChartTextAlign::Center,
                            size_hps: HalfPt(16),
                            bold: false,
                            color_hex: "404040".to_string(),
                            text: format_axis_number(raw_v),
                        });
                    }
                    hits.push(ChartDataHitBox {
                        series_index: si as u16,
                        point_index: ci as u32,
                        series_name: ser.name.clone(),
                        label: cat_lbl.clone(),
                        x_value: ci as f64,
                        y_value: raw_v,
                        bounds: rect,
                        grid_mask64: rect.inflate(Twip(24)).occupancy_mask_8x8(domain),
                    });
                }
            }
        }
        ChartPlotKind::Line | ChartPlotKind::Area | ChartPlotKind::AreaStacked => {
            let is_area = matches!(
                model.plot_kind,
                ChartPlotKind::Area | ChartPlotKind::AreaStacked
            );
            let mut prev_stack_ys = vec![zero_y; n_cats];

            for (si, ser) in model.series.iter().enumerate() {
                let col = series_color(ser, si);
                let mut pts = Vec::with_capacity(n_cats);
                let mut hit_ids = Vec::with_capacity(n_cats);

                for (ci, &prev_y) in prev_stack_ys.iter().enumerate() {
                    let v = ser.y_values.get(ci).copied().unwrap_or(0.0);
                    let cx = plot_x + (((ci as f64) + 0.5) * slot_w).round() as i32;
                    let py = if model.plot_kind == ChartPlotKind::AreaStacked && si > 0 {
                        let dy = (((plot_h as f64) * (v / val_span)).round() as i32).max(0);
                        (prev_y - dy).clamp(plot_y, plot_y + plot_h)
                    } else {
                        let fy = ((v - ax_min) / val_span).clamp(0.0, 1.0);
                        plot_y + plot_h - ((plot_h as f64) * fy).round() as i32
                    };
                    let pt = PointTwip::new(cx, py);
                    pts.push(pt);

                    let cat_lbl = ser
                        .categories
                        .get(ci)
                        .cloned()
                        .unwrap_or_else(|| format!("{}", ci + 1));
                    let hb =
                        AabbTwip::from_xywh(Twip(cx - 65), Twip(py - 65), Twip(130), Twip(130));
                    let hid = hits.len() as u32;
                    hits.push(ChartDataHitBox {
                        series_index: si as u16,
                        point_index: ci as u32,
                        series_name: ser.name.clone(),
                        label: cat_lbl,
                        x_value: ci as f64,
                        y_value: v,
                        bounds: hb,
                        grid_mask64: hb.inflate(Twip(24)).occupancy_mask_8x8(domain),
                    });
                    hit_ids.push(hid);
                }

                if is_area && pts.len() >= 2 {
                    let mut poly = pts.clone();
                    for ci in (0..n_cats).rev() {
                        let cx = pts[ci].x.0;
                        let base_y = if model.plot_kind == ChartPlotKind::AreaStacked {
                            prev_stack_ys[ci]
                        } else {
                            zero_y
                        };
                        poly.push(PointTwip::new(cx, base_y));
                    }
                    for ci in 0..n_cats {
                        prev_stack_ys[ci] = pts[ci].y.0;
                    }
                    prims.push(ChartPrimitive::FillPolygon {
                        points: poly,
                        fill_hex: lighten_hex(&col, 0.35),
                    });
                }

                if pts.len() >= 2 {
                    let stroke_pts = if ser.smooth {
                        catmull_rom_subdivide(&pts)
                    } else {
                        pts.clone()
                    };
                    prims.push(ChartPrimitive::StrokePolyline {
                        points: stroke_pts,
                        closed: false,
                        stroke_twip: Twip(36),
                        dash: DashPatternBits::SOLID,
                        stroke_hex: col.clone(),
                    });
                }

                if !is_area && ser.marker != MarkerSymbol::None {
                    for &pt in &pts {
                        emit_marker_symbol(pt, ser.marker, &col, prims);
                    }
                }

                if ser.has_linear_trendline && pts.len() >= 2 {
                    let xs: Vec<f64> = (0..pts.len()).map(|i| i as f64).collect();
                    if let Some((intercept, slope)) = solve_linear_ols(&xs, &ser.y_values) {
                        let map_i = |idx_f: f64| -> PointTwip {
                            let yv = intercept + slope * idx_f;
                            let fy = ((yv - ax_min) / val_span).clamp(0.0, 1.0);
                            PointTwip::new(
                                plot_x + (((idx_f + 0.5) * slot_w).round() as i32),
                                plot_y + plot_h - ((plot_h as f64) * fy).round() as i32,
                            )
                        };
                        prims.push(ChartPrimitive::StrokePolyline {
                            points: vec![map_i(0.0), map_i((pts.len() - 1) as f64)],
                            closed: false,
                            stroke_twip: Twip(24),
                            dash: DashPatternBits::DASH,
                            stroke_hex: col,
                        });
                    }
                }

                if pts.len() >= 16 && model.series.len() == 1 {
                    mono_out.push(MonotonicSeriesSpan {
                        series_index: si as u16,
                        xs_twip: pts.iter().map(|p| p.x.0).collect(),
                        ys_twip: pts.iter().map(|p| p.y.0).collect(),
                        hit_indices: hit_ids,
                    });
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_value_grid_and_y_axis(
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    plot_h: i32,
    ax_min: f64,
    ax_max: f64,
    ax_step: f64,
    show_grid: bool,
    prims: &mut Vec<ChartPrimitive>,
) {
    let span = (ax_max - ax_min).max(1e-9);
    let mut tv = ax_min;
    let mut guard = 0usize;
    while tv <= ax_max + ax_step * 0.05 && guard < 32 {
        let fy = ((tv - ax_min) / span).clamp(0.0, 1.0);
        let py = plot_y + plot_h - ((plot_h as f64) * fy).round() as i32;
        if show_grid || (tv.abs() < 1e-9) {
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![
                    PointTwip::new(plot_x, py),
                    PointTwip::new(plot_x + plot_w, py),
                ],
                closed: false,
                stroke_twip: Twip(if tv.abs() < 1e-9 { 18 } else { 12 }),
                dash: DashPatternBits::SOLID,
                stroke_hex: if tv.abs() < 1e-9 {
                    "BFBFBF".to_string()
                } else {
                    "D9D9D9".to_string()
                },
            });
        }
        prims.push(ChartPrimitive::Text {
            x: Twip(plot_x - 85),
            baseline_y: Twip(py + 55),
            align: ChartTextAlign::Right,
            size_hps: HalfPt(18),
            bold: false,
            color_hex: "595959".to_string(),
            text: format_axis_number(tv),
        });
        tv += ax_step;
        guard += 1;
    }
}

fn emit_marker_symbol(
    pt: PointTwip,
    sym: MarkerSymbol,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    let r = 52i32;
    let poly = match sym {
        MarkerSymbol::None => return,
        MarkerSymbol::Square => vec![
            PointTwip::new(pt.x.0 - r, pt.y.0 - r),
            PointTwip::new(pt.x.0 + r, pt.y.0 - r),
            PointTwip::new(pt.x.0 + r, pt.y.0 + r),
            PointTwip::new(pt.x.0 - r, pt.y.0 + r),
        ],
        MarkerSymbol::Diamond => vec![
            PointTwip::new(pt.x.0, pt.y.0 - r - 12),
            PointTwip::new(pt.x.0 + r + 12, pt.y.0),
            PointTwip::new(pt.x.0, pt.y.0 + r + 12),
            PointTwip::new(pt.x.0 - r - 12, pt.y.0),
        ],
        MarkerSymbol::Triangle => vec![
            PointTwip::new(pt.x.0, pt.y.0 - r - 12),
            PointTwip::new(pt.x.0 + r + 10, pt.y.0 + r),
            PointTwip::new(pt.x.0 - r - 10, pt.y.0 + r),
        ],
        MarkerSymbol::Circle => {
            let mut v = Vec::with_capacity(12);
            for k in 0..12 {
                let ang = (k as f64) * std::f64::consts::TAU / 12.0;
                v.push(PointTwip::new(
                    pt.x.0 + ((r as f64) * ang.cos()).round() as i32,
                    pt.y.0 + ((r as f64) * ang.sin()).round() as i32,
                ));
            }
            v
        }
    };
    prims.push(ChartPrimitive::FillPolygon {
        points: poly,
        fill_hex: col.to_string(),
    });
}

fn catmull_rom_subdivide(pts: &[PointTwip]) -> Vec<PointTwip> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity((pts.len() - 1) * 10 + 1);
    let n = pts.len();
    for i in 0..(n - 1) {
        let p0 = pts[i.saturating_sub(1)];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = pts[(i + 2).min(n - 1)];
        for step in 0..10 {
            let t = (step as f64) / 10.0;
            let t2 = t * t;
            let t3 = t2 * t;
            let interp = |v0: i32, v1: i32, v2: i32, v3: i32| -> i32 {
                let f0 = v0 as f64;
                let f1 = v1 as f64;
                let f2 = v2 as f64;
                let f3 = v3 as f64;
                let val = 0.5
                    * ((2.0 * f1)
                        + (-f0 + f2) * t
                        + (2.0 * f0 - 5.0 * f1 + 4.0 * f2 - f3) * t2
                        + (-f0 + 3.0 * f1 - 3.0 * f2 + f3) * t3);
                val.round() as i32
            };
            out.push(PointTwip::new(
                interp(p0.x.0, p1.x.0, p2.x.0, p3.x.0),
                interp(p0.y.0, p1.y.0, p2.y.0, p3.y.0),
            ));
        }
    }
    if let Some(&last_pt) = pts.last() {
        out.push(last_pt);
    }
    out
}

fn lighten_hex(hex: &str, white_mix: f64) -> String {
    let h = hex.trim_start_matches('#');
    if h.len() < 6 {
        return "9DC3E6".to_string();
    }
    let mix = |c: u8| -> u8 {
        ((c as f64) * (1.0 - white_mix) + 255.0 * white_mix)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    let r = mix(u8::from_str_radix(&h[0..2], 16).unwrap_or(68));
    let g = mix(u8::from_str_radix(&h[2..4], 16).unwrap_or(114));
    let b = mix(u8::from_str_radix(&h[4..6], 16).unwrap_or(196));
    format!("{:02X}{:02X}{:02X}", r, g, b)
}

fn emit_legend(
    model: &ChartSpaceModel,
    w: i32,
    h: i32,
    plot_x: i32,
    plot_w: i32,
    prims: &mut Vec<ChartPrimitive>,
) {
    let entries = build_legend_entries(model);
    layout_and_emit_legend(model, &entries, w, h, plot_x, plot_w, prims);
}

#[allow(clippy::too_many_arguments)]
fn emit_scatter_trendlines(
    s_idx: usize,
    ser: &ChartSeries,
    xs_f: &[f64],
    pts: &[PointTwip],
    ax_x0: f64,
    ax_x1: f64,
    ax_y0: f64,
    ax_y1: f64,
    plot_aabb: AabbTwip,
    series_col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    let specs: Vec<TrendlineSpec> = if !ser.trendlines.is_empty() {
        ser.trendlines.clone()
    } else if ser.has_linear_trendline {
        vec![TrendlineSpec::default()]
    } else {
        return;
    };
    for (ti, spec) in specs.iter().enumerate() {
        let Some(fit) = fit_trendline(spec, xs_f, &ser.y_values) else {
            continue;
        };
        let tl_col = spec.color_hex.as_deref().unwrap_or(series_col);
        emit_single_scatter_trendline_curve(
            spec, &fit, ax_x0, ax_x1, ax_y0, ax_y1, plot_aabb, tl_col, prims,
        );
        let default_show = spec.kind == TrendlineKind::Linear;
        let show_eq = spec.disp_eq_override.unwrap_or(default_show);
        let show_r2 = spec.disp_r_sqr_override.unwrap_or(default_show);
        let eq_str = show_eq.then(|| fit.format_equation());
        let r2_str = show_r2.then(|| fit.format_r_squared()).flatten();
        if eq_str.is_some() || r2_str.is_some() {
            emit_trendline_callout(
                plot_aabb,
                pts,
                eq_str.as_deref(),
                r2_str.as_deref(),
                s_idx + ti,
                tl_col,
                prims,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_single_scatter_trendline_curve(
    spec: &TrendlineSpec,
    fit: &TrendlineFit,
    ax_x0: f64,
    ax_x1: f64,
    ax_y0: f64,
    ax_y1: f64,
    plot_aabb: AabbTwip,
    tl_col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    let span_x = (ax_x1 - ax_x0).max(1e-9);
    let span_y = (ax_y1 - ax_y0).max(1e-9);
    let (plot_w, plot_h) = (plot_aabb.width().0 as f64, plot_aabb.height().0 as f64);
    let mapped: Vec<PointTwip> = fit
        .sample_curve(spec.backward, spec.forward, 40)
        .into_iter()
        .map(|(xv, yv)| {
            let fx = ((xv - ax_x0) / span_x).clamp(0.0, 1.0);
            let fy = ((yv - ax_y0) / span_y).clamp(0.0, 1.0);
            PointTwip::new(
                plot_aabb.min_x.0 + (plot_w * fx).round() as i32,
                plot_aabb.max_y.0 - (plot_h * fy).round() as i32,
            )
        })
        .collect();
    if mapped.len() >= 2 {
        prims.push(ChartPrimitive::StrokePolyline {
            points: mapped,
            closed: false,
            stroke_twip: Twip(24),
            dash: spec.dash,
            stroke_hex: tl_col.to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clustered_column_and_scatter_ols_with_exact_bitboard_hit_testing() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    <c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Regional Revenue</a:t></a:r></a:p></c:rich></c:tx></c:title>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/>
        <c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>North</c:v></c:tx>
          <c:cat><c:strRef><c:strCache><c:ptCount val="4"/>
            <c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt>
            <c:pt idx="2"><c:v>Q3</c:v></c:pt><c:pt idx="3"><c:v>Q4</c:v></c:pt>
          </c:strCache></c:strRef></c:cat>
          <c:val><c:numRef><c:numCache><c:ptCount val="4"/>
            <c:pt idx="0"><c:v>4.2</c:v></c:pt><c:pt idx="1"><c:v>2.8</c:v></c:pt>
            <c:pt idx="2"><c:v>3.6</c:v></c:pt><c:pt idx="3"><c:v>4.5</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
        <c:ser>
          <c:idx val="1"/><c:order val="1"/>
          <c:tx><c:v>South</c:v></c:tx>
          <c:cat><c:strRef><c:strCache><c:ptCount val="4"/>
            <c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt>
            <c:pt idx="2"><c:v>Q3</c:v></c:pt><c:pt idx="3"><c:v>Q4</c:v></c:pt>
          </c:strCache></c:strRef></c:cat>
          <c:val><c:numRef><c:numCache><c:ptCount val="4"/>
            <c:pt idx="0"><c:v>2.4</c:v></c:pt><c:pt idx="1"><c:v>4.1</c:v></c:pt>
            <c:pt idx="2"><c:v>1.9</c:v></c:pt><c:pt idx="3"><c:v>3.1</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:barChart>
      <c:valAx><c:majorGridlines/></c:valAx>
    </c:plotArea>
    <c:legend><c:legendPos val="b"/></c:legend>
  </c:chart>
</c:chartSpace>"#;

        let model = parse_chart_space_xml(xml, &XmlLimits::default()).unwrap();
        assert_eq!(model.title.as_deref(), Some("Regional Revenue"));
        assert_eq!(model.plot_kind, ChartPlotKind::ColumnClustered);
        assert_eq!(model.series.len(), 2);

        let compiled = compile_chart_layout(&model, Twip(5400), Twip(3600));
        assert_eq!(compiled.hit_points.len(), 8);
        assert!(!compiled.primitives.is_empty());

        for hb in &compiled.hit_points {
            let cx = (hb.bounds.min_x.0 + hb.bounds.max_x.0) / 2;
            let cy = (hb.bounds.min_y.0 + hb.bounds.max_y.0) / 2;
            let pt = PointTwip::new(cx, cy);
            let h_fast = compiled.hit_test_local(pt).unwrap();
            let h_lin = compiled.hit_test_linear_baseline(pt).unwrap();
            assert_eq!(h_fast, h_lin);
            assert_eq!(h_fast.series_index, hb.series_index);
            assert_eq!(h_fast.point_index, hb.point_index);
        }

        let (a, b) = solve_linear_ols(&[1.0, 2.0, 3.0, 4.0], &[3.0, 5.0, 7.0, 9.0]).unwrap();
        assert!((a - 1.0).abs() < 1e-9);
        assert!((b - 2.0).abs() < 1e-9);
    }

    #[test]
    fn phase5_showcase_nice_axis_bar_and_scatter_ticks_match_word() {
        let (lo, hi, step) = compute_nice_axis(0.0, 510.0, 5);
        assert_eq!((lo, hi, step), (0.0, 600.0, 100.0));
        let (sx0, sx1, sxs) = compute_nice_axis(0.0, 200.0, 5);
        assert_eq!((sx0, sx1, sxs), (0.0, 200.0, 50.0));
        let (sy0, sy1, sys) = compute_nice_axis(0.0, 0.25, 5);
        assert!((sy0 - 0.0).abs() < 1e-9);
        assert!((sy1 - 0.25).abs() < 1e-9);
        assert!((sys - 0.05).abs() < 1e-9);
    }

    #[test]
    fn phase5_showcase_bold_title_scatter_r2_equation_and_trendline_legend() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    <c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Incremental Relayout Latency</a:t></a:r></a:p></c:rich></c:tx></c:title>
    <c:plotArea>
      <c:scatterChart>
        <c:scatterStyle val="lineMarker"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>Incremental Relayout (ms)</c:v></c:tx>
          <c:marker><c:symbol val="circle"/></c:marker>
          <c:trendline><c:trendlineType val="linear"/><c:dispEq val="1"/><c:dispRSqr val="1"/></c:trendline>
          <c:xVal><c:numRef><c:numCache><c:ptCount val="5"/>
            <c:pt idx="0"><c:v>40</c:v></c:pt><c:pt idx="1"><c:v>80</c:v></c:pt>
            <c:pt idx="2"><c:v>120</c:v></c:pt><c:pt idx="3"><c:v>160</c:v></c:pt>
            <c:pt idx="4"><c:v>200</c:v></c:pt>
          </c:numCache></c:numRef></c:xVal>
          <c:yVal><c:numRef><c:numCache><c:ptCount val="5"/>
            <c:pt idx="0"><c:v>0.13</c:v></c:pt><c:pt idx="1"><c:v>0.16</c:v></c:pt>
            <c:pt idx="2"><c:v>0.19</c:v></c:pt><c:pt idx="3"><c:v>0.22</c:v></c:pt>
            <c:pt idx="4"><c:v>0.25</c:v></c:pt>
          </c:numCache></c:numRef></c:yVal>
        </c:ser>
      </c:scatterChart>
      <c:valAx><c:majorGridlines/></c:valAx>
    </c:plotArea>
    <c:legend><c:legendPos val="b"/></c:legend>
  </c:chart>
</c:chartSpace>"#;
        let model = parse_chart_xml(xml, &XmlLimits::default()).unwrap();
        let compiled = compile_chart_layout(&model, Twip(8200), Twip(3450));
        let has_bold_title = compiled.primitives.iter().any(|p| {
            matches!(
                p, ChartPrimitive::Text { text, size_hps, bold: true, .. }
                if text == "Incremental Relayout Latency" && *size_hps == HalfPt(32)
            )
        });
        assert!(has_bold_title);
        let has_eq = compiled
            .primitives
            .iter()
            .any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text.starts_with("f(x) =")));
        let has_r2 = compiled
            .primitives
            .iter()
            .any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text.starts_with("R² =")));
        let has_tl_legend = compiled.primitives.iter().any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text == "Linear (Incremental Relayout (ms))"));
        assert!(has_eq && has_r2 && has_tl_legend);
        let entries = build_legend_entries(&model);
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0].swatch,
            LegendSwatchKind::Marker(MarkerSymbol::Circle)
        );
        assert_eq!(entries[1].swatch, LegendSwatchKind::DashedLine);
    }

    #[test]
    fn trendline_polynomial_qr_degree_2_to_6_exact_recovery() {
        let xs: Vec<f64> = (0..12).map(|i| 100.0 + (i as f64) * 2.5).collect();
        let ys_deg3: Vec<f64> = xs
            .iter()
            .map(|&x| 2.0 - 0.5 * x + 0.03 * x * x - 0.0002 * x.powi(3))
            .collect();
        let fit3 = fit_polynomial_qr(&xs, &ys_deg3, 3, None).unwrap();
        assert!(fit3.r_squared.unwrap() > 0.999999);
        assert!(
            (fit3.evaluate(112.5).unwrap()
                - (2.0 - 0.5 * 112.5 + 0.03 * 112.5 * 112.5 - 0.0002 * 112.5f64.powi(3)))
            .abs()
                < 1e-6
        );

        let xs6: Vec<f64> = (-5..=5).map(|i| i as f64).collect();
        let ys6: Vec<f64> = xs6
            .iter()
            .map(|&x| 1.0 + x - 0.5 * x.powi(2) + 0.1 * x.powi(4) - 0.005 * x.powi(6))
            .collect();
        let fit6 = fit_polynomial_qr(&xs6, &ys6, 6, None).unwrap();
        assert!(fit6.r_squared.unwrap() > 0.999999);
        assert!(fit6.rmse < 1e-6);
    }

    #[test]
    fn trendline_exponential_logarithmic_power_and_moving_average_fits() {
        let xs: [f64; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let y_exp: Vec<f64> = xs.iter().map(|&x| 2.5 * (0.4 * x).exp()).collect();
        let f_exp = fit_exponential(&xs, &y_exp, None).unwrap();
        assert!(f_exp.r_squared.unwrap() > 0.99999);
        assert!((f_exp.evaluate(7.0).unwrap() - 2.5 * (2.8f64).exp()).abs() < 1e-3);

        let y_log: Vec<f64> = xs.iter().map(|&x| 3.2 * x.ln() + 1.5).collect();
        let f_log = fit_logarithmic(&xs, &y_log).unwrap();
        assert!(f_log.r_squared.unwrap() > 0.999999);
        assert!((f_log.evaluate(10.0).unwrap() - (3.2 * 10.0f64.ln() + 1.5)).abs() < 1e-6);

        let y_pow: Vec<f64> = xs.iter().map(|&x| 1.8 * x.powf(1.5)).collect();
        let f_pow = fit_power(&xs, &y_pow).unwrap();
        assert!(f_pow.r_squared.unwrap() > 0.999999);
        assert!((f_pow.evaluate(4.0).unwrap() - 1.8 * 8.0).abs() < 1e-5);

        let f_ma = fit_moving_average(&xs, &[10.0, 20.0, 30.0, 40.0, 50.0, 60.0], 3).unwrap();
        assert_eq!(f_ma.moving_avg_points.len(), 4);
        assert!((f_ma.moving_avg_points[0].1 - 20.0).abs() < 1e-9);
        assert!((f_ma.moving_avg_points[3].1 - 50.0).abs() < 1e-9);
    }

    #[test]
    fn trendline_ols_with_r2_forced_intercept_and_forecast_extrapolation() {
        let xs = [40.0, 80.0, 120.0, 160.0, 200.0];
        let ys = [0.13, 0.16, 0.19, 0.22, 0.25];
        let reg = compute_linear_regression_with_r2(&xs, &ys).unwrap();
        assert!((reg.slope - 0.00075).abs() < 1e-9);
        assert!((reg.intercept - 0.10).abs() < 1e-9);
        assert!((reg.r_squared - 1.0).abs() < 1e-9);
        let forced = solve_linear_ols_forced_intercept(&xs, &ys, 0.0).unwrap();
        assert_eq!(forced.intercept, 0.0);
        let spec = TrendlineSpec {
            forward: 40.0,
            backward: 20.0,
            ..TrendlineSpec::default()
        };
        let fit = fit_trendline(&spec, &xs, &ys).unwrap();
        let pts = fit.sample_curve(spec.backward, spec.forward, 2);
        assert!((pts[0].0 - 20.0).abs() < 1e-9);
        assert!((pts[1].0 - 240.0).abs() < 1e-9);
        assert!((pts[1].1 - 0.28).abs() < 1e-9);
    }

    #[test]
    fn extended_wilkinson_and_logarithmic_axes_resolve_cleanly() {
        let w = extended_wilkinson_ticks(3.0, 97.0, 5, true);
        assert!(w.min <= 3.0 && w.max >= 97.0);
        assert!(w.ticks.len() >= 4 && w.ticks.len() <= 10);
        let log_cfg = AxisConfig {
            scale: AxisScaleKind::Logarithmic { base: 10.0 },
            ..AxisConfig::default()
        };
        let resolved = resolve_value_axis(1.5, 950.0, 4, &log_cfg);
        assert_eq!(resolved.major_ticks, vec![1.0, 10.0, 100.0, 1000.0]);
        assert!((resolved.value_to_fraction(10.0) - (1.0 / 3.0)).abs() < 1e-6);
        let log2 = resolve_logarithmic_axis(1.0, 16.0, 2.0, &log_cfg);
        assert_eq!(log2.major_ticks, vec![1.0, 2.0, 4.0, 8.0, 16.0]);
    }

    #[test]
    fn date_axis_serial_conversion_grouping_and_number_formats() {
        let d = excel_serial_to_date(45292.0).unwrap();
        assert_eq!(
            d,
            CalendarDate {
                year: 2024,
                month: 1,
                day: 1
            }
        );
        let labels = vec![
            "2024-01-05".into(),
            "2024-01-20".into(),
            "2024-02-10".into(),
            "2024-03-01".into(),
        ];
        let (unit, grouped_keys, grouped_vals) =
            group_date_categories(&labels, &[10.0, 15.0, 20.0, 30.0], None).unwrap();
        assert_eq!(unit, DateAxisUnit::Months);
        assert_eq!(grouped_keys, vec!["2024-01", "2024-02", "2024-03"]);
        assert_eq!(grouped_vals, vec![25.0, 20.0, 30.0]);

        assert_eq!(
            ChartNumberFormat::parse(Some("$#,##0.00")).format_value(1234.5),
            "$1,234.50"
        );
        assert_eq!(
            ChartNumberFormat::parse(Some("0.0%")).format_value(0.256),
            "25.6%"
        );
        assert_eq!(
            ChartNumberFormat::parse(Some("0.00E+00")).format_value(1500.0),
            "1.50E3"
        );
        assert_eq!(
            ChartNumberFormat::parse(Some("$#,##0;($#,##0)")).format_value(-4200.0),
            "($4,200)"
        );
    }

    #[test]
    fn bubble_chart_area_scaling_and_overlap_collision_detection() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart><c:plotArea><c:bubbleChart><c:bubbleScale val="120"/>
            <c:ser><c:tx><c:v>Portfolio</c:v></c:tx>
              <c:xVal><c:numRef><c:numCache>
                <c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>12</c:v></c:pt><c:pt idx="2"><c:v>80</c:v></c:pt>
              </c:numCache></c:numRef></c:xVal>
              <c:yVal><c:numRef><c:numCache>
                <c:pt idx="0"><c:v>20</c:v></c:pt><c:pt idx="1"><c:v>22</c:v></c:pt><c:pt idx="2"><c:v>75</c:v></c:pt>
              </c:numCache></c:numRef></c:yVal>
              <c:bubbleSize><c:numRef><c:numCache>
                <c:pt idx="0"><c:v>100</c:v></c:pt><c:pt idx="1"><c:v>81</c:v></c:pt><c:pt idx="2"><c:v>25</c:v></c:pt>
              </c:numCache></c:numRef></c:bubbleSize>
            </c:ser>
          </c:bubbleChart></c:plotArea></c:chart>
        </c:chartSpace>"#;
        let model = parse_chart_xml(xml, &XmlLimits::default()).unwrap();
        assert_eq!(model.plot_kind, ChartPlotKind::Bubble);
        let mut prims = Vec::new();
        let mut hits = Vec::new();
        let rect = PlotRect {
            x: 640,
            y: 300,
            w: 5000,
            h: 2800,
        };
        let dom = AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, Twip(6400), Twip(3600));
        let report = compile_bubble_chart(&model, rect, dom, &mut prims, &mut hits);
        assert_eq!(report.circles.len(), 3);
        assert!(report.circles[0].radius_twip > report.circles[2].radius_twip);
        assert!(!report.overlaps.is_empty());
        assert_eq!(hits.len(), 3);
    }

    #[test]
    fn radar_and_stock_ohlc_charts_parse_and_compile() {
        let radar_xml =
            br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart><c:plotArea><c:radarChart><c:radarStyle val="filled"/>
            <c:ser><c:tx><c:v>Engine A</c:v></c:tx>
              <c:cat><c:strRef><c:strCache>
                <c:pt idx="0"><c:v>Speed</c:v></c:pt><c:pt idx="1"><c:v>Memory</c:v></c:pt>
                <c:pt idx="2"><c:v>Parity</c:v></c:pt><c:pt idx="3"><c:v>Safety</c:v></c:pt>
                <c:pt idx="4"><c:v>Coverage</c:v></c:pt>
              </c:strCache></c:strRef></c:cat>
              <c:val><c:numRef><c:numCache>
                <c:pt idx="0"><c:v>95</c:v></c:pt><c:pt idx="1"><c:v>88</c:v></c:pt>
                <c:pt idx="2"><c:v>92</c:v></c:pt><c:pt idx="3"><c:v>100</c:v></c:pt>
                <c:pt idx="4"><c:v>84</c:v></c:pt>
              </c:numCache></c:numRef></c:val>
            </c:ser>
          </c:radarChart></c:plotArea></c:chart>
        </c:chartSpace>"#;
        let radar = parse_chart_xml(radar_xml, &XmlLimits::default()).unwrap();
        assert_eq!(radar.plot_kind, ChartPlotKind::Radar);
        assert_eq!(radar.radar_style, RadarStyle::Filled);
        let rc = compile_chart_layout(&radar, Twip(5400), Twip(4200));
        assert_eq!(rc.hit_points.len(), 5);

        let stock_xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart><c:plotArea><c:stockChart>
            <c:ser><c:tx><c:v>Open</c:v></c:tx><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>100</c:v></c:pt><c:pt idx="1"><c:v>108</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
            <c:ser><c:tx><c:v>High</c:v></c:tx><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>112</c:v></c:pt><c:pt idx="1"><c:v>115</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
            <c:ser><c:tx><c:v>Low</c:v></c:tx><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>96</c:v></c:pt><c:pt idx="1"><c:v>101</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
            <c:ser><c:tx><c:v>Close</c:v></c:tx><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>109</c:v></c:pt><c:pt idx="1"><c:v>103</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
          </c:stockChart></c:plotArea></c:chart>
        </c:chartSpace>"#;
        let stock = parse_chart_xml(stock_xml, &XmlLimits::default()).unwrap();
        assert_eq!(stock.plot_kind, ChartPlotKind::StockOhlc);
        let sc = compile_chart_layout(&stock, Twip(5400), Twip(3600));
        assert_eq!(sc.hit_points.len(), 2);
        assert!(sc.hit_points[0].label.contains("O:100"));
    }

    #[test]
    fn waterfall_funnel_and_box_whisker_chartex_compile_with_statistics() {
        let wf_xml = br#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex">
          <cx:chartData><cx:data id="0">
            <cx:strDim type="cat"><cx:lvl ptCount="4"><cx:pt idx="0">Start</cx:pt><cx:pt idx="1">Sales</cx:pt><cx:pt idx="2">Costs</cx:pt><cx:pt idx="3">Net</cx:pt></cx:lvl></cx:strDim>
            <cx:numDim type="val"><cx:lvl ptCount="4"><cx:pt idx="0">100</cx:pt><cx:pt idx="1">60</cx:pt><cx:pt idx="2">-35</cx:pt><cx:pt idx="3">125</cx:pt></cx:lvl></cx:numDim>
          </cx:data></cx:chartData>
          <cx:chart><cx:plotArea><cx:plotAreaRegion>
            <cx:series layoutId="waterfall"><cx:dataId val="0"/><cx:layoutPr><cx:subtotals><cx:idx val="3"/></cx:subtotals></cx:layoutPr></cx:series>
          </cx:plotAreaRegion></cx:plotArea></cx:chart>
        </cx:chartSpace>"#;
        let wf = parse_chart_xml(wf_xml, &XmlLimits::default()).unwrap();
        assert_eq!(wf.plot_kind, ChartPlotKind::Waterfall);
        let wfc = compile_chart_layout(&wf, Twip(6000), Twip(3600));
        assert_eq!(wfc.hit_points.len(), 4);
        assert!(wfc.primitives.iter().any(|p| matches!(p, ChartPrimitive::StrokePolyline { dash, .. } if *dash == DashPatternBits::DASH)));

        let fn_xml = br#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex">
          <cx:chartData><cx:data id="0">
            <cx:strDim type="cat"><cx:lvl ptCount="3"><cx:pt idx="0">Visits</cx:pt><cx:pt idx="1">Signups</cx:pt><cx:pt idx="2">Paid</cx:pt></cx:lvl></cx:strDim>
            <cx:numDim type="val"><cx:lvl ptCount="3"><cx:pt idx="0">1000</cx:pt><cx:pt idx="1">250</cx:pt><cx:pt idx="2">50</cx:pt></cx:lvl></cx:numDim>
          </cx:data></cx:chartData>
          <cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="funnel"><cx:dataId val="0"/></cx:series></cx:plotAreaRegion></cx:plotArea></cx:chart>
        </cx:chartSpace>"#;
        let fn_m = parse_chart_xml(fn_xml, &XmlLimits::default()).unwrap();
        assert_eq!(fn_m.plot_kind, ChartPlotKind::Funnel);
        let fnc = compile_chart_layout(&fn_m, Twip(6000), Twip(3600));
        assert!(fnc
            .primitives
            .iter()
            .any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text.contains("25%"))));

        let stats = compute_descriptive_stats(
            &[10.0, 12.0, 13.0, 14.0, 15.0, 16.0, 18.0, 45.0],
            QuartileMethod::Inclusive,
        )
        .unwrap();
        assert_eq!(stats.outliers, vec![45.0]);
        assert!(stats.whisker_high <= 18.0);
    }

    #[test]
    fn combo_chart_dual_axis_and_error_bars_and_label_collision_nudging() {
        let combo_xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart><c:plotArea>
            <c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
              <c:ser><c:tx><c:v>Revenue</c:v></c:tx>
                <c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strCache></c:strRef></c:cat>
                <c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>200</c:v></c:pt><c:pt idx="1"><c:v>320</c:v></c:pt></c:numCache></c:numRef></c:val>
              </c:ser><c:axId val="10"/><c:axId val="20"/>
            </c:barChart>
            <c:lineChart>
              <c:ser><c:tx><c:v>Margin %</c:v></c:tx>
                <c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>18</c:v></c:pt><c:pt idx="1"><c:v>24</c:v></c:pt></c:numCache></c:numRef></c:val>
              </c:ser><c:axId val="10"/><c:axId val="30"/>
            </c:lineChart>
            <c:valAx><c:axId val="20"/><c:axPos val="l"/><c:majorGridlines/><c:crossAx val="10"/></c:valAx>
            <c:valAx><c:axId val="30"/><c:axPos val="r"/><c:crossAx val="10"/></c:valAx>
          </c:plotArea><c:legend><c:legendPos val="b"/></c:legend></c:chart>
        </c:chartSpace>"#;
        let model = parse_chart_xml(combo_xml, &XmlLimits::default()).unwrap();
        assert_eq!(model.plot_kind, ChartPlotKind::Combo);
        assert_eq!(model.series[0].axis_group, 0);
        assert_eq!(model.series[1].axis_group, 1);
        let compiled = compile_chart_layout(&model, Twip(7200), Twip(4000));
        assert_eq!(compiled.hit_points.len(), 4);

        let eb = ErrorBarSpec {
            direction: ErrorBarDirection::Y,
            bar_type: ErrorBarType::Both,
            value_type: ErrorBarValueType::Percentage(10.0),
            no_end_cap: false,
            color_hex: None,
        };
        let deltas = compute_error_bar_deltas(&eb, &[50.0, 100.0]);
        assert!((deltas[0].0 - 5.0).abs() < 1e-9 && (deltas[1].1 - 10.0).abs() < 1e-9);

        let clip = AabbTwip::from_xywh(Twip(0), Twip(0), Twip(4000), Twip(2000));
        let cands = vec![
            DataLabelCandidate {
                anchor: PointTwip::new(1000, 1000),
                text: "120.5".into(),
                size_hps: HalfPt(18),
                bold: false,
                color_hex: "333333".into(),
                placement: DataLabelPlacement::Above,
                priority: 1,
            },
            DataLabelCandidate {
                anchor: PointTwip::new(1020, 1000),
                text: "121.0".into(),
                size_hps: HalfPt(18),
                bold: false,
                color_hex: "333333".into(),
                placement: DataLabelPlacement::Above,
                priority: 1,
            },
        ];
        let placed = resolve_data_label_collisions(&cands, clip, 16);
        assert_eq!(placed.len(), 2);
        let separated = placed[0].bounds.max_y.0 <= placed[1].bounds.min_y.0
            || placed[1].bounds.max_y.0 <= placed[0].bounds.min_y.0
            || placed[0].bounds.max_x.0 <= placed[1].bounds.min_x.0
            || placed[1].bounds.max_x.0 <= placed[0].bounds.min_x.0;
        assert!(separated);
    }

    #[test]
    fn box_whisker_chartex_multi_group_layout_and_axis_registry() {
        let bx_xml = br#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex">
          <cx:chartData><cx:data id="0">
            <cx:strDim type="cat"><cx:lvl ptCount="8">
              <cx:pt idx="0">A</cx:pt><cx:pt idx="1">A</cx:pt><cx:pt idx="2">A</cx:pt><cx:pt idx="3">A</cx:pt>
              <cx:pt idx="4">B</cx:pt><cx:pt idx="5">B</cx:pt><cx:pt idx="6">B</cx:pt><cx:pt idx="7">B</cx:pt>
            </cx:lvl></cx:strDim>
            <cx:numDim type="val"><cx:lvl ptCount="8">
              <cx:pt idx="0">10</cx:pt><cx:pt idx="1">20</cx:pt><cx:pt idx="2">30</cx:pt><cx:pt idx="3">40</cx:pt>
              <cx:pt idx="4">15</cx:pt><cx:pt idx="5">25</cx:pt><cx:pt idx="6">35</cx:pt><cx:pt idx="7">95</cx:pt>
            </cx:lvl></cx:numDim>
          </cx:data></cx:chartData>
          <cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId="boxWhisker"><cx:dataId val="0"/></cx:series></cx:plotAreaRegion></cx:plotArea></cx:chart>
        </cx:chartSpace>"#;
        let model = parse_chart_xml(bx_xml, &XmlLimits::default()).unwrap();
        assert_eq!(model.plot_kind, ChartPlotKind::BoxWhisker);
        let compiled = compile_chart_layout(&model, Twip(6000), Twip(3600));
        assert_eq!(compiled.hit_points.len(), 2);

        let a1 = AxisConfig {
            ax_id: 1,
            position: AxisPosition::Bottom,
            ..AxisConfig::default()
        };
        let a2 = AxisConfig {
            ax_id: 2,
            position: AxisPosition::Left,
            ..AxisConfig::default()
        };
        let a3 = AxisConfig {
            ax_id: 3,
            position: AxisPosition::Right,
            ..AxisConfig::default()
        };
        let reg = build_axis_pair_registry(&[a1, a2, a3], &[1, 2], &[1, 3]);
        assert_eq!(reg.primary_x.unwrap().ax_id, 1);
        assert_eq!(reg.primary_y.unwrap().ax_id, 2);
        assert_eq!(reg.secondary_y.unwrap().ax_id, 3);
    }

    #[test]
    fn error_bars_xml_parsing_and_std_dev_and_custom_variants() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart><c:plotArea><c:scatterChart><c:ser>
            <c:tx><c:v>Measured</c:v></c:tx>
            <c:errBars><c:errDir val="y"/><c:errBarType val="both"/><c:errValType val="stdErr"/></c:errBars>
            <c:errBars><c:errDir val="x"/><c:errBarType val="plus"/><c:errValType val="fixedVal"/><c:val val="5"/></c:errBars>
            <c:xVal><c:numRef><c:numCache><c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt><c:pt idx="2"><c:v>30</c:v></c:pt></c:numCache></c:numRef></c:xVal>
            <c:yVal><c:numRef><c:numCache><c:pt idx="0"><c:v>5</c:v></c:pt><c:pt idx="1"><c:v>15</c:v></c:pt><c:pt idx="2"><c:v>25</c:v></c:pt></c:numCache></c:numRef></c:yVal>
          </c:ser></c:scatterChart></c:plotArea></c:chart>
        </c:chartSpace>"#;
        let model = parse_chart_xml(xml, &XmlLimits::default()).unwrap();
        assert_eq!(model.series[0].error_bars.len(), 2);
        let compiled = compile_chart_layout(&model, Twip(6400), Twip(3600));
        let stroke_count = compiled
            .primitives
            .iter()
            .filter(|p| matches!(p, ChartPrimitive::StrokePolyline { .. }))
            .count();
        assert!(stroke_count >= 12);
    }

    #[test]
    fn linear_system_pivoted_solver_handles_row_swaps_and_singular_matrices() {
        let a = vec![
            vec![0.0, 2.0, 1.0],
            vec![1.0, -2.0, -3.0],
            vec![-1.0, 1.0, 2.0],
        ];
        let b = vec![-8.0, 0.0, 3.0];
        let x = solve_linear_system_pivoted(&a, &b).unwrap();
        assert!((x[0] + 4.0).abs() < 1e-9);
        assert!((x[1] + 5.0).abs() < 1e-9);
        assert!((x[2] - 2.0).abs() < 1e-9);
        let singular = vec![vec![1.0, 2.0], vec![2.0, 4.0]];
        assert!(solve_linear_system_pivoted(&singular, &[3.0, 6.0]).is_none());
    }

    #[test]
    fn trendline_xml_parser_supports_poly_exp_log_power_and_moving_avg() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart><c:plotArea><c:scatterChart><c:ser>
            <c:tx><c:v>Curve</c:v></c:tx>
            <c:trendline><c:trendlineType val="poly"/><c:order val="4"/><c:forward val="2"/><c:dispEq val="1"/><c:dispRSqr val="1"/></c:trendline>
            <c:trendline><c:trendlineType val="movingAvg"/><c:period val="3"/></c:trendline>
            <c:xVal><c:numRef><c:numCache><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt><c:pt idx="2"><c:v>3</c:v></c:pt><c:pt idx="3"><c:v>4</c:v></c:pt><c:pt idx="4"><c:v>5</c:v></c:pt></c:numCache></c:numRef></c:xVal>
            <c:yVal><c:numRef><c:numCache><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>16</c:v></c:pt><c:pt idx="2"><c:v>81</c:v></c:pt><c:pt idx="3"><c:v>256</c:v></c:pt><c:pt idx="4"><c:v>625</c:v></c:pt></c:numCache></c:numRef></c:yVal>
          </c:ser></c:scatterChart></c:plotArea><c:legend><c:legendPos val="b"/></c:legend></c:chart>
        </c:chartSpace>"#;
        let model = parse_chart_xml(xml, &XmlLimits::default()).unwrap();
        assert_eq!(model.series[0].trendlines.len(), 2);
        assert_eq!(
            model.series[0].trendlines[0].kind,
            TrendlineKind::Polynomial { order: 4 }
        );
        assert_eq!(
            model.series[0].trendlines[1].kind,
            TrendlineKind::MovingAverage { period: 3 }
        );
        let compiled = compile_chart_layout(&model, Twip(7000), Twip(4000));
        assert!(compiled
            .primitives
            .iter()
            .any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text.contains("x^4"))));
    }

    #[test]
    fn scatter_trendline_explicit_hide_eq_suppresses_callout_and_keeps_legend() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart><c:plotArea><c:scatterChart><c:ser>
            <c:tx><c:v>Latency</c:v></c:tx>
            <c:trendline><c:trendlineType val="linear"/><c:dispEq val="0"/><c:dispRSqr val="0"/></c:trendline>
            <c:xVal><c:numRef><c:numCache><c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt><c:pt idx="2"><c:v>30</c:v></c:pt></c:numCache></c:numRef></c:xVal>
            <c:yVal><c:numRef><c:numCache><c:pt idx="0"><c:v>2</c:v></c:pt><c:pt idx="1"><c:v>4</c:v></c:pt><c:pt idx="2"><c:v>6</c:v></c:pt></c:numCache></c:numRef></c:yVal>
          </c:ser></c:scatterChart></c:plotArea><c:legend><c:legendPos val="r"/></c:legend></c:chart>
        </c:chartSpace>"#;
        let model = parse_chart_xml(xml, &XmlLimits::default()).unwrap();
        let compiled = compile_chart_layout(&model, Twip(6400), Twip(3600));
        assert!(!compiled
            .primitives
            .iter()
            .any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text.starts_with("f(x) ="))));
        assert!(compiled
            .primitives
            .iter()
            .any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text == "Linear (Latency)")));
    }

    #[test]
    fn axis_orientation_reversed_and_minor_gridlines_and_titles_emit() {
        let cfg = AxisConfig {
            orientation: AxisOrientation::MaxMin,
            show_minor_gridlines: true,
            major_tick_mark: TickMarkPos::Cross,
            minor_tick_mark: TickMarkPos::Inside,
            title: Some("Latency (ms)".to_string()),
            num_fmt_code: Some("0.0".to_string()),
            ..AxisConfig::default()
        };
        let resolved = resolve_value_axis(0.0, 100.0, 5, &cfg);
        assert!((resolved.value_to_fraction(0.0) - 1.0).abs() < 1e-9);
        assert!((resolved.value_to_fraction(100.0) - 0.0).abs() < 1e-9);
        let mut prims = Vec::new();
        emit_vertical_axis_primitives(600, 400, 4000, 2400, &resolved, &cfg, false, &mut prims);
        assert!(prims
            .iter()
            .any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text == "Latency (ms)")));
        assert!(prims.iter().any(|p| matches!(p, ChartPrimitive::StrokePolyline { dash, .. } if *dash == DashPatternBits::DOT)));
    }

    #[test]
    fn legend_horizontal_wrapping_splits_long_entries_across_rows() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>
            <c:ser><c:tx><c:v>North America Enterprise Revenue</c:v></c:tx><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>10</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
            <c:ser><c:tx><c:v>Europe Middle East Africa Revenue</c:v></c:tx><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>20</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
            <c:ser><c:tx><c:v>Asia Pacific Growth Segment</c:v></c:tx><c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>30</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
          </c:barChart></c:plotArea><c:legend><c:legendPos val="b"/></c:legend></c:chart>
        </c:chartSpace>"#;
        let model = parse_chart_xml(xml, &XmlLimits::default()).unwrap();
        let compiled = compile_chart_layout(&model, Twip(4200), Twip(3200));
        let mut legend_ys: Vec<i32> = compiled
            .primitives
            .iter()
            .filter_map(|p| match p {
                ChartPrimitive::Text {
                    baseline_y, text, ..
                } if text.contains("Revenue") || text.contains("Segment") => Some(baseline_y.0),
                _ => None,
            })
            .collect();
        legend_ys.sort_unstable();
        legend_ys.dedup();
        assert!(legend_ys.len() >= 2);
    }

    #[test]
    fn error_bar_custom_and_std_dev_and_leader_line_emission() {
        let custom = ErrorBarSpec {
            direction: ErrorBarDirection::Y,
            bar_type: ErrorBarType::Both,
            value_type: ErrorBarValueType::Custom {
                plus: vec![2.0, 4.0],
                minus: vec![1.0, 3.0],
            },
            no_end_cap: true,
            color_hex: Some("AA0000".to_string()),
        };
        assert_eq!(
            compute_error_bar_deltas(&custom, &[10.0, 20.0]),
            vec![(2.0, 1.0), (4.0, 3.0)]
        );
        let sd = ErrorBarSpec {
            direction: ErrorBarDirection::Y,
            bar_type: ErrorBarType::Plus,
            value_type: ErrorBarValueType::StdDev(2.0),
            no_end_cap: false,
            color_hex: None,
        };
        let d_sd = compute_error_bar_deltas(&sd, &[10.0, 14.0, 18.0]);
        assert!((d_sd[0].0 - 8.0).abs() < 1e-9 && d_sd[0].1 == 0.0);

        let mut prims = Vec::new();
        let placed = vec![PlacedDataLabel {
            anchor: PointTwip::new(500, 500),
            bounds: AabbTwip::from_xywh(Twip(900), Twip(800), Twip(300), Twip(160)),
            text_x: Twip(1050),
            baseline_y: Twip(910),
            align: ChartTextAlign::Center,
            size_hps: HalfPt(16),
            bold: false,
            color_hex: "333333".to_string(),
            text: "42".to_string(),
            needs_leader: true,
        }];
        emit_data_labels_with_leaders(&placed, true, 120, &mut prims);
        assert!(prims
            .iter()
            .any(|p| matches!(p, ChartPrimitive::StrokePolyline { .. })));
    }
}
