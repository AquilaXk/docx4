//! Error bars, 2D AABB overlap-avoiding data labels with callout leader lines,
//! non-overlapping trendline equation callouts, and rich multi-row legend layout.

use docx4_units::{AabbTwip, DashPatternBits, HalfPt, PointTwip, Twip};
use docx4_xml::XmlElement;

use crate::axis_scale::{AxisOrientation, AxisScaleKind};
use crate::trendline_stats::{compute_descriptive_stats, QuartileMethod, TrendlineFit};
use crate::{
    scheme_accent_to_default_hex, ChartPlotKind, ChartPrimitive, ChartSeries, ChartSpaceModel,
    ChartTextAlign, LegendPos, MarkerSymbol, OFFICE_ACCENT_HEX,
};

/// Orientation of OOXML `<c:errBars>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorBarDirection {
    X,
    Y,
}

/// Directionality of error bars relative to each data point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorBarType {
    Both,
    Plus,
    Minus,
}

/// Magnitude computation mode for OOXML `<c:errValType>`.
#[derive(Debug, Clone, PartialEq)]
pub enum ErrorBarValueType {
    Fixed(f64),
    Percentage(f64),
    StdDev(f64),
    StdErr,
    Custom { plus: Vec<f64>, minus: Vec<f64> },
}

/// Parsed `<c:errBars>` specification attached to a chart series.
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorBarSpec {
    pub direction: ErrorBarDirection,
    pub bar_type: ErrorBarType,
    pub value_type: ErrorBarValueType,
    pub no_end_cap: bool,
    pub color_hex: Option<String>,
}

impl Default for ErrorBarSpec {
    fn default() -> Self {
        Self {
            direction: ErrorBarDirection::Y,
            bar_type: ErrorBarType::Both,
            value_type: ErrorBarValueType::Fixed(1.0),
            no_end_cap: false,
            color_hex: None,
        }
    }
}

/// Preferred relative placement of a data label around its anchor point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataLabelPlacement {
    Above,
    Below,
    Left,
    Right,
    Center,
}

/// Candidate data label prior to 2D AABB collision resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct DataLabelCandidate {
    pub anchor: PointTwip,
    pub text: String,
    pub size_hps: HalfPt,
    pub bold: bool,
    pub color_hex: String,
    pub placement: DataLabelPlacement,
    pub priority: u16,
}

/// Resolved data label after overlap-avoidance nudging, with optional leader line metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedDataLabel {
    pub anchor: PointTwip,
    pub bounds: AabbTwip,
    pub text_x: Twip,
    pub baseline_y: Twip,
    pub align: ChartTextAlign,
    pub size_hps: HalfPt,
    pub bold: bool,
    pub color_hex: String,
    pub text: String,
    pub needs_leader: bool,
}

/// Visual swatch style emitted beside a legend label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendSwatchKind {
    Rect,
    SolidLine,
    DashedLine,
    Marker(MarkerSymbol),
    LineWithMarker(MarkerSymbol),
}

/// Single legend item produced for a series, pie slice, or fitted trendline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendEntry {
    pub label: String,
    pub color_hex: String,
    pub swatch: LegendSwatchKind,
    pub is_trendline: bool,
}

/// Parses an OOXML `<c:errBars>` element into an `ErrorBarSpec`.
pub fn parse_err_bars_element(el: &XmlElement) -> ErrorBarSpec {
    let mut spec = ErrorBarSpec::default();
    let mut raw_val_type = "fixedVal";
    let mut numeric_val = 1.0f64;
    let mut custom_plus = Vec::new();
    let mut custom_minus = Vec::new();
    for c in el.child_elements() {
        apply_err_bar_child(
            c,
            &mut spec,
            &mut raw_val_type,
            &mut numeric_val,
            &mut custom_plus,
            &mut custom_minus,
        );
    }
    spec.value_type = match raw_val_type {
        "percentage" => ErrorBarValueType::Percentage(numeric_val),
        "stdDev" => ErrorBarValueType::StdDev(numeric_val.max(0.5)),
        "stdErr" => ErrorBarValueType::StdErr,
        "cust" => ErrorBarValueType::Custom {
            plus: custom_plus,
            minus: custom_minus,
        },
        _ => ErrorBarValueType::Fixed(numeric_val),
    };
    spec
}

