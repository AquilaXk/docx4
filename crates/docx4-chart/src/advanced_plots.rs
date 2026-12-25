//! Advanced OOXML ChartML and ChartEx plot compilers:
//! Bubble, Radar/Spider, Stock OHLC/Candlestick, Waterfall, Funnel, Box-and-Whisker,
//! and multi-plot Combo charts with secondary Y-axis pairing.

use docx4_units::{AabbTwip, DashPatternBits, HalfPt, PointTwip, Twip};

use crate::annotations::{
    emit_data_labels_with_leaders, resolve_data_label_collisions, DataLabelCandidate,
    DataLabelPlacement,
};
use crate::axis_scale::{
    emit_horizontal_numeric_axis_primitives, emit_vertical_axis_primitives, resolve_value_axis,
    AxisConfig, AxisPosition, ResolvedAxis,
};
use crate::trendline_stats::{compute_descriptive_stats, QuartileMethod};
use crate::{
    format_axis_number, ChartDataHitBox, ChartPlotKind, ChartPrimitive, ChartSeries,
    ChartSpaceModel, ChartTextAlign, MarkerSymbol, OFFICE_ACCENT_HEX,
};

/// Rendering variant for `<c:radarChart><c:radarStyle val="..."/></c:radarChart>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RadarStyle {
    #[default]
    Standard,
    Marker,
    Filled,
}

/// Pairwise overlap record emitted by the Bubble chart collision analyzer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BubbleOverlapPair {
    pub first_index: usize,
    pub second_index: usize,
    pub overlap_twip: f64,
}

/// Geometric circle descriptor produced during bubble layout for collision inspection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BubbleCircleMeta {
    pub series_index: u16,
    pub point_index: u32,
    pub center: PointTwip,
    pub radius_twip: i32,
    pub raw_size: f64,
    pub is_negative: bool,
}

/// Summary report of bubble placement and circle-circle collisions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BubbleCollisionReport {
    pub circles: Vec<BubbleCircleMeta>,
    pub overlaps: Vec<BubbleOverlapPair>,
}

/// Plot viewport bounds passed into advanced plot compilers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlotRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PlotRect {
    /// Converts this plot viewport into a Twip AABB.
    pub fn to_aabb(self) -> AabbTwip {
        AabbTwip::from_xywh(Twip(self.x), Twip(self.y), Twip(self.w), Twip(self.h))
    }
}

/// Compiles a Bubble chart with area-proportional radius scaling and pairwise collision metadata.
pub fn compile_bubble_chart(
    model: &ChartSpaceModel,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) -> BubbleCollisionReport {
    let (x_min, x_max, y_min, y_max, max_sz) = bubble_data_extents(model);
    let x_cfg = find_axis_cfg(model, AxisPosition::Bottom, false);
    let y_cfg = find_axis_cfg(model, AxisPosition::Left, false);
    let rx = resolve_value_axis(x_min, x_max, 5, &x_cfg);
    let ry = resolve_value_axis(y_min, y_max, 5, &y_cfg);
    emit_vertical_axis_primitives(rect.x, rect.y, rect.w, rect.h, &ry, &y_cfg, false, prims);
    emit_horizontal_numeric_axis_primitives(rect.x, rect.y, rect.w, rect.h, &rx, &x_cfg, prims);
    let scale = (model.bubble_scale_pct.clamp(25, 300) as f64) / 100.0;
    let max_radius = ((rect.w.min(rect.h) as f64) * 0.13 * scale).clamp(60.0, 480.0);
    let mut circles = Vec::new();
    let mut labels = Vec::new();
    for (si, ser) in model.series.iter().enumerate() {
        emit_bubble_series(
            si,
            ser,
            rect,
            &rx,
            &ry,
            max_sz,
            max_radius,
            domain,
            prims,
            hits,
            &mut circles,
            &mut labels,
        );
    }
    if !labels.is_empty() {
        let placed = resolve_data_label_collisions(&labels, rect.to_aabb(), 12);
        emit_data_labels_with_leaders(&placed, model.show_leader_lines, 180, prims);
    }
    let overlaps = detect_bubble_overlaps(&circles);
    BubbleCollisionReport { circles, overlaps }
}

#[allow(clippy::too_many_arguments)]
fn emit_bubble_series(
    si: usize,
    ser: &ChartSeries,
    rect: PlotRect,
    rx: &ResolvedAxis,
    ry: &ResolvedAxis,
    max_sz: f64,
    max_radius: f64,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
    circles: &mut Vec<BubbleCircleMeta>,
    labels: &mut Vec<DataLabelCandidate>,
) {
    let col = pick_color(ser, si);
    for (i, &yv) in ser.y_values.iter().enumerate() {
        let xv = ser.x_values.get(i).copied().unwrap_or((i + 1) as f64);
        let sz = ser.bubble_sizes.get(i).copied().unwrap_or(1.0);
        let radius = compute_bubble_radius(sz, max_sz, max_radius);
        let px = rect.x + ((rect.w as f64) * rx.value_to_fraction(xv)).round() as i32;
        let py = map_y(rect, ry, yv);
        emit_single_bubble(px, py, radius, sz < 0.0, &col, prims);
        let bounds = AabbTwip::from_xywh(
            Twip(px - radius),
            Twip(py - radius),
            Twip(radius * 2),
            Twip(radius * 2),
        );
        let lbl = format!(
            "({}, {}, r={})",
            format_axis_number(xv),
            format_axis_number(yv),
            format_axis_number(sz)
        );
        push_hit(hits, si, i, &ser.name, lbl, xv, yv, bounds, domain);
        circles.push(BubbleCircleMeta {
            series_index: si as u16,
            point_index: i as u32,
            center: PointTwip::new(px, py),
            radius_twip: radius,
            raw_size: sz,
            is_negative: sz < 0.0,
        });
        if ser.show_data_labels_val {
            labels.push(make_center_label(
                PointTwip::new(px, py),
                format_axis_number(sz),
            ));
        }
    }
}

fn make_center_label(anchor: PointTwip, text: String) -> DataLabelCandidate {
    DataLabelCandidate {
        anchor,
        text,
        size_hps: HalfPt(16),
        bold: false,
        color_hex: "333333".to_string(),
        placement: DataLabelPlacement::Center,
        priority: 1,
    }
}

