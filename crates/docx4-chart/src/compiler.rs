// SPDX-License-Identifier: MIT OR Apache-2.0
//! ChartML / ChartEx axis scaling, OLS trendline solver, and vector primitive compiler.

use crate::*;
use docx4_units::{AabbTwip, HalfPt, PointTwip, Twip};

/// Computes automatic Word/LibreOffice-compatible chart value axis bounds and tick step.
///
/// Optionally allows non-zero axis minimums (used by XY scatter X-axes when data is well above 0)
/// and adds one major step of headroom when `data_max` sits within 5% of the top tick.
pub fn compute_auto_chart_axis(
    data_min: f64,
    data_max: f64,
    target_ticks: usize,
    allow_nonzero_min: bool,
    add_headroom: bool,
) -> (f64, f64, f64) {
    let dmin = if data_min.is_finite() { data_min } else { 0.0 };
    let dmax = if data_max.is_finite() { data_max } else { 1.0 };
    let raw_span = (dmax - dmin).max(0.0);
    let keep_nonzero = allow_nonzero_min && dmin > 0.0 && raw_span > 1e-12 && dmin > raw_span / 6.0;
    let lo = if keep_nonzero { dmin } else { dmin.min(0.0) };
    let mut hi = if keep_nonzero { dmax } else { dmax.max(0.0) };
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
    let mut nice_min = (lo / step + 1e-9).floor() * step;
    let mut nice_max = (hi / step - 1e-9).ceil() * step;
    if add_headroom {
        let span = (nice_max - nice_min).max(step);
        if dmax > 0.0 && (nice_max - dmax) < 0.05 * span {
            nice_max += step;
        }
        if keep_nonzero && (dmin - nice_min) < 0.05 * span {
            nice_min = (nice_min - step).max(0.0);
        }
        if dmin < 0.0 && (dmin - nice_min) < 0.05 * span {
            nice_min -= step;
        }
    }
    if (nice_max - nice_min) < step {
        nice_max = nice_min + step;
    }
    (nice_min, nice_max, step)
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

/// Compiles a chart layout after resolving `<a:schemeClr>` tokens via a caller-supplied
/// theme color lookup closure (e.g. from `word/theme/theme1.xml`).
pub fn compile_chart_layout_with_theme<F>(
    model: &ChartSpaceModel,
    width_twip: Twip,
    height_twip: Twip,
    resolve_scheme: F,
) -> CompiledChart
where
    F: Fn(&str) -> Option<String>,
{
    let needs_resolve = model
        .series
        .iter()
        .any(|s| s.fill_hex.is_none() && s.fill_scheme_clr.is_some());
    if !needs_resolve {
        return compile_chart_layout(model, width_twip, height_twip);
    }
    let mut resolved = model.clone();
    for s in &mut resolved.series {
        if s.fill_hex.is_none() {
            if let Some(sc) = s.fill_scheme_clr.as_deref() {
                if let Some(hex) = resolve_scheme(sc) {
                    s.fill_hex = Some(hex);
                }
            }
        }
    }
    compile_chart_layout(&resolved, width_twip, height_twip)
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
            size_hps: model.title_size_hps.unwrap_or(HalfPt(32)),
            bold: model.title_bold.unwrap_or(true),
            color_hex: model
                .title_color_hex
                .clone()
                .unwrap_or_else(|| "262626".to_string()),
            text: title.clone(),
        });
        top_pad = 800;
    }

    let mut bottom_pad = 400i32;
    let mut right_pad = 240i32;
    let mut left_pad = 640i32;
    if matches!(
        model.plot_kind,
        ChartPlotKind::BarClustered | ChartPlotKind::BarStacked
    ) {
        let max_cat_w = model
            .series
            .iter()
            .flat_map(|s| s.categories.iter())
            .map(|c| estimate_label_size_twip(c, HalfPt(18)).0)
            .max()
            .unwrap_or(500);
        left_pad = (max_cat_w + 300).clamp(760, (w * 32 / 100).max(900));
    }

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
        LegendPos::Top => top_pad += 360,
        LegendPos::Right => right_pad += (w * 22 / 100).clamp(900, 1650),
        LegendPos::Left => left_pad += (w * 22 / 100).clamp(900, 1650),
        LegendPos::None => {}
    }

    let is_pie_family = matches!(
        model.plot_kind,
        ChartPlotKind::Pie
            | ChartPlotKind::Doughnut { .. }
            | ChartPlotKind::Sunburst
            | ChartPlotKind::Radar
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
        ChartPlotKind::Sunburst => {
            compile_sunburst_chart(model, rect, domain_bounds, &mut prims, &mut hit_points);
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
        .or_else(|| {
            ser.fill_scheme_clr
                .as_deref()
                .and_then(scheme_accent_to_default_hex)
                .map(str::to_string)
        })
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
    let x_ax_cfg = model
        .axes
        .iter()
        .find(|a| matches!(a.position, AxisPosition::Bottom | AxisPosition::Top));
    let y_ax_cfg = model
        .axes
        .iter()
        .find(|a| matches!(a.position, AxisPosition::Left | AxisPosition::Right));

    let (mut ax_x0, mut ax_x1, mut step_x) = compute_auto_chart_axis(min_x, max_x, 8, true, true);
    if let Some(xcfg) = x_ax_cfg {
        if let Some(lo) = xcfg.min_override {
            ax_x0 = lo;
        }
        if let Some(hi) = xcfg.max_override {
            ax_x1 = hi.max(ax_x0 + 1e-6);
        }
        if let Some(st) = xcfg.major_unit {
            step_x = st;
        }
    }
    let (mut ax_y0, mut ax_y1, mut step_y) = compute_auto_chart_axis(min_y, max_y, 5, false, true);
    if let Some(lo) = y_ax_cfg
        .and_then(|y| y.min_override)
        .or(model.val_min_override)
    {
        ax_y0 = lo;
    }
    if let Some(hi) = y_ax_cfg
        .and_then(|y| y.max_override)
        .or(model.val_max_override)
    {
        ax_y1 = hi.max(ax_y0 + 1e-6);
    }
    if let Some(st) = y_ax_cfg
        .and_then(|y| y.major_unit)
        .or(model.val_major_unit_override)
    {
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
        compute_auto_chart_axis(data_min, data_max, 5, false, true)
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
        let cat_orientation = model
            .axes
            .iter()
            .find(|a| a.scale == AxisScaleKind::Category)
            .map(|a| a.orientation)
            .unwrap_or(AxisOrientation::MinMax);
        // OOXML/Word/LibreOffice horizontal barChart with default minMax orientation plots
        // Category 1 at the bottom rising up to Category N at the top, and Series 1 at the
        // bottom of each category cluster rising to Series M at the top.
        let bottom_to_top = cat_orientation == AxisOrientation::MinMax;
        let gap_ratio = (model.gap_width_pct as f64) / 100.0;
        let cluster_h = if is_stacked {
            (slot_h / (1.0 + gap_ratio)).clamp(48.0, slot_h * 0.80)
        } else {
            (slot_h * (n_ser as f64) / ((n_ser as f64) + gap_ratio)).clamp(60.0, slot_h * 0.80)
        };

        for ci in 0..n_cats {
            let cat_lbl = model
                .series
                .iter()
                .find_map(|s| s.categories.get(ci).cloned())
                .unwrap_or_else(|| format!("{}", ci + 1));
            let visual_ci = if bottom_to_top { n_cats - 1 - ci } else { ci };
            let slot_top = plot_y + ((visual_ci as f64) * slot_h).round() as i32;
            let slot_cy = slot_top + (slot_h * 0.5).round() as i32;
            prims.push(ChartPrimitive::Text {
                x: Twip(plot_x - 85),
                baseline_y: Twip(slot_cy + 55),
                align: ChartTextAlign::Right,
                size_hps: HalfPt(18),
                bold: false,
                color_hex: "595959".to_string(),
                text: cat_lbl.clone(),
            });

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
                    let visual_si = if bottom_to_top { n_ser - 1 - si } else { si };
                    let each_h = (cluster_h / (n_ser as f64)).max(24.0);
                    let top_y = (slot_cy as f64 - cluster_h * 0.5 + (visual_si as f64) * each_h)
                        .round() as i32;
                    let fx = ((v - ax_min) / val_span).clamp(0.0, 1.0);
                    let px = plot_x + ((plot_w as f64) * fx).round() as i32;
                    let bar_h = (each_h - (if n_ser > 1 { 8.0 } else { 0.0 }))
                        .max(18.0)
                        .round() as i32;
                    (top_y, bar_h, zero_x.min(px), zero_x.max(px))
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