fn apply_err_bar_child<'a>(
    c: &'a XmlElement,
    spec: &mut ErrorBarSpec,
    raw_val_type: &mut &'a str,
    numeric_val: &mut f64,
    custom_plus: &mut Vec<f64>,
    custom_minus: &mut Vec<f64>,
) {
    match c.local_name() {
        "errDir" => {
            spec.direction = if c.attr("val") == Some("x") {
                ErrorBarDirection::X
            } else {
                ErrorBarDirection::Y
            }
        }
        "errBarType" => {
            spec.bar_type = match c.attr("val").unwrap_or("both") {
                "plus" => ErrorBarType::Plus,
                "minus" => ErrorBarType::Minus,
                _ => ErrorBarType::Both,
            }
        }
        "errValType" => *raw_val_type = c.attr("val").unwrap_or("fixedVal"),
        "noEndCap" => {
            spec.no_end_cap = c
                .attr("val")
                .map(|v| v != "0" && v != "false")
                .unwrap_or(true)
        }
        "val" => {
            if let Some(v) = c.attr("val").and_then(|s| s.parse::<f64>().ok()) {
                *numeric_val = v.abs();
            }
        }
        "plus" => *custom_plus = extract_err_numeric_cache(c),
        "minus" => *custom_minus = extract_err_numeric_cache(c),
        "spPr" => spec.color_hex = extract_err_color(c),
        _ => {}
    }
}

/// Computes `(plus_delta, minus_delta)` error magnitudes for every point in `values`.
pub fn compute_error_bar_deltas(spec: &ErrorBarSpec, values: &[f64]) -> Vec<(f64, f64)> {
    let n = values.len();
    if n == 0 {
        return Vec::new();
    }
    let stats = compute_descriptive_stats(values, QuartileMethod::Inclusive);
    let mut out = Vec::with_capacity(n);
    for (i, &v) in values.iter().enumerate() {
        let (raw_p, raw_m) = match &spec.value_type {
            ErrorBarValueType::Fixed(d) => (*d, *d),
            ErrorBarValueType::Percentage(pct) => {
                let d = v.abs() * (*pct) / 100.0;
                (d, d)
            }
            ErrorBarValueType::StdDev(mult) => {
                let sd = stats.as_ref().map(|s| s.sample_std_dev).unwrap_or(0.0) * (*mult);
                (sd, sd)
            }
            ErrorBarValueType::StdErr => {
                let se = stats.as_ref().map(|s| s.std_error).unwrap_or(0.0);
                (se, se)
            }
            ErrorBarValueType::Custom { plus, minus } => (
                plus.get(i).copied().unwrap_or(0.0).abs(),
                minus.get(i).copied().unwrap_or(0.0).abs(),
            ),
        };
        let p = match spec.bar_type {
            ErrorBarType::Minus => 0.0,
            _ => raw_p.max(0.0),
        };
        let m = match spec.bar_type {
            ErrorBarType::Plus => 0.0,
            _ => raw_m.max(0.0),
        };
        out.push((p, m));
    }
    out
}

/// Emits vertical or horizontal error bars with optional end caps clipped to `plot_bounds`.
#[allow(clippy::too_many_arguments)]
pub fn emit_error_bars_cartesian(
    spec: &ErrorBarSpec,
    points: &[PointTwip],
    data_values: &[f64],
    axis_min: f64,
    axis_max: f64,
    plot_bounds: AabbTwip,
    fallback_hex: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    let deltas = compute_error_bar_deltas(spec, data_values);
    let span = (axis_max - axis_min).max(1e-9);
    let col = spec.color_hex.as_deref().unwrap_or(fallback_hex);
    let plot_w = (plot_bounds.max_x.0 - plot_bounds.min_x.0).max(1) as f64;
    let plot_h = (plot_bounds.max_y.0 - plot_bounds.min_y.0).max(1) as f64;
    for (pt, &(dp, dm)) in points.iter().zip(deltas.iter()) {
        if dp <= 1e-12 && dm <= 1e-12 {
            continue;
        }
        match spec.direction {
            ErrorBarDirection::Y => {
                let y0 = (pt.y.0 - ((dp / span) * plot_h).round() as i32)
                    .clamp(plot_bounds.min_y.0, plot_bounds.max_y.0);
                let y1 = (pt.y.0 + ((dm / span) * plot_h).round() as i32)
                    .clamp(plot_bounds.min_y.0, plot_bounds.max_y.0);
                emit_vertical_error_stem(pt.x.0, y0, y1, 42, spec.no_end_cap, col, prims);
            }
            ErrorBarDirection::X => {
                let x0 = (pt.x.0 - ((dm / span) * plot_w).round() as i32)
                    .clamp(plot_bounds.min_x.0, plot_bounds.max_x.0);
                let x1 = (pt.x.0 + ((dp / span) * plot_w).round() as i32)
                    .clamp(plot_bounds.min_x.0, plot_bounds.max_x.0);
                emit_horizontal_error_stem(pt.y.0, x0, x1, 42, spec.no_end_cap, col, prims);
            }
        }
    }
}

