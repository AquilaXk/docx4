// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust spec-compliant ECMA-376 DrawingML ChartML (`c:chartSpace` / `word/charts/chart*.xml`)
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
    compile_radar_chart, compile_stock_chart, compile_sunburst_chart, compile_waterfall_chart,
    BubbleCircleMeta, BubbleCollisionReport, BubbleOverlapPair, PlotRect, RadarStyle,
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
use docx4_xml::parse_xml_bytes;

pub const OFFICE_ACCENT_HEX: [&str; 6] =
    ["5B9BD5", "ED7D31", "A5A5A5", "FFC000", "4472C4", "70AD47"];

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
    Sunburst,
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
    /// Multi-level hierarchical categories (outermost to innermost) for ChartEx Sunburst/Treemap.
    pub category_levels: Vec<Vec<String>>,
    pub x_values: Vec<f64>,
    pub y_values: Vec<f64>,
    pub fill_hex: Option<String>,
    pub fill_scheme_clr: Option<String>,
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
    pub title_size_hps: Option<HalfPt>,
    pub title_bold: Option<bool>,
    pub title_color_hex: Option<String>,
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

pub mod compiler;
pub mod parser;
pub use compiler::{
    compile_chart_layout, compile_chart_layout_with_theme, compute_auto_chart_axis,
    compute_nice_axis, format_axis_number, solve_linear_ols,
};
pub use parser::{
    parse_chart_space_element, parse_chart_space_xml, parse_chart_xml, scheme_accent_to_default_hex,
};

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_xml::XmlLimits;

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

    #[test]
    fn horiz_bar_chart_default_title_orientation_legend_and_scatter_auto_axes() {
        let bar_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    <c:title><c:overlay val="0"/></c:title>
    <c:autoTitleDeleted val="0"/>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="bar"/>
        <c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>Series 1</c:v></c:tx>
          <c:spPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></c:spPr>
          <c:cat><c:strRef><c:strCache><c:ptCount val="2"/>
            <c:pt idx="0"><c:v>Category 1</c:v></c:pt><c:pt idx="1"><c:v>Category 4</c:v></c:pt>
          </c:strCache></c:strRef></c:cat>
          <c:val><c:numRef><c:numCache><c:ptCount val="2"/>
            <c:pt idx="0"><c:v>4.3</c:v></c:pt><c:pt idx="1"><c:v>4.5</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
        <c:ser>
          <c:idx val="1"/><c:order val="1"/>
          <c:tx><c:v>Series 3</c:v></c:tx>
          <c:spPr><a:solidFill><a:schemeClr val="accent3"/></a:solidFill></c:spPr>
          <c:cat><c:strRef><c:strCache><c:ptCount val="2"/>
            <c:pt idx="0"><c:v>Category 1</c:v></c:pt><c:pt idx="1"><c:v>Category 4</c:v></c:pt>
          </c:strCache></c:strRef></c:cat>
          <c:val><c:numRef><c:numCache><c:ptCount val="2"/>
            <c:pt idx="0"><c:v>2</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:barChart>
      <c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="l"/><c:crossAx val="2"/></c:catAx>
      <c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="b"/><c:majorGridlines/><c:crossAx val="1"/></c:valAx>
    </c:plotArea>
    <c:legend><c:legendPos val="b"/></c:legend>
  </c:chart>
</c:chartSpace>"#;
        let model = parse_chart_space_xml(bar_xml, &XmlLimits::default()).unwrap();
        assert_eq!(model.title.as_deref(), Some("Chart Title"));
        let entries = build_legend_entries(&model);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].label, "Series 3");
        assert_eq!(entries[1].label, "Series 1");
        assert_eq!(entries[1].color_hex, "5B9BD5");

        let compiled = compile_chart_layout(&model, Twip(7200), Twip(4200));
        let cat1_y = compiled
            .primitives
            .iter()
            .find_map(|p| match p {
                ChartPrimitive::Text {
                    text, baseline_y, ..
                } if text == "Category 1" => Some(baseline_y.0),
                _ => None,
            })
            .unwrap();
        let cat4_y = compiled
            .primitives
            .iter()
            .find_map(|p| match p {
                ChartPrimitive::Text {
                    text, baseline_y, ..
                } if text == "Category 4" => Some(baseline_y.0),
                _ => None,
            })
            .unwrap();
        assert!(cat4_y < cat1_y, "Category 4 must sit above Category 1");
        let has_tick_6 = compiled
            .primitives
            .iter()
            .any(|p| matches!(p, ChartPrimitive::Text { text, .. } if text == "6"));
        assert!(has_tick_6, "value axis max=5 should add headroom tick 6");

        let (sx0, sx1, sxs) = compute_auto_chart_axis(40.0, 200.0, 8, true, true);
        assert_eq!((sx0, sx1, sxs), (20.0, 220.0, 20.0));
        let (sy0, sy1, sys) = compute_auto_chart_axis(0.13, 0.25, 5, false, true);
        assert!((sy0 - 0.0).abs() < 1e-9);
        assert!((sy1 - 0.30).abs() < 1e-9);
        assert!((sys - 0.05).abs() < 1e-9);
    }
}