/// Compiles a Radar / Spider chart (`Standard`, `Marker`, or `Filled`) with polygonal web grid.
pub fn compile_radar_chart(
    model: &ChartSpaceModel,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let n_spokes = model
        .series
        .iter()
        .map(|s| s.y_values.len().max(s.categories.len()))
        .max()
        .unwrap_or(0);
    if n_spokes < 3 || model.series.is_empty() {
        return;
    }
    let max_v = model
        .series
        .iter()
        .flat_map(|s| s.y_values.iter().copied())
        .fold(0.0f64, f64::max)
        .max(1e-6);
    let (ax_min, ax_max, ax_step) = crate::compute_nice_axis(0.0, max_v, 4);
    let (cx, cy) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
    let outer_r = ((rect.w.min(rect.h) * 38) / 100).max(200) as f64;
    emit_radar_web_grid(
        cx, cy, outer_r, n_spokes, ax_min, ax_max, ax_step, model, prims,
    );
    let span = (ax_max - ax_min).max(1e-9);
    for (si, ser) in model.series.iter().enumerate() {
        compile_radar_series(
            si,
            ser,
            n_spokes,
            cx,
            cy,
            outer_r,
            ax_min,
            span,
            model.radar_style,
            domain,
            prims,
            hits,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn compile_radar_series(
    si: usize,
    ser: &ChartSeries,
    n_spokes: usize,
    cx: i32,
    cy: i32,
    outer_r: f64,
    ax_min: f64,
    span: f64,
    style: RadarStyle,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let col = pick_color(ser, si);
    let mut poly = Vec::with_capacity(n_spokes);
    for ci in 0..n_spokes {
        let v = ser.y_values.get(ci).copied().unwrap_or(0.0);
        let frac = ((v - ax_min) / span).clamp(0.0, 1.0);
        let ang = spoke_angle_rad(ci, n_spokes);
        let px = cx + (outer_r * frac * ang.cos()).round() as i32;
        let py = cy + (outer_r * frac * ang.sin()).round() as i32;
        poly.push(PointTwip::new(px, py));
        let hb = AabbTwip::from_xywh(Twip(px - 65), Twip(py - 65), Twip(130), Twip(130));
        let lbl = ser
            .categories
            .get(ci)
            .cloned()
            .unwrap_or_else(|| format!("Spoke {}", ci + 1));
        push_hit(hits, si, ci, &ser.name, lbl, ci as f64, v, hb, domain);
    }
    emit_radar_series_primitives(&poly, style, ser.marker, &col, prims);
}

/// Compiles a Stock OHLC / Candlestick chart (3-series HLC or 4-series OHLC) with wicks & bodies.
pub fn compile_stock_chart(
    model: &ChartSpaceModel,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    if model.series.len() < 3 {
        return;
    }
    let has_open = model.series.len() >= 4;
    let (open_s, high_s, low_s, close_s) = if has_open {
        (
            Some(&model.series[0]),
            &model.series[1],
            &model.series[2],
            &model.series[3],
        )
    } else {
        (None, &model.series[0], &model.series[1], &model.series[2])
    };
    let n_pts = high_s
        .y_values
        .len()
        .min(low_s.y_values.len())
        .min(close_s.y_values.len());
    if n_pts == 0 {
        return;
    }
    let (lo, hi) = stock_price_bounds(open_s, high_s, low_s, close_s, n_pts);
    let y_cfg = find_axis_cfg(model, AxisPosition::Left, false);
    let ry = resolve_value_axis(lo, hi, 5, &y_cfg);
    emit_vertical_axis_primitives(rect.x, rect.y, rect.w, rect.h, &ry, &y_cfg, false, prims);
    emit_category_x_labels(model, rect, n_pts, prims);
    emit_stock_bars(
        open_s, high_s, low_s, close_s, n_pts, has_open, rect, &ry, domain, prims, hits,
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_stock_bars(
    open_s: Option<&ChartSeries>,
    high_s: &ChartSeries,
    low_s: &ChartSeries,
    close_s: &ChartSeries,
    n_pts: usize,
    has_open: bool,
    rect: PlotRect,
    ry: &ResolvedAxis,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let slot_w = (rect.w as f64) / (n_pts as f64);
    let body_w = ((slot_w * 0.48).clamp(48.0, 260.0)).round() as i32;
    for i in 0..n_pts {
        let (high, low, close) = (high_s.y_values[i], low_s.y_values[i], close_s.y_values[i]);
        let open = open_s
            .and_then(|s| s.y_values.get(i).copied())
            .unwrap_or(close);
        let cx = rect.x + (((i as f64) + 0.5) * slot_w).round() as i32;
        let (py_h, py_l, py_o, py_c) = (
            map_y(rect, ry, high),
            map_y(rect, ry, low),
            map_y(rect, ry, open),
            map_y(rect, ry, close),
        );
        emit_single_candlestick(
            cx,
            body_w,
            py_h,
            py_l,
            py_o,
            py_c,
            close >= open,
            has_open,
            prims,
        );
        let bounds = AabbTwip::from_xywh(
            Twip(cx - body_w / 2),
            Twip(py_h.min(py_l)),
            Twip(body_w),
            Twip((py_l - py_h).abs().max(24)),
        );
        let cat = close_s
            .categories
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("{}", i + 1));
        let lbl = format!(
            "{} O:{} H:{} L:{} C:{}",
            cat,
            format_axis_number(open),
            format_axis_number(high),
            format_axis_number(low),
            format_axis_number(close)
        );
        push_hit(hits, 0, i, "OHLC", lbl, i as f64, close, bounds, domain);
    }
}

/// Compiles a Waterfall chart with running cumulative totals, subtotal bars, and dashed connectors.
pub fn compile_waterfall_chart(
    model: &ChartSpaceModel,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let ser = match model.series.first() {
        Some(s) if !s.y_values.is_empty() => s,
        _ => return,
    };
    let steps = compute_waterfall_steps(ser);
    let (lo, hi) = waterfall_bounds(&steps);
    let y_cfg = find_axis_cfg(model, AxisPosition::Left, false);
    let ry = resolve_value_axis(lo, hi, 5, &y_cfg);
    emit_vertical_axis_primitives(rect.x, rect.y, rect.w, rect.h, &ry, &y_cfg, false, prims);
    emit_category_x_labels(model, rect, steps.len(), prims);
    emit_waterfall_bars(ser, &steps, rect, &ry, domain, prims, hits);
}

#[allow(clippy::too_many_arguments)]
fn emit_waterfall_bars(
    ser: &ChartSeries,
    steps: &[(f64, f64, f64, bool)],
    rect: PlotRect,
    ry: &ResolvedAxis,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let slot_w = (rect.w as f64) / (steps.len() as f64);
    let bar_w = ((slot_w * 0.62).clamp(60.0, 480.0)).round() as i32;
    let mut prev_right_end: Option<(i32, i32)> = None;
    for (i, &(start_v, end_v, raw_v, is_sub)) in steps.iter().enumerate() {
        let bx = rect.x + (((i as f64) + 0.5) * slot_w).round() as i32 - bar_w / 2;
        let (y0, y1) = (map_y(rect, ry, start_v), map_y(rect, ry, end_v));
        let (y_top, bh) = (y0.min(y1), (y0.max(y1) - y0.min(y1)).max(16));
        let col = if is_sub {
            "4472C4"
        } else if raw_v >= 0.0 {
            "70AD47"
        } else {
            "C55A11"
        };
        if let Some((px_prev, py_prev)) = prev_right_end {
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![
                    PointTwip::new(px_prev, py_prev),
                    PointTwip::new(bx, py_prev),
                ],
                closed: false,
                stroke_twip: Twip(12),
                dash: DashPatternBits::DASH,
                stroke_hex: "8C8C8C".to_string(),
            });
        }
        prims.push(ChartPrimitive::FillRect {
            x: Twip(bx),
            y: Twip(y_top),
            w: Twip(bar_w),
            h: Twip(bh),
            fill_hex: col.to_string(),
        });
        prev_right_end = Some((bx + bar_w, y1));
        let bounds = AabbTwip::from_xywh(Twip(bx), Twip(y_top), Twip(bar_w), Twip(bh));
        let cat = ser
            .categories
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("Step {}", i + 1));
        push_hit(hits, 0, i, &ser.name, cat, i as f64, raw_v, bounds, domain);
    }
}

/// Compiles a centered Funnel chart with trapezoidal bands and stage-to-stage conversion labels.
pub fn compile_funnel_chart(
    model: &ChartSpaceModel,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let ser = match model.series.first() {
        Some(s) if !s.y_values.is_empty() => s,
        _ => return,
    };
    let n = ser.y_values.len();
    let max_v = ser
        .y_values
        .iter()
        .copied()
        .map(f64::abs)
        .fold(0.0f64, f64::max)
        .max(1e-9);
    let band_h = (rect.h as f64) / (n as f64);
    let gap = (band_h * 0.12).clamp(12.0, 48.0);
    let usable_w = (rect.w as f64) * 0.72;
    for i in 0..n {
        emit_funnel_stage(
            ser, i, max_v, band_h, gap, usable_w, rect, domain, prims, hits,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_funnel_stage(
    ser: &ChartSeries,
    i: usize,
    max_v: f64,
    band_h: f64,
    gap: f64,
    usable_w: f64,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let cx = rect.x + rect.w / 2;
    let v = ser.y_values[i].abs();
    let next_v = ser
        .y_values
        .get(i + 1)
        .copied()
        .map(f64::abs)
        .unwrap_or(v * 0.72);
    let top_half = ((v / max_v) * usable_w * 0.5).max(80.0).round() as i32;
    let bot_half = ((next_v / max_v) * usable_w * 0.5).max(56.0).round() as i32;
    let y_top = rect.y + ((i as f64) * band_h + gap * 0.5).round() as i32;
    let y_bot = rect.y + (((i + 1) as f64) * band_h - gap * 0.5).round() as i32;
    let poly = vec![
        PointTwip::new(cx - top_half, y_top),
        PointTwip::new(cx + top_half, y_top),
        PointTwip::new(cx + bot_half, y_bot),
        PointTwip::new(cx - bot_half, y_bot),
    ];
    let col = OFFICE_ACCENT_HEX[i % OFFICE_ACCENT_HEX.len()].to_string();
    prims.push(ChartPrimitive::FillPolygon {
        points: poly.clone(),
        fill_hex: col,
    });
    let cat = ser
        .categories
        .get(i)
        .cloned()
        .unwrap_or_else(|| format!("Stage {}", i + 1));
    emit_funnel_labels(
        rect.x,
        cx,
        (y_top + y_bot) / 2 + 55,
        &cat,
        v,
        (v / max_v) * 100.0,
        prims,
    );
    push_hit(
        hits,
        0,
        i,
        &ser.name,
        cat,
        i as f64,
        v,
        AabbTwip::from_points(&poly),
        domain,
    );
}

fn emit_funnel_labels(
    rect_x: i32,
    cx: i32,
    mid_y: i32,
    cat: &str,
    v: f64,
    pct_top: f64,
    prims: &mut Vec<ChartPrimitive>,
) {
    prims.push(ChartPrimitive::Text {
        x: Twip(rect_x - 70),
        baseline_y: Twip(mid_y),
        align: ChartTextAlign::Right,
        size_hps: HalfPt(18),
        bold: false,
        color_hex: "404040".to_string(),
        text: cat.to_string(),
    });
    prims.push(ChartPrimitive::Text {
        x: Twip(cx),
        baseline_y: Twip(mid_y),
        align: ChartTextAlign::Center,
        size_hps: HalfPt(17),
        bold: true,
        color_hex: "FFFFFF".to_string(),
        text: format!("{} ({:.0}%)", format_axis_number(v), pct_top),
    });
}

/// Compiles a Box-and-Whisker chart with Q1/Q2/Q3 quartiles, Tukey whiskers, mean cross, and outliers.
/// Supports both single-series category grouping and multi-series clustered categories (`cx:series layoutId="boxWhisker"`).
pub fn compile_box_whisker_chart(
    model: &ChartSpaceModel,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let clusters = collect_box_whisker_clusters(model);
    let Some((lo, hi)) = clusters_value_bounds(&clusters) else {
        return;
    };
    let y_cfg = find_axis_cfg(model, AxisPosition::Left, false);
    let ry = resolve_value_axis(lo.min(0.0), hi, 5, &y_cfg);
    emit_vertical_axis_primitives(rect.x, rect.y, rect.w, rect.h, &ry, &y_cfg, false, prims);
    let slot_w = (rect.w as f64) / (clusters.len().max(1) as f64);
    for (gi, (cat, series_entries)) in clusters.iter().enumerate() {
        let slot_left = (rect.x as f64) + (gi as f64) * slot_w;
        let slot_cx = (slot_left + slot_w * 0.5).round() as i32;
        let n_sub = series_entries.len().max(1);
        let cluster_w = (slot_w * 0.62).max(120.0);
        let sub_step = cluster_w / (n_sub as f64);
        let box_w = ((sub_step * 0.80).clamp(64.0, 380.0)).round() as i32;

        for (pos, &(si, ref vals)) in series_entries.iter().enumerate() {
            let Some(stats) = compute_descriptive_stats(vals, QuartileMethod::Exclusive) else {
                continue;
            };
            let cx = (slot_left + (slot_w - cluster_w) * 0.5 + ((pos as f64) + 0.5) * sub_step)
                .round() as i32;
            let col = model
                .series
                .get(si)
                .map(|s| pick_color(s, si))
                .unwrap_or_else(|| OFFICE_ACCENT_HEX[si % OFFICE_ACCENT_HEX.len()].to_string());
            emit_single_box_whisker(cx, box_w, rect, &ry, &stats, &col, prims);
            let (y_q3, y_q1) = (map_y(rect, &ry, stats.q3), map_y(rect, &ry, stats.q1));
            let bounds = AabbTwip::from_xywh(
                Twip(cx - box_w / 2),
                Twip(y_q3.min(y_q1)),
                Twip(box_w),
                Twip((y_q1 - y_q3).abs().max(24)),
            );
            push_hit(
                hits,
                si,
                gi,
                "BoxWhisker",
                format!("{} med={}", cat, format_axis_number(stats.median)),
                gi as f64,
                stats.median,
                bounds,
                domain,
            );
        }
        prims.push(ChartPrimitive::Text {
            x: Twip(slot_cx),
            baseline_y: Twip(rect.y + rect.h + 210),
            align: ChartTextAlign::Center,
            size_hps: HalfPt(18),
            bold: false,
            color_hex: "595959".to_string(),
            text: cat.clone(),
        });
    }
}

/// Compiles a hierarchical multi-ring ChartEx Sunburst chart (`cx:series layoutId="sunburst"`).
/// Sibling groups at each level are sorted in descending total-value order clockwise from 12 o'clock
/// to match OOXML / headless reference renderer Sunburst layout semantics.
pub fn compile_sunburst_chart(
    model: &ChartSpaceModel,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let Some(ser) = model.series.first() else {
        return;
    };
    let n_pts = ser.y_values.len();
    if n_pts == 0 {
        return;
    }
    let total: f64 = ser.y_values.iter().map(|v| v.abs()).sum();
    if total <= 1e-12 {
        return;
    }
    let raw_levels: Vec<Vec<String>> = if !ser.category_levels.is_empty() {
        // Reverse so ring 0 is innermost (Branch) and ring L-1 is outermost (Leaf)
        ser.category_levels.iter().rev().cloned().collect()
    } else {
        vec![ser.categories.clone()]
    };
    let n_rings = raw_levels.len().max(1);

    // Build hierarchical tree preserving original branch order for palette assignment,
    // then sort sibling groups descending by total value at each level.
    #[derive(Clone)]
    struct SunNode {
        label: String,
        branch_idx: usize,
        value: f64,
        first_pt: usize,
        children: Vec<SunNode>,
    }

    fn build_nodes(
        indices: &[usize],
        ring: usize,
        levels: &[Vec<String>],
        vals: &[f64],
        branch_id_opt: Option<usize>,
    ) -> Vec<SunNode> {
        if ring >= levels.len() || indices.is_empty() {
            return Vec::new();
        }
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for &idx in indices {
            let lbl = levels[ring]
                .get(idx)
                .map(|s| s.trim())
                .unwrap_or("")
                .to_string();
            if lbl.is_empty() {
                continue;
            }
            if let Some(pos) = groups.iter().position(|(k, _)| k == &lbl) {
                groups[pos].1.push(idx);
            } else {
                groups.push((lbl, vec![idx]));
            }
        }
        let mut nodes: Vec<SunNode> = groups
            .into_iter()
            .enumerate()
            .map(|(gi, (label, idxs))| {
                let b_idx = branch_id_opt.unwrap_or(gi);
                let sum: f64 = idxs.iter().map(|&i| vals[i].abs()).sum();
                let first_pt = idxs[0];
                let children = build_nodes(&idxs, ring + 1, levels, vals, Some(b_idx));
                SunNode {
                    label,
                    branch_idx: b_idx,
                    value: sum,
                    first_pt,
                    children,
                }
            })
            .collect();
        nodes.sort_by(|a, b| {
            b.value
                .partial_cmp(&a.value)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.first_pt.cmp(&b.first_pt))
        });
        nodes
    }

    let all_idx: Vec<usize> = (0..n_pts).collect();
    let root_nodes = build_nodes(&all_idx, 0, &raw_levels, &ser.y_values, None);

    let cx = rect.x + rect.w / 2;
    let cy = rect.y + rect.h / 2;
    let outer_r = ((rect.w.min(rect.h) as f64) * 0.45).max(320.0);
    let hole_r = outer_r * 0.25;
    let ring_step = (outer_r - hole_r) / (n_rings as f64);

    #[allow(clippy::too_many_arguments)]
    fn emit_ring(
        nodes: &[SunNode],
        ring_idx: usize,
        start_a: f64,
        total_val: f64,
        cx: i32,
        cy: i32,
        hole_r: f64,
        ring_step: f64,
        ser_name: &str,
        domain: AabbTwip,
        prims: &mut Vec<ChartPrimitive>,
        hits: &mut Vec<ChartDataHitBox>,
    ) {
        let r_in = hole_r + (ring_idx as f64) * ring_step;
        let r_out = hole_r + ((ring_idx + 1) as f64) * ring_step;
        let mut cur_a = start_a;
        for node in nodes {
            let span = (node.value / total_val) * std::f64::consts::TAU;
            let a0 = cur_a;
            let a1 = cur_a + span;
            cur_a = a1;
            let col = OFFICE_ACCENT_HEX[node.branch_idx % OFFICE_ACCENT_HEX.len()].to_string();
            let poly = build_annular_sector_polygon(cx, cy, r_in, r_out, a0, a1);
            if poly.len() >= 3 {
                let bounds = AabbTwip::from_points(&poly);
                prims.push(ChartPrimitive::FillPolygon {
                    points: poly.clone(),
                    fill_hex: col,
                });
                prims.push(ChartPrimitive::StrokePolyline {
                    points: poly,
                    closed: true,
                    stroke_twip: Twip(16),
                    dash: DashPatternBits::SOLID,
                    stroke_hex: "FFFFFF".to_string(),
                });
                if span >= 0.14 {
                    let mid_a = (a0 + a1) * 0.5;
                    let mid_r = (r_in + r_out) * 0.5;
                    let tx = cx + (mid_r * mid_a.cos()).round() as i32;
                    let ty = cy + (mid_r * mid_a.sin()).round() as i32 + 52;
                    prims.push(ChartPrimitive::Text {
                        x: Twip(tx),
                        baseline_y: Twip(ty),
                        align: ChartTextAlign::Center,
                        size_hps: HalfPt(15),
                        bold: false,
                        color_hex: "FFFFFF".to_string(),
                        text: node.label.clone(),
                    });
                }
                push_hit(
                    hits,
                    ring_idx,
                    node.first_pt,
                    ser_name,
                    node.label.clone(),
                    node.first_pt as f64,
                    node.value,
                    bounds,
                    domain,
                );
            }
            if !node.children.is_empty() {
                emit_ring(
                    &node.children,
                    ring_idx + 1,
                    a0,
                    total_val,
                    cx,
                    cy,
                    hole_r,
                    ring_step,
                    ser_name,
                    domain,
                    prims,
                    hits,
                );
            }
        }
    }

    emit_ring(
        &root_nodes,
        0,
        -std::f64::consts::FRAC_PI_2,
        total,
        cx,
        cy,
        hole_r,
        ring_step,
        &ser.name,
        domain,
        prims,
        hits,
    );
}

fn build_annular_sector_polygon(
    cx: i32,
    cy: i32,
    r_in: f64,
    r_out: f64,
    a0: f64,
    a1: f64,
) -> Vec<PointTwip> {
    let span = (a1 - a0).abs();
    let steps = ((span / 0.10).ceil() as usize).clamp(4, 48);
    let mut pts = Vec::with_capacity((steps + 1) * 2);
    for k in 0..=steps {
        let a = a0 + (a1 - a0) * (k as f64) / (steps as f64);
        pts.push(PointTwip::new(
            cx + (r_out * a.cos()).round() as i32,
            cy + (r_out * a.sin()).round() as i32,
        ));
    }
    for k in (0..=steps).rev() {
        let a = a0 + (a1 - a0) * (k as f64) / (steps as f64);
        pts.push(PointTwip::new(
            cx + (r_in * a.cos()).round() as i32,
            cy + (r_in * a.sin()).round() as i32,
        ));
    }
    pts
}

/// Compiles a multi-plot Combo chart overlaying primary bars/areas with secondary lines/markers.
pub fn compile_combo_chart(
    model: &ChartSpaceModel,
    rect: PlotRect,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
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
    let (p_lo, p_hi) = axis_group_value_range(&model.series, 0);
    let p_cfg = find_axis_cfg(model, AxisPosition::Left, false);
    let p_ax = resolve_value_axis(p_lo, p_hi, 5, &p_cfg);
    emit_vertical_axis_primitives(rect.x, rect.y, rect.w, rect.h, &p_ax, &p_cfg, false, prims);
    let s_ax = resolve_secondary_combo_axis(model, rect, prims);
    emit_category_x_labels(model, rect, n_cats, prims);
    let slot_w = (rect.w as f64) / (n_cats as f64);
    let col_series: Vec<(usize, &ChartSeries)> = model
        .series
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            !matches!(
                s.sub_plot_kind,
                Some(ChartPlotKind::Line | ChartPlotKind::Scatter)
            )
        })
        .collect();
    emit_combo_columns(
        &col_series,
        n_cats,
        slot_w,
        rect,
        &p_ax,
        domain,
        prims,
        hits,
    );
    for (si, ser) in model.series.iter().enumerate() {
        if matches!(
            ser.sub_plot_kind,
            Some(ChartPlotKind::Line | ChartPlotKind::Scatter)
        ) {
            let ax = if ser.axis_group == 1 {
                s_ax.as_ref().unwrap_or(&p_ax)
            } else {
                &p_ax
            };
            emit_combo_line_overlay(si, ser, n_cats, slot_w, rect, ax, domain, prims, hits);
        }
    }
}

fn resolve_secondary_combo_axis(
    model: &ChartSpaceModel,
    rect: PlotRect,
    prims: &mut Vec<ChartPrimitive>,
) -> Option<ResolvedAxis> {
    if !model.series.iter().any(|s| s.axis_group == 1) {
        return None;
    }
    let (s_lo, s_hi) = axis_group_value_range(&model.series, 1);
    let s_cfg = find_axis_cfg(model, AxisPosition::Right, true);
    let resolved = resolve_value_axis(s_lo, s_hi, 5, &s_cfg);
    emit_vertical_axis_primitives(
        rect.x, rect.y, rect.w, rect.h, &resolved, &s_cfg, true, prims,
    );
    Some(resolved)
}

#[allow(clippy::too_many_arguments)]
fn emit_combo_columns(
    col_series: &[(usize, &ChartSeries)],
    n_cats: usize,
    slot_w: f64,
    rect: PlotRect,
    ax: &ResolvedAxis,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    if col_series.is_empty() {
        return;
    }
    let cluster_w = (slot_w * 0.68).max(48.0);
    let each_w = (cluster_w / (col_series.len() as f64)).max(24.0);
    let zero_y = map_y(rect, ax, 0.0);
    for ci in 0..n_cats {
        let slot_cx = (rect.x as f64) + ((ci as f64) + 0.5) * slot_w;
        for (pos, &(si, ser)) in col_series.iter().enumerate() {
            let v = ser.y_values.get(ci).copied().unwrap_or(0.0);
            let py = map_y(rect, ax, v);
            let bx = (slot_cx - cluster_w * 0.5 + (pos as f64) * each_w).round() as i32;
            let bw = (each_w - 10.0).max(18.0).round() as i32;
            let (y_top, bh) = (py.min(zero_y), (py.max(zero_y) - py.min(zero_y)).max(12));
            prims.push(ChartPrimitive::FillRect {
                x: Twip(bx),
                y: Twip(y_top),
                w: Twip(bw),
                h: Twip(bh),
                fill_hex: pick_color(ser, si),
            });
            let lbl = ser
                .categories
                .get(ci)
                .cloned()
                .unwrap_or_else(|| format!("{}", ci + 1));
            push_hit(
                hits,
                si,
                ci,
                &ser.name,
                lbl,
                ci as f64,
                v,
                AabbTwip::from_xywh(Twip(bx), Twip(y_top), Twip(bw), Twip(bh)),
                domain,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_combo_line_overlay(
    si: usize,
    ser: &ChartSeries,
    n_cats: usize,
    slot_w: f64,
    rect: PlotRect,
    ax: &ResolvedAxis,
    domain: AabbTwip,
    prims: &mut Vec<ChartPrimitive>,
    hits: &mut Vec<ChartDataHitBox>,
) {
    let col = pick_color(ser, si);
    let mut pts = Vec::with_capacity(n_cats);
    for ci in 0..n_cats {
        let v = ser.y_values.get(ci).copied().unwrap_or(0.0);
        let cx = rect.x + (((ci as f64) + 0.5) * slot_w).round() as i32;
        let py = map_y(rect, ax, v);
        pts.push(PointTwip::new(cx, py));
        let lbl = ser
            .categories
            .get(ci)
            .cloned()
            .unwrap_or_else(|| format!("{}", ci + 1));
        push_hit(
            hits,
            si,
            ci,
            &ser.name,
            lbl,
            ci as f64,
            v,
            AabbTwip::from_xywh(Twip(cx - 60), Twip(py - 60), Twip(120), Twip(120)),
            domain,
        );
    }
    if pts.len() >= 2 {
        prims.push(ChartPrimitive::StrokePolyline {
            points: pts.clone(),
            closed: false,
            stroke_twip: Twip(34),
            dash: DashPatternBits::SOLID,
            stroke_hex: col.clone(),
        });
    }
    for &pt in &pts {
        prims.push(ChartPrimitive::FillPolygon {
            points: circle_polygon(pt.x.0, pt.y.0, 44, 10),
            fill_hex: col.clone(),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn push_hit(
    hits: &mut Vec<ChartDataHitBox>,
    si: usize,
    pi: usize,
    series_name: &str,
    label: String,
    x_value: f64,
    y_value: f64,
    bounds: AabbTwip,
    domain: AabbTwip,
) {
    hits.push(ChartDataHitBox {
        series_index: si as u16,
        point_index: pi as u32,
        series_name: series_name.to_string(),
        label,
        x_value,
        y_value,
        bounds,
        grid_mask64: bounds.inflate(Twip(24)).occupancy_mask_8x8(domain),
    });
}

type BoxWhiskerCluster = (String, Vec<(usize, Vec<f64>)>);

fn clusters_value_bounds(clusters: &[BoxWhiskerCluster]) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for (_, entries) in clusters {
        for (_, vals) in entries {
            for &v in vals {
                if v.is_finite() {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
        }
    }
    lo.is_finite().then_some((lo, hi))
}

fn bubble_data_extents(model: &ChartSpaceModel) -> (f64, f64, f64, f64, f64) {
    let mut x_lo = f64::INFINITY;
    let mut x_hi = f64::NEG_INFINITY;
    let mut y_lo = f64::INFINITY;
    let mut y_hi = f64::NEG_INFINITY;
    let mut max_sz = 0.0f64;
    for s in &model.series {
        for i in 0..s.y_values.len() {
            let x = s.x_values.get(i).copied().unwrap_or((i + 1) as f64);
            let y = s.y_values[i];
            let sz = s.bubble_sizes.get(i).copied().unwrap_or(1.0).abs();
            x_lo = x_lo.min(x);
            x_hi = x_hi.max(x);
            y_lo = y_lo.min(y);
            y_hi = y_hi.max(y);
            max_sz = max_sz.max(sz);
        }
    }
    if !x_lo.is_finite() {
        return (0.0, 10.0, 0.0, 10.0, 1.0);
    }
    (x_lo.min(0.0), x_hi, y_lo.min(0.0), y_hi, max_sz.max(1e-9))
}

fn compute_bubble_radius(size: f64, max_size: f64, max_radius: f64) -> i32 {
    let ratio = (size.abs() / max_size.max(1e-9)).clamp(0.0, 1.0);
    (ratio.sqrt() * max_radius).max(34.0).round() as i32
}

fn emit_single_bubble(
    cx: i32,
    cy: i32,
    radius: i32,
    is_neg: bool,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    let poly = circle_polygon(cx, cy, radius, 20);
    prims.push(ChartPrimitive::FillPolygon {
        points: poly.clone(),
        fill_hex: if is_neg {
            "FFFFFF".to_string()
        } else {
            soft_tint_hex(col, 0.25)
        },
    });
    prims.push(ChartPrimitive::StrokePolyline {
        points: poly,
        closed: true,
        stroke_twip: Twip(22),
        dash: if is_neg {
            DashPatternBits::DASH
        } else {
            DashPatternBits::SOLID
        },
        stroke_hex: col.to_string(),
    });
}

fn detect_bubble_overlaps(circles: &[BubbleCircleMeta]) -> Vec<BubbleOverlapPair> {
    let mut overlaps = Vec::new();
    for i in 0..circles.len() {
        for j in (i + 1)..circles.len() {
            let dx = (circles[i].center.x.0 - circles[j].center.x.0) as f64;
            let dy = (circles[i].center.y.0 - circles[j].center.y.0) as f64;
            let dist = (dx * dx + dy * dy).sqrt();
            let min_dist = (circles[i].radius_twip + circles[j].radius_twip) as f64;
            if dist < min_dist {
                overlaps.push(BubbleOverlapPair {
                    first_index: i,
                    second_index: j,
                    overlap_twip: min_dist - dist,
                });
            }
        }
    }
    overlaps
}

#[allow(clippy::too_many_arguments)]
fn emit_radar_web_grid(
    cx: i32,
    cy: i32,
    outer_r: f64,
    n_spokes: usize,
    ax_min: f64,
    ax_max: f64,
    ax_step: f64,
    model: &ChartSpaceModel,
    prims: &mut Vec<ChartPrimitive>,
) {
    let span = (ax_max - ax_min).max(1e-9);
    let mut tv = ax_min + ax_step;
    let mut guard = 0usize;
    while tv <= ax_max + ax_step * 0.05 && guard < 16 {
        let r = outer_r * ((tv - ax_min) / span).clamp(0.0, 1.0);
        let ring: Vec<PointTwip> = (0..n_spokes)
            .map(|k| {
                let ang = spoke_angle_rad(k, n_spokes);
                PointTwip::new(
                    cx + (r * ang.cos()).round() as i32,
                    cy + (r * ang.sin()).round() as i32,
                )
            })
            .collect();
        prims.push(ChartPrimitive::StrokePolyline {
            points: ring,
            closed: true,
            stroke_twip: Twip(12),
            dash: DashPatternBits::SOLID,
            stroke_hex: "D9D9D9".to_string(),
        });
        tv += ax_step;
        guard += 1;
    }
    emit_radar_spokes_and_labels(cx, cy, outer_r, n_spokes, model, prims);
}

fn emit_radar_spokes_and_labels(
    cx: i32,
    cy: i32,
    outer_r: f64,
    n_spokes: usize,
    model: &ChartSpaceModel,
    prims: &mut Vec<ChartPrimitive>,
) {
    for k in 0..n_spokes {
        let ang = spoke_angle_rad(k, n_spokes);
        let ex = cx + (outer_r * ang.cos()).round() as i32;
        let ey = cy + (outer_r * ang.sin()).round() as i32;
        prims.push(ChartPrimitive::StrokePolyline {
            points: vec![PointTwip::new(cx, cy), PointTwip::new(ex, ey)],
            closed: false,
            stroke_twip: Twip(12),
            dash: DashPatternBits::SOLID,
            stroke_hex: "D9D9D9".to_string(),
        });
        let align = if ang.cos() > 0.25 {
            ChartTextAlign::Left
        } else if ang.cos() < -0.25 {
            ChartTextAlign::Right
        } else {
            ChartTextAlign::Center
        };
        let cat = model
            .series
            .iter()
            .find_map(|s| s.categories.get(k).cloned())
            .unwrap_or_else(|| format!("{}", k + 1));
        prims.push(ChartPrimitive::Text {
            x: Twip(cx + ((outer_r + 165.0) * ang.cos()).round() as i32),
            baseline_y: Twip(cy + ((outer_r + 165.0) * ang.sin()).round() as i32 + 55),
            align,
            size_hps: HalfPt(18),
            bold: false,
            color_hex: "404040".to_string(),
            text: cat,
        });
    }
}

fn emit_radar_series_primitives(
    poly: &[PointTwip],
    style: RadarStyle,
    marker: MarkerSymbol,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    if style == RadarStyle::Filled {
        prims.push(ChartPrimitive::FillPolygon {
            points: poly.to_vec(),
            fill_hex: soft_tint_hex(col, 0.45),
        });
    }
    prims.push(ChartPrimitive::StrokePolyline {
        points: poly.to_vec(),
        closed: true,
        stroke_twip: Twip(30),
        dash: DashPatternBits::SOLID,
        stroke_hex: col.to_string(),
    });
    if style == RadarStyle::Marker || marker != MarkerSymbol::None {
        for &pt in poly {
            prims.push(ChartPrimitive::FillPolygon {
                points: circle_polygon(pt.x.0, pt.y.0, 40, 10),
                fill_hex: col.to_string(),
            });
        }
    }
}

fn stock_price_bounds(
    open_s: Option<&ChartSeries>,
    high_s: &ChartSeries,
    low_s: &ChartSeries,
    close_s: &ChartSeries,
    n_pts: usize,
) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for i in 0..n_pts {
        lo = lo.min(low_s.y_values[i]).min(close_s.y_values[i]);
        hi = hi.max(high_s.y_values[i]).max(close_s.y_values[i]);
        if let Some(os) = open_s.and_then(|s| s.y_values.get(i).copied()) {
            lo = lo.min(os);
            hi = hi.max(os);
        }
    }
    let pad = ((hi - lo) * 0.08).max(1e-3);
    ((lo - pad).max(0.0), hi + pad)
}

#[allow(clippy::too_many_arguments)]
fn emit_single_candlestick(
    cx: i32,
    body_w: i32,
    py_h: i32,
    py_l: i32,
    py_o: i32,
    py_c: i32,
    is_up: bool,
    has_open: bool,
    prims: &mut Vec<ChartPrimitive>,
) {
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![PointTwip::new(cx, py_h), PointTwip::new(cx, py_l)],
        closed: false,
        stroke_twip: Twip(18),
        dash: DashPatternBits::SOLID,
        stroke_hex: "333333".to_string(),
    });
    if !has_open {
        prims.push(ChartPrimitive::StrokePolyline {
            points: vec![
                PointTwip::new(cx, py_c),
                PointTwip::new(cx + body_w / 2, py_c),
            ],
            closed: false,
            stroke_twip: Twip(22),
            dash: DashPatternBits::SOLID,
            stroke_hex: "2F5597".to_string(),
        });
        return;
    }
    let (top, bh, bx) = (
        py_o.min(py_c),
        (py_o.max(py_c) - py_o.min(py_c)).max(20),
        cx - body_w / 2,
    );
    let fill = if is_up { "FFFFFF" } else { "C55A11" };
    let border = if is_up { "2E7D32" } else { "9E2A2B" };
    prims.push(ChartPrimitive::FillRect {
        x: Twip(bx),
        y: Twip(top),
        w: Twip(body_w),
        h: Twip(bh),
        fill_hex: fill.to_string(),
    });
    prims.push(ChartPrimitive::StrokeRect {
        x: Twip(bx),
        y: Twip(top),
        w: Twip(body_w),
        h: Twip(bh),
        stroke_twip: Twip(18),
        stroke_hex: border.to_string(),
    });
}

fn compute_waterfall_steps(ser: &ChartSeries) -> Vec<(f64, f64, f64, bool)> {
    let mut acc = 0.0f64;
    let mut out = Vec::with_capacity(ser.y_values.len());
    for (i, &v) in ser.y_values.iter().enumerate() {
        let is_sub = ser.subtotal_indices.contains(&i);
        if is_sub {
            let total = if v.abs() > 1e-12 { v } else { acc };
            acc = total;
            out.push((0.0, total, total, true));
        } else {
            let next = acc + v;
            out.push((acc, next, v, false));
            acc = next;
        }
    }
    out
}

fn waterfall_bounds(steps: &[(f64, f64, f64, bool)]) -> (f64, f64) {
    let mut lo = 0.0f64;
    let mut hi = 0.0f64;
    for &(s, e, _, _) in steps {
        lo = lo.min(s).min(e);
        hi = hi.max(s).max(e);
    }
    (lo, hi.max(lo + 1.0))
}

fn collect_box_whisker_clusters(model: &ChartSpaceModel) -> Vec<BoxWhiskerCluster> {
    let has_shared_categories = model
        .series
        .iter()
        .any(|s| !s.categories.is_empty() && s.categories.iter().any(|c| !c.trim().is_empty()));
    if !has_shared_categories && model.series.len() > 1 {
        return model
            .series
            .iter()
            .enumerate()
            .map(|(si, s)| {
                let lbl = if s.name.is_empty() {
                    format!("Group {}", si + 1)
                } else {
                    s.name.clone()
                };
                (lbl, vec![(si, s.y_values.clone())])
            })
            .collect();
    }
    let mut order: Vec<String> = Vec::new();
    let mut map: std::collections::BTreeMap<String, std::collections::BTreeMap<usize, Vec<f64>>> =
        std::collections::BTreeMap::new();
    for (si, ser) in model.series.iter().enumerate() {
        for (i, &v) in ser.y_values.iter().enumerate() {
            let key = ser
                .categories
                .get(i)
                .filter(|c| !c.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| {
                    if ser.name.is_empty() {
                        format!("Series {}", si + 1)
                    } else {
                        ser.name.clone()
                    }
                });
            if !map.contains_key(&key) {
                order.push(key.clone());
            }
            map.entry(key).or_default().entry(si).or_default().push(v);
        }
    }
    order
        .into_iter()
        .filter_map(|k| {
            map.remove(&k)
                .map(|m| (k, m.into_iter().collect::<Vec<(usize, Vec<f64>)>>()))
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn emit_single_box_whisker(
    cx: i32,
    box_w: i32,
    rect: PlotRect,
    ry: &ResolvedAxis,
    stats: &crate::trendline_stats::DescriptiveStats,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    let (y_wh_lo, y_wh_hi) = (
        map_y(rect, ry, stats.whisker_low),
        map_y(rect, ry, stats.whisker_high),
    );
    let (y_q1, y_q3) = (map_y(rect, ry, stats.q1), map_y(rect, ry, stats.q3));
    let (y_med, y_mean) = (map_y(rect, ry, stats.median), map_y(rect, ry, stats.mean));
    let stroke_col = darken_hex(col, 0.28);
    emit_whisker_lines(
        cx,
        (box_w / 3).max(36),
        y_wh_hi,
        y_q3,
        y_q1,
        y_wh_lo,
        &stroke_col,
        prims,
    );
    let (bx, top, bh) = (cx - box_w / 2, y_q3.min(y_q1), (y_q1 - y_q3).abs().max(18));
    prims.push(ChartPrimitive::FillRect {
        x: Twip(bx),
        y: Twip(top),
        w: Twip(box_w),
        h: Twip(bh),
        fill_hex: col.to_string(),
    });
    prims.push(ChartPrimitive::StrokeRect {
        x: Twip(bx),
        y: Twip(top),
        w: Twip(box_w),
        h: Twip(bh),
        stroke_twip: Twip(18),
        stroke_hex: stroke_col.clone(),
    });
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![PointTwip::new(bx, y_med), PointTwip::new(bx + box_w, y_med)],
        closed: false,
        stroke_twip: Twip(24),
        dash: DashPatternBits::SOLID,
        stroke_hex: stroke_col.clone(),
    });
    emit_mean_cross(cx, y_mean, 38, &stroke_col, prims);
    for &ov in &stats.outliers {
        prims.push(ChartPrimitive::FillPolygon {
            points: circle_polygon(cx, map_y(rect, ry, ov), 32, 10),
            fill_hex: col.to_string(),
        });
    }
}

fn darken_hex(hex: &str, factor: f64) -> String {
    let h = hex.trim_start_matches('#');
    if h.len() < 6 {
        return "333333".to_string();
    }
    let scale = (1.0 - factor).clamp(0.0, 1.0);
    let d = |c: u8| ((c as f64) * scale).round().clamp(0.0, 255.0) as u8;
    let r = d(u8::from_str_radix(&h[0..2], 16).unwrap_or(68));
    let g = d(u8::from_str_radix(&h[2..4], 16).unwrap_or(114));
    let b = d(u8::from_str_radix(&h[4..6], 16).unwrap_or(196));
    format!("{:02X}{:02X}{:02X}", r, g, b)
}

#[allow(clippy::too_many_arguments)]
fn emit_whisker_lines(
    cx: i32,
    cap: i32,
    y_wh_hi: i32,
    y_q3: i32,
    y_q1: i32,
    y_wh_lo: i32,
    col: &str,
    prims: &mut Vec<ChartPrimitive>,
) {
    for (p0, p1) in [
        (PointTwip::new(cx, y_wh_hi), PointTwip::new(cx, y_q3)),
        (PointTwip::new(cx, y_q1), PointTwip::new(cx, y_wh_lo)),
        (
            PointTwip::new(cx - cap, y_wh_hi),
            PointTwip::new(cx + cap, y_wh_hi),
        ),
        (
            PointTwip::new(cx - cap, y_wh_lo),
            PointTwip::new(cx + cap, y_wh_lo),
        ),
    ] {
        prims.push(ChartPrimitive::StrokePolyline {
            points: vec![p0, p1],
            closed: false,
            stroke_twip: Twip(16),
            dash: DashPatternBits::SOLID,
            stroke_hex: col.to_string(),
        });
    }
}

fn emit_mean_cross(cx: i32, cy: i32, r: i32, col: &str, prims: &mut Vec<ChartPrimitive>) {
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![
            PointTwip::new(cx - r, cy - r),
            PointTwip::new(cx + r, cy + r),
        ],
        closed: false,
        stroke_twip: Twip(16),
        dash: DashPatternBits::SOLID,
        stroke_hex: col.to_string(),
    });
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![
            PointTwip::new(cx - r, cy + r),
            PointTwip::new(cx + r, cy - r),
        ],
        closed: false,
        stroke_twip: Twip(16),
        dash: DashPatternBits::SOLID,
        stroke_hex: col.to_string(),
    });
}

fn axis_group_value_range(series: &[ChartSeries], group: u8) -> (f64, f64) {
    let mut lo = 0.0f64;
    let mut hi = 0.0f64;
    for s in series.iter().filter(|s| s.axis_group == group) {
        for &v in &s.y_values {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    if (hi - lo).abs() < 1e-9 {
        (0.0, 1.0)
    } else {
        (lo, hi)
    }
}

fn find_axis_cfg(model: &ChartSpaceModel, pos: AxisPosition, secondary: bool) -> AxisConfig {
    if let Some(found) = model.axes.iter().find(|a| a.position == pos) {
        return found.clone();
    }
    let mut cfg = AxisConfig {
        position: pos,
        show_major_gridlines: !secondary && model.show_major_gridlines,
        ..AxisConfig::default()
    };
    if !secondary && pos == AxisPosition::Left {
        cfg.min_override = model.val_min_override;
        cfg.max_override = model.val_max_override;
        cfg.major_unit = model.val_major_unit_override;
    }
    cfg
}

fn emit_category_x_labels(
    model: &ChartSpaceModel,
    rect: PlotRect,
    n_cats: usize,
    prims: &mut Vec<ChartPrimitive>,
) {
    let slot_w = (rect.w as f64) / (n_cats.max(1) as f64);
    let stride = n_cats.div_ceil(12).max(1);
    for ci in 0..n_cats {
        if ci % stride == 0 {
            let lbl = model
                .series
                .iter()
                .find_map(|s| s.categories.get(ci).cloned())
                .unwrap_or_else(|| format!("{}", ci + 1));
            let cx = rect.x + (((ci as f64) + 0.5) * slot_w).round() as i32;
            prims.push(ChartPrimitive::Text {
                x: Twip(cx),
                baseline_y: Twip(rect.y + rect.h + 210),
                align: ChartTextAlign::Center,
                size_hps: HalfPt(18),
                bold: false,
                color_hex: "595959".to_string(),
                text: lbl,
            });
        }
    }
}

fn map_y(rect: PlotRect, ax: &ResolvedAxis, val: f64) -> i32 {
    rect.y + rect.h - ((rect.h as f64) * ax.value_to_fraction(val)).round() as i32
}

fn spoke_angle_rad(idx: usize, total: usize) -> f64 {
    -std::f64::consts::FRAC_PI_2 + (idx as f64) * std::f64::consts::TAU / (total as f64)
}

fn circle_polygon(cx: i32, cy: i32, r: i32, sides: usize) -> Vec<PointTwip> {
    let n = sides.max(6);
    let mut pts = Vec::with_capacity(n);
    for k in 0..n {
        let ang = (k as f64) * std::f64::consts::TAU / (n as f64);
        pts.push(PointTwip::new(
            cx + ((r as f64) * ang.cos()).round() as i32,
            cy + ((r as f64) * ang.sin()).round() as i32,
        ));
    }
    pts
}

fn pick_color(ser: &ChartSeries, s_idx: usize) -> String {
    ser.fill_hex
        .clone()
        .or_else(|| ser.stroke_hex.clone())
        .unwrap_or_else(|| OFFICE_ACCENT_HEX[s_idx % OFFICE_ACCENT_HEX.len()].to_string())
}

fn soft_tint_hex(hex: &str, white_mix: f64) -> String {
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