fn emit_vertical_error_stem(
    cx: i32,
    y_top: i32,
    y_bot: i32,
    cap_half: i32,
    no_cap: bool,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    if (y_bot - y_top).abs() < 4 {
        return;
    }
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![PointTwip::new(cx, y_top), PointTwip::new(cx, y_bot)],
        closed: false,
        stroke_twip: Twip(14),
        dash: DashPatternBits::SOLID,
        stroke_hex: col.to_string(),
    });
    if !no_cap {
        for cy in [y_top, y_bot] {
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![
                    PointTwip::new(cx - cap_half, cy),
                    PointTwip::new(cx + cap_half, cy),
                ],
                closed: false,
                stroke_twip: Twip(14),
                dash: DashPatternBits::SOLID,
                stroke_hex: col.to_string(),
            });
        }
    }
}

fn emit_horizontal_error_stem(
    cy: i32,
    x_left: i32,
    x_right: i32,
    cap_half: i32,
    no_cap: bool,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    if (x_right - x_left).abs() < 4 {
        return;
    }
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![PointTwip::new(x_left, cy), PointTwip::new(x_right, cy)],
        closed: false,
        stroke_twip: Twip(14),
        dash: DashPatternBits::SOLID,
        stroke_hex: col.to_string(),
    });
    if !no_cap {
        for cx in [x_left, x_right] {
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![
                    PointTwip::new(cx, cy - cap_half),
                    PointTwip::new(cx, cy + cap_half),
                ],
                closed: false,
                stroke_twip: Twip(14),
                dash: DashPatternBits::SOLID,
                stroke_hex: col.to_string(),
            });
        }
    }
}

/// Estimates the 2D Twip bounding box width and height of a chart text label.
pub fn estimate_label_size_twip(text: &str, size_hps: HalfPt) -> (i32, i32) {
    let char_h = (size_hps.0 * 10).max(120);
    let mut width_units = 0i32;
    for ch in text.chars() {
        let u = if ch as u32 > 0x02FF {
            105
        } else if ch.is_ascii_uppercase() || ch == '%' || ch == 'W' || ch == 'M' {
            66
        } else if ch == '.' || ch == ',' || ch == 'i' || ch == 'l' || ch == ' ' {
            34
        } else {
            54
        };
        width_units += u;
    }
    let w = ((width_units * char_h) / 100).max(char_h);
    (w + 40, char_h + 24)
}

/// Resolves 2D AABB overlaps among data labels via candidate-slot search and iterative repulsion.
pub fn resolve_data_label_collisions(
    candidates: &[DataLabelCandidate],
    clip_bounds: AabbTwip,
    max_iters: usize,
) -> Vec<PlacedDataLabel> {
    let mut placed: Vec<PlacedDataLabel> = candidates
        .iter()
        .map(|c| build_initial_label_box(c, clip_bounds))
        .collect();
    let n = placed.len();
    if n <= 1 {
        return placed;
    }
    let iters = max_iters.clamp(1, 24);
    for _ in 0..iters {
        let mut any_overlap = false;
        for i in 0..n {
            for j in (i + 1)..n {
                if aabb_overlaps(placed[i].bounds, placed[j].bounds, 16) {
                    any_overlap = true;
                    nudge_overlapping_pair(&mut placed, i, j, clip_bounds);
                }
            }
        }
        if !any_overlap {
            break;
        }
    }
    for p in &mut placed {
        sync_placed_text_coords(p);
    }
    placed
}

/// Emits resolved data labels and draws callout leader lines when nudged past `leader_threshold`.
pub fn emit_data_labels_with_leaders(
    placed: &[PlacedDataLabel],
    show_leader_lines: bool,
    leader_threshold_twip: i32,
    prims: &mut Vec<ChartPrimitive>,
) {
    let thresh_sq = (leader_threshold_twip.max(40) as i64).pow(2);
    for lbl in placed {
        let cx = (lbl.bounds.min_x.0 + lbl.bounds.max_x.0) / 2;
        let cy = (lbl.bounds.min_y.0 + lbl.bounds.max_y.0) / 2;
        let dx = (cx - lbl.anchor.x.0) as i64;
        let dy = (cy - lbl.anchor.y.0) as i64;
        if show_leader_lines && (lbl.needs_leader || dx * dx + dy * dy > thresh_sq) {
            let attach = closest_point_on_aabb(lbl.anchor, lbl.bounds);
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![lbl.anchor, attach],
                closed: false,
                stroke_twip: Twip(10),
                dash: DashPatternBits::SOLID,
                stroke_hex: "8C8C8C".to_string(),
            });
        }
        prims.push(ChartPrimitive::Text {
            x: lbl.text_x,
            baseline_y: lbl.baseline_y,
            align: lbl.align,
            size_hps: lbl.size_hps,
            bold: lbl.bold,
            color_hex: lbl.color_hex.clone(),
            text: lbl.text.clone(),
        });
    }
}

/// Places trendline equation (`f(x) = ...`) and `R² = ...` callout in the least-crowded quadrant.
#[allow(clippy::too_many_arguments)]
pub fn emit_trendline_callout(
    plot_bounds: AabbTwip,
    occupied_points: &[PointTwip],
    eq_line: Option<&str>,
    r2_line: Option<&str>,
    series_index: usize,
    accent_hex: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    let mut lines: Vec<&str> = Vec::with_capacity(2);
    if let Some(eq) = eq_line.filter(|s| !s.trim().is_empty()) {
        lines.push(eq.trim());
    }
    if let Some(r2) = r2_line.filter(|s| !s.trim().is_empty()) {
        lines.push(r2.trim());
    }
    if lines.is_empty() {
        return;
    }
    let font_hps = HalfPt(18);
    let max_w = lines
        .iter()
        .map(|l| estimate_label_size_twip(l, font_hps).0)
        .max()
        .unwrap_or(900);
    let box_w = (max_w + 220).min((plot_bounds.width().0 * 65) / 100);
    let box_h = (lines.len() as i32) * 220 + 150;
    let slot = select_callout_quadrant(plot_bounds, occupied_points, box_w, box_h, series_index);
    let _ = accent_hex;
    emit_callout_frame_and_lines(slot, &lines, font_hps, prims);
}

fn emit_callout_frame_and_lines(
    slot: AabbTwip,
    lines: &[&str],
    font_hps: HalfPt,
    prims: &mut Vec<ChartPrimitive>,
) {
    // ECMA-376 and the headless reference renderer render default trendline equation labels borderless with
    // transparent background directly over the plot area unless an explicit frame is set.
    for (idx, line) in lines.iter().enumerate() {
        prims.push(ChartPrimitive::Text {
            x: Twip(slot.min_x.0 + 60),
            baseline_y: Twip(slot.min_y.0 + 210 + (idx as i32) * 215),
            align: ChartTextAlign::Left,
            size_hps: font_hps,
            bold: false,
            color_hex: "262626".to_string(),
            text: (*line).to_string(),
        });
    }
}

/// Builds rich legend entries including scatter circle swatches and dashed trendline entries.
pub fn build_legend_entries(model: &ChartSpaceModel) -> Vec<LegendEntry> {
    if model.series.is_empty() {
        return Vec::new();
    }
    let is_pie = matches!(
        model.plot_kind,
        ChartPlotKind::Pie | ChartPlotKind::Doughnut { .. }
    );
    if is_pie {
        return build_pie_legend_entries(&model.series[0]);
    }
    let mut entries = Vec::with_capacity(model.series.len() * 2);
    for (i, s) in model.series.iter().enumerate() {
        let col = resolve_series_legend_color(s, i);
        let lbl = if s.name.trim().is_empty() {
            format!("Series {}", i + 1)
        } else {
            s.name.trim().to_string()
        };
        let eff_kind = s.sub_plot_kind.unwrap_or(model.plot_kind);
        let swatch = pick_series_swatch(eff_kind, s);
        entries.push(LegendEntry {
            label: lbl.clone(),
            color_hex: col.clone(),
            swatch,
            is_trendline: false,
        });
        append_series_trendline_entries(s, &lbl, &col, &mut entries);
    }
    let is_horiz_bar = matches!(
        model.plot_kind,
        ChartPlotKind::BarClustered | ChartPlotKind::BarStacked
    );
    if is_horiz_bar {
        let cat_orientation = model
            .axes
            .iter()
            .find(|a| a.scale == AxisScaleKind::Category)
            .map(|a| a.orientation)
            .unwrap_or(AxisOrientation::MinMax);
        if cat_orientation == AxisOrientation::MinMax {
            entries.reverse();
        }
    }
    entries
}

/// Lays out and emits rich legend swatches and labels with horizontal wrapping or vertical stacking.
#[allow(clippy::too_many_arguments)]
pub fn layout_and_emit_legend(
    model: &ChartSpaceModel,
    entries: &[LegendEntry],
    chart_w: i32,
    chart_h: i32,
    plot_x: i32,
    plot_w: i32,
    prims: &mut Vec<ChartPrimitive>,
) {
    if model.legend_pos == LegendPos::None || entries.is_empty() {
        return;
    }
    match model.legend_pos {
        LegendPos::Bottom | LegendPos::Top => {
            emit_horizontal_wrapped_legend(model, entries, chart_w, chart_h, plot_x, plot_w, prims);
        }
        LegendPos::Right | LegendPos::Left => {
            emit_vertical_stacked_legend(model.legend_pos, entries, chart_h, plot_x, plot_w, prims);
        }
        LegendPos::None => {}
    }
}

fn emit_horizontal_wrapped_legend(
    model: &ChartSpaceModel,
    entries: &[LegendEntry],
    chart_w: i32,
    chart_h: i32,
    plot_x: i32,
    plot_w: i32,
    prims: &mut Vec<ChartPrimitive>,
) {
    let max_row_w = (plot_w.max(chart_w - 400)).max(900);
    let rows = wrap_legend_rows(entries, max_row_w);
    let row_h = 220i32;
    let start_y = if model.legend_pos == LegendPos::Bottom {
        chart_h - 110 - ((rows.len().saturating_sub(1)) as i32) * row_h
    } else if model.title.is_some() {
        760
    } else {
        260
    };
    let center_x = plot_x + plot_w / 2;
    for (r_idx, row) in rows.iter().enumerate() {
        let total_w: i32 = row.iter().map(|(_, w)| *w).sum();
        let mut cur_x = (center_x - total_w / 2).max(100);
        let y_base = start_y + (r_idx as i32) * row_h;
        for &(entry_idx, item_w) in row {
            let entry = &entries[entry_idx];
            emit_legend_swatch(cur_x, y_base - 60, entry, prims);
            prims.push(ChartPrimitive::Text {
                x: Twip(cur_x + 240),
                baseline_y: Twip(y_base),
                align: ChartTextAlign::Left,
                size_hps: HalfPt(18),
                bold: false,
                color_hex: "595959".to_string(),
                text: entry.label.clone(),
            });
            cur_x += item_w;
        }
    }
}

fn emit_vertical_stacked_legend(
    pos: LegendPos,
    entries: &[LegendEntry],
    chart_h: i32,
    plot_x: i32,
    plot_w: i32,
    prims: &mut Vec<ChartPrimitive>,
) {
    let lx = if pos == LegendPos::Right {
        plot_x + plot_w + 150
    } else {
        110
    };
    let row_h = 250i32;
    let total_h = row_h * (entries.len() as i32);
    let start_y = ((chart_h - total_h) / 2 + 120).max(260);
    for (i, entry) in entries.iter().enumerate() {
        let iy = start_y + (i as i32) * row_h;
        emit_legend_swatch(lx, iy - 60, entry, prims);
        prims.push(ChartPrimitive::Text {
            x: Twip(lx + 240),
            baseline_y: Twip(iy),
            align: ChartTextAlign::Left,
            size_hps: HalfPt(18),
            bold: false,
            color_hex: "595959".to_string(),
            text: entry.label.clone(),
        });
    }
}

fn emit_legend_swatch(x: i32, cy: i32, entry: &LegendEntry, prims: &mut Vec<ChartPrimitive>) {
    match entry.swatch {
        LegendSwatchKind::Rect => prims.push(ChartPrimitive::FillRect {
            x: Twip(x + 30),
            y: Twip(cy - 60),
            w: Twip(130),
            h: Twip(130),
            fill_hex: entry.color_hex.clone(),
        }),
        LegendSwatchKind::SolidLine => {
            emit_swatch_line(x, cy, 30, DashPatternBits::SOLID, &entry.color_hex, prims)
        }
        LegendSwatchKind::DashedLine => {
            emit_swatch_line(x, cy, 24, DashPatternBits::DASH, &entry.color_hex, prims)
        }
        LegendSwatchKind::Marker(sym) => {
            let eff = if sym == MarkerSymbol::None {
                MarkerSymbol::Circle
            } else {
                sym
            };
            emit_swatch_marker(PointTwip::new(x + 100, cy), eff, &entry.color_hex, prims);
        }
        LegendSwatchKind::LineWithMarker(sym) => {
            emit_swatch_line(x, cy, 26, DashPatternBits::SOLID, &entry.color_hex, prims);
            emit_swatch_marker(PointTwip::new(x + 100, cy), sym, &entry.color_hex, prims);
        }
    }
}

fn emit_swatch_line(
    x: i32,
    cy: i32,
    width: i32,
    dash: DashPatternBits,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![PointTwip::new(x, cy), PointTwip::new(x + 205, cy)],
        closed: false,
        stroke_twip: Twip(width),
        dash,
        stroke_hex: col.to_string(),
    });
}

fn emit_swatch_marker(
    pt: PointTwip,
    sym: MarkerSymbol,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    let r = 46i32;
    let poly = match sym {
        MarkerSymbol::None => return,
        MarkerSymbol::Square => vec![
            PointTwip::new(pt.x.0 - r, pt.y.0 - r),
            PointTwip::new(pt.x.0 + r, pt.y.0 - r),
            PointTwip::new(pt.x.0 + r, pt.y.0 + r),
            PointTwip::new(pt.x.0 - r, pt.y.0 + r),
        ],
        MarkerSymbol::Diamond => vec![
            PointTwip::new(pt.x.0, pt.y.0 - r - 8),
            PointTwip::new(pt.x.0 + r + 8, pt.y.0),
            PointTwip::new(pt.x.0, pt.y.0 + r + 8),
            PointTwip::new(pt.x.0 - r - 8, pt.y.0),
        ],
        MarkerSymbol::Triangle => vec![
            PointTwip::new(pt.x.0, pt.y.0 - r - 8),
            PointTwip::new(pt.x.0 + r + 6, pt.y.0 + r),
            PointTwip::new(pt.x.0 - r - 6, pt.y.0 + r),
        ],
        MarkerSymbol::Circle => (0..12)
            .map(|k| {
                let ang = (k as f64) * std::f64::consts::TAU / 12.0;
                PointTwip::new(
                    pt.x.0 + ((r as f64) * ang.cos()).round() as i32,
                    pt.y.0 + ((r as f64) * ang.sin()).round() as i32,
                )
            })
            .collect(),
    };
    prims.push(ChartPrimitive::FillPolygon {
        points: poly,
        fill_hex: col.to_string(),
    });
}

fn wrap_legend_rows(entries: &[LegendEntry], max_row_w: i32) -> Vec<Vec<(usize, i32)>> {
    let mut rows: Vec<Vec<(usize, i32)>> = Vec::new();
    let mut cur_row: Vec<(usize, i32)> = Vec::new();
    let mut cur_w = 0i32;
    for (i, entry) in entries.iter().enumerate() {
        let (lbl_w, _) = estimate_label_size_twip(&entry.label, HalfPt(18));
        let item_w = (lbl_w + 340).clamp(650, max_row_w);
        if !cur_row.is_empty() && cur_w + item_w > max_row_w {
            rows.push(cur_row);
            cur_row = Vec::new();
            cur_w = 0;
        }
        cur_row.push((i, item_w));
        cur_w += item_w;
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }
    rows
}

fn build_pie_legend_entries(ser: &ChartSeries) -> Vec<LegendEntry> {
    ser.y_values
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let lbl = ser
                .categories
                .get(i)
                .cloned()
                .unwrap_or_else(|| format!("Slice {}", i + 1));
            LegendEntry {
                label: lbl,
                color_hex: OFFICE_ACCENT_HEX[i % OFFICE_ACCENT_HEX.len()].to_string(),
                swatch: LegendSwatchKind::Rect,
                is_trendline: false,
            }
        })
        .collect()
}

fn pick_series_swatch(kind: ChartPlotKind, ser: &ChartSeries) -> LegendSwatchKind {
    match kind {
        ChartPlotKind::Scatter => {
            let sym = if ser.marker == MarkerSymbol::None {
                MarkerSymbol::Circle
            } else {
                ser.marker
            };
            if ser.stroke_hex.is_some() {
                LegendSwatchKind::LineWithMarker(sym)
            } else {
                LegendSwatchKind::Marker(sym)
            }
        }
        ChartPlotKind::Bubble => LegendSwatchKind::Marker(MarkerSymbol::Circle),
        ChartPlotKind::Line | ChartPlotKind::Radar => {
            if ser.marker != MarkerSymbol::None {
                LegendSwatchKind::LineWithMarker(ser.marker)
            } else {
                LegendSwatchKind::SolidLine
            }
        }
        _ => LegendSwatchKind::Rect,
    }
}

fn append_series_trendline_entries(
    ser: &ChartSeries,
    series_lbl: &str,
    series_col: &str,
    entries: &mut Vec<LegendEntry>,
) {
    if !ser.trendlines.is_empty() {
        for tl in &ser.trendlines {
            let lbl = tl
                .name
                .clone()
                .unwrap_or_else(|| default_trendline_label_for_kind(tl.kind, series_lbl));
            let col = tl
                .color_hex
                .clone()
                .unwrap_or_else(|| series_col.to_string());
            entries.push(LegendEntry {
                label: lbl,
                color_hex: col,
                swatch: LegendSwatchKind::DashedLine,
                is_trendline: true,
            });
        }
    } else if ser.has_linear_trendline {
        entries.push(LegendEntry {
            label: format!("Linear ({})", series_lbl),
            color_hex: series_col.to_string(),
            swatch: LegendSwatchKind::DashedLine,
            is_trendline: true,
        });
    }
}

fn default_trendline_label_for_kind(
    kind: crate::trendline_stats::TrendlineKind,
    series_lbl: &str,
) -> String {
    let dummy = TrendlineFit {
        kind,
        coefficients: Vec::new(),
        r_squared: None,
        residual_variance: 0.0,
        rmse: 0.0,
        mae: 0.0,
        moving_avg_points: Vec::new(),
        domain_min: 0.0,
        domain_max: 1.0,
    };
    dummy.default_legend_label(series_lbl)
}

fn resolve_series_legend_color(ser: &ChartSeries, s_idx: usize) -> String {
    ser.fill_hex
        .clone()
        .or_else(|| ser.stroke_hex.clone())
        .or_else(|| {
            ser.fill_scheme_clr
                .as_deref()
                .and_then(scheme_accent_to_default_hex)
                .map(str::to_string)
        })
        .unwrap_or_else(|| OFFICE_ACCENT_HEX[s_idx % OFFICE_ACCENT_HEX.len()].to_string())
}

fn build_initial_label_box(c: &DataLabelCandidate, clip: AabbTwip) -> PlacedDataLabel {
    let (w, h) = estimate_label_size_twip(&c.text, c.size_hps);
    let pad = 42i32;
    let (cx, cy) = match c.placement {
        DataLabelPlacement::Above => (c.anchor.x.0, c.anchor.y.0 - h / 2 - pad),
        DataLabelPlacement::Below => (c.anchor.x.0, c.anchor.y.0 + h / 2 + pad),
        DataLabelPlacement::Left => (c.anchor.x.0 - w / 2 - pad, c.anchor.y.0),
        DataLabelPlacement::Right => (c.anchor.x.0 + w / 2 + pad, c.anchor.y.0),
        DataLabelPlacement::Center => (c.anchor.x.0, c.anchor.y.0),
    };
    let bounds = clamp_aabb_inside(
        AabbTwip::from_xywh(Twip(cx - w / 2), Twip(cy - h / 2), Twip(w), Twip(h)),
        clip,
    );
    let mut lbl = PlacedDataLabel {
        anchor: c.anchor,
        bounds,
        text_x: Twip(cx),
        baseline_y: Twip(cy),
        align: ChartTextAlign::Center,
        size_hps: c.size_hps,
        bold: c.bold,
        color_hex: c.color_hex.clone(),
        text: c.text.clone(),
        needs_leader: false,
    };
    sync_placed_text_coords(&mut lbl);
    lbl
}

fn nudge_overlapping_pair(placed: &mut [PlacedDataLabel], i: usize, j: usize, clip: AabbTwip) {
    let a = placed[i].bounds;
    let b = placed[j].bounds;
    let ox = (a.max_x.0.min(b.max_x.0) - a.min_x.0.max(b.min_x.0) + 20).max(0);
    let oy = (a.max_y.0.min(b.max_y.0) - a.min_y.0.max(b.min_y.0) + 20).max(0);
    let (dx, dy) = if oy <= ox {
        let dir = if (a.min_y.0 + a.max_y.0) <= (b.min_y.0 + b.max_y.0) {
            -1
        } else {
            1
        };
        (0, dir * ((oy + 1) / 2).max(16))
    } else {
        let dir = if (a.min_x.0 + a.max_x.0) <= (b.min_x.0 + b.max_x.0) {
            -1
        } else {
            1
        };
        (dir * ((ox + 1) / 2).max(16), 0)
    };
    placed[i].bounds = clamp_aabb_inside(translate_aabb(a, dx, dy), clip);
    placed[j].bounds = clamp_aabb_inside(translate_aabb(b, -dx, -dy), clip);
    placed[i].needs_leader = true;
    placed[j].needs_leader = true;
}

fn sync_placed_text_coords(lbl: &mut PlacedDataLabel) {
    let cx = (lbl.bounds.min_x.0 + lbl.bounds.max_x.0) / 2;
    let h = (lbl.bounds.max_y.0 - lbl.bounds.min_y.0).max(1);
    lbl.text_x = Twip(cx);
    lbl.baseline_y = Twip(lbl.bounds.min_y.0 + (h * 72) / 100);
}

fn aabb_overlaps(a: AabbTwip, b: AabbTwip, pad: i32) -> bool {
    a.min_x.0 - pad < b.max_x.0
        && a.max_x.0 + pad > b.min_x.0
        && a.min_y.0 - pad < b.max_y.0
        && a.max_y.0 + pad > b.min_y.0
}

fn translate_aabb(r: AabbTwip, dx: i32, dy: i32) -> AabbTwip {
    AabbTwip {
        min_x: Twip(r.min_x.0 + dx),
        min_y: Twip(r.min_y.0 + dy),
        max_x: Twip(r.max_x.0 + dx),
        max_y: Twip(r.max_y.0 + dy),
    }
}

fn clamp_aabb_inside(r: AabbTwip, clip: AabbTwip) -> AabbTwip {
    let w = (r.max_x.0 - r.min_x.0).max(1);
    let h = (r.max_y.0 - r.min_y.0).max(1);
    let max_lo_x = (clip.max_x.0 - w).max(clip.min_x.0);
    let max_lo_y = (clip.max_y.0 - h).max(clip.min_y.0);
    let nx = r.min_x.0.clamp(clip.min_x.0, max_lo_x);
    let ny = r.min_y.0.clamp(clip.min_y.0, max_lo_y);
    AabbTwip::from_xywh(Twip(nx), Twip(ny), Twip(w), Twip(h))
}

fn closest_point_on_aabb(pt: PointTwip, r: AabbTwip) -> PointTwip {
    PointTwip::new(
        pt.x.0.clamp(r.min_x.0, r.max_x.0),
        pt.y.0.clamp(r.min_y.0, r.max_y.0),
    )
}

fn select_callout_quadrant(
    plot: AabbTwip,
    pts: &[PointTwip],
    box_w: i32,
    box_h: i32,
    series_index: usize,
) -> AabbTwip {
    let margin_x = (plot.width().0 / 8).clamp(180, 960);
    let margin_y = (plot.height().0 / 8).clamp(110, 360) + (series_index as i32) * (box_h + 60);
    let candidates = [
        AabbTwip::from_xywh(
            Twip(plot.min_x.0 + margin_x),
            Twip(plot.min_y.0 + margin_y),
            Twip(box_w),
            Twip(box_h),
        ),
        AabbTwip::from_xywh(
            Twip(plot.max_x.0 - box_w - margin_x),
            Twip(plot.min_y.0 + margin_y),
            Twip(box_w),
            Twip(box_h),
        ),
        AabbTwip::from_xywh(
            Twip(plot.max_x.0 - box_w - margin_x),
            Twip(plot.max_y.0 - box_h - 110),
            Twip(box_w),
            Twip(box_h),
        ),
        AabbTwip::from_xywh(
            Twip(plot.min_x.0 + margin_x),
            Twip(plot.max_y.0 - box_h - 110),
            Twip(box_w),
            Twip(box_h),
        ),
    ];
    let mut best_rect = clamp_aabb_inside(candidates[0], plot);
    let mut best_hits = usize::MAX;
    for raw in candidates {
        let rect = clamp_aabb_inside(raw, plot);
        let inflated = rect.inflate(Twip(90));
        let hits = pts.iter().filter(|&&p| inflated.contains(p)).count();
        if hits < best_hits {
            best_hits = hits;
            best_rect = rect;
            if hits == 0 {
                break;
            }
        }
    }
    best_rect
}

fn extract_err_numeric_cache(el: &XmlElement) -> Vec<f64> {
    let mut pts: Vec<(usize, f64)> = Vec::new();
    collect_err_pts(el, &mut pts);
    if pts.is_empty() {
        return Vec::new();
    }
    pts.sort_by_key(|&(idx, _)| idx);
    let max_i = pts.last().map(|&(i, _)| i).unwrap_or(0);
    let mut out = vec![0.0; max_i + 1];
    for (i, v) in pts {
        if i < out.len() {
            out[i] = v;
        }
    }
    out
}

fn collect_err_pts(el: &XmlElement, out: &mut Vec<(usize, f64)>) {
    if el.local_name() == "pt" {
        if let Some(idx) = el.attr("idx").and_then(|v| v.parse::<usize>().ok()) {
            if let Some(v) = el
                .child_elements()
                .find(|c| c.local_name() == "v")
                .and_then(|c| c.text_concat().trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
            {
                out.push((idx, v));
            }
        }
        return;
    }
    for c in el.child_elements() {
        collect_err_pts(c, out);
    }
}

fn extract_err_color(sp_pr: &XmlElement) -> Option<String> {
    for c in sp_pr.child_elements() {
        if c.local_name() == "srgbClr" {
            if let Some(hex) = c.attr("val").filter(|v| v.len() == 6) {
                return Some(hex.to_ascii_uppercase());
            }
        }
        if let Some(found) = extract_err_color(c) {
            return Some(found);
        }
    }
    None
}
