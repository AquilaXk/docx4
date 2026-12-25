//! Axis scale optimization, Extended Wilkinson labeling, logarithmic and date axes,
//! secondary axis pairing, tick mark placement, and OOXML number formatting.

use docx4_units::{DashPatternBits, HalfPt, PointTwip, Twip};
use docx4_xml::XmlElement;

use crate::{ChartPrimitive, ChartTextAlign};

/// Mathematical scale family for a chart axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AxisScaleKind {
    Linear,
    Logarithmic { base: f64 },
    Category,
    Date { unit: DateAxisUnit },
}

/// Time aggregation granularity for OOXML `<c:dateAx>` axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateAxisUnit {
    Days,
    Months,
    Years,
}

/// Tick mark placement relative to the axis baseline (`<c:majorTickMark>` / `<c:minorTickMark>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickMarkPos {
    None,
    Inside,
    Outside,
    Cross,
}

/// Side of the plot area where an axis renders (`<c:axPos>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisPosition {
    Left,
    Right,
    Bottom,
    Top,
}

/// Axis direction (`<c:orientation>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisOrientation {
    MinMax,
    MaxMin,
}

/// Parsed OOXML axis definition (`<c:valAx>`, `<c:catAx>`, `<c:dateAx>`).
#[derive(Debug, Clone, PartialEq)]
pub struct AxisConfig {
    pub ax_id: u32,
    pub cross_ax_id: u32,
    pub position: AxisPosition,
    pub scale: AxisScaleKind,
    pub orientation: AxisOrientation,
    pub min_override: Option<f64>,
    pub max_override: Option<f64>,
    pub major_unit: Option<f64>,
    pub minor_unit: Option<f64>,
    pub show_major_gridlines: bool,
    pub show_minor_gridlines: bool,
    pub major_tick_mark: TickMarkPos,
    pub minor_tick_mark: TickMarkPos,
    pub title: Option<String>,
    pub num_fmt_code: Option<String>,
    pub deleted: bool,
    pub crosses_at: Option<f64>,
}

impl Default for AxisConfig {
    fn default() -> Self {
        Self {
            ax_id: 0,
            cross_ax_id: 0,
            position: AxisPosition::Left,
            scale: AxisScaleKind::Linear,
            orientation: AxisOrientation::MinMax,
            min_override: None,
            max_override: None,
            major_unit: None,
            minor_unit: None,
            show_major_gridlines: true,
            show_minor_gridlines: false,
            major_tick_mark: TickMarkPos::Outside,
            minor_tick_mark: TickMarkPos::None,
            title: None,
            num_fmt_code: None,
            deleted: false,
            crosses_at: None,
        }
    }
}

/// Resolved numeric axis ready for coordinate mapping and grid/tick emission.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAxis {
    pub min: f64,
    pub max: f64,
    pub major_step: f64,
    pub major_ticks: Vec<f64>,
    pub minor_ticks: Vec<f64>,
    pub scale: AxisScaleKind,
    pub orientation: AxisOrientation,
    pub format: ChartNumberFormat,
}

/// Parsed OOXML chart number format descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartNumberFormat {
    pub kind: NumberFormatKind,
    pub decimals: u8,
    pub use_thousands_sep: bool,
    pub currency_symbol: Option<String>,
    pub accounting_parens: bool,
}

/// Number formatting family extracted from `<c:numFmt formatCode="..."/>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberFormatKind {
    General,
    Fixed,
    Currency,
    Percentage,
    Scientific,
    CompactScale,
}

/// Calendar date decomposed from Excel serial dates or ISO-8601 strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CalendarDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

/// Paired primary and secondary axes resolved by `<c:axId>` linkage.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AxisPairRegistry {
    pub primary_x: Option<AxisConfig>,
    pub primary_y: Option<AxisConfig>,
    pub secondary_x: Option<AxisConfig>,
    pub secondary_y: Option<AxisConfig>,
}

/// Result of Extended Wilkinson axis labeling optimization.
#[derive(Debug, Clone, PartialEq)]
pub struct WilkinsonLabeling {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub ticks: Vec<f64>,
    pub score: f64,
}

impl Default for ChartNumberFormat {
    fn default() -> Self {
        Self {
            kind: NumberFormatKind::General,
            decimals: 2,
            use_thousands_sep: false,
            currency_symbol: None,
            accounting_parens: false,
        }
    }
}

impl ResolvedAxis {
    /// Maps a data value onto `[0.0, 1.0]` respecting linear/log scale and axis orientation.
    pub(crate) fn value_to_fraction(&self, val: f64) -> f64 {
        let raw = match self.scale {
            AxisScaleKind::Logarithmic { base } => {
                let b = sanitize_log_base(base);
                let lo = self.min.max(1e-12).log(b);
                let hi = self.max.max(self.min * b).log(b);
                let span = (hi - lo).max(1e-9);
                ((val.max(1e-12).log(b) - lo) / span).clamp(0.0, 1.0)
            }
            _ => {
                let span = (self.max - self.min).max(1e-12);
                ((val - self.min) / span).clamp(0.0, 1.0)
            }
        };
        match self.orientation {
            AxisOrientation::MinMax => raw,
            AxisOrientation::MaxMin => 1.0 - raw,
        }
    }

    /// Formats a tick value according to this axis's resolved number format.
    pub(crate) fn format_tick(&self, val: f64) -> String {
        self.format.format_value(val)
    }
}

/// Extended Wilkinson labeling algorithm (Talbot, Lin & Hanrahan 2010).
///
/// Searches nice step multiples `[1, 5, 2, 2.5, 4, 3]` across density and skip factors
/// using simplicity, coverage, and density objective weights to pick optimal ticks.
pub fn extended_wilkinson_ticks(
    dmin: f64,
    dmax: f64,
    target_ticks: usize,
    only_loose: bool,
) -> WilkinsonLabeling {
    let (lo, hi) = sanitize_data_range(dmin, dmax);
    let m = (target_ticks.max(2)) as f64;
    let q_list = [1.0f64, 5.0, 2.0, 2.5, 4.0, 3.0];
    let weights = [0.25f64, 0.20, 0.50, 0.05];
    let mut best = WilkinsonLabeling {
        min: lo,
        max: hi,
        step: (hi - lo) / m.max(1.0),
        ticks: vec![lo, hi],
        score: -2.0,
    };
    let mut j = 1.0f64;
    while j <= 8.0 {
        for (qi, &q) in q_list.iter().enumerate() {
            let sm = wilkinson_simplicity_max(qi, q_list.len(), j);
            if combine_wilkinson_score(sm, 1.0, 1.0, 1.0, &weights) < best.score {
                break;
            }
            search_wilkinson_k(
                lo,
                hi,
                m,
                q,
                qi,
                q_list.len(),
                j,
                only_loose,
                &weights,
                &mut best,
            );
        }
        j += 1.0;
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn search_wilkinson_k(
    lo: f64,
    hi: f64,
    m: f64,
    q: f64,
    qi: usize,
    q_len: usize,
    j: f64,
    only_loose: bool,
    weights: &[f64; 4],
    best: &mut WilkinsonLabeling,
) {
    let mut k = 2usize;
    while k <= 12 {
        let dm = wilkinson_density_max(k as f64, m);
        let sm = wilkinson_simplicity_max(qi, q_len, j);
        if combine_wilkinson_score(sm, 1.0, dm, 1.0, weights) < best.score {
            k += 1;
            continue;
        }
        let delta = (hi - lo) / (((k + 1) as f64) * j * q);
        let mut z = delta.log10().ceil();
        while z <= delta.log10().ceil() + 3.0 {
            let step = j * q * 10.0f64.powf(z);
            let cm = wilkinson_coverage_max(lo, hi, step * ((k - 1) as f64));
            if combine_wilkinson_score(sm, cm, dm, 1.0, weights) < best.score {
                break;
            }
            evaluate_wilkinson_starts(
                lo, hi, m, q, qi, q_len, j, k, step, only_loose, weights, best,
            );
            z += 1.0;
        }
        k += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_wilkinson_starts(
    lo: f64,
    hi: f64,
    m: f64,
    q: f64,
    qi: usize,
    q_len: usize,
    j: f64,
    k: usize,
    step: f64,
    only_loose: bool,
    weights: &[f64; 4],
    best: &mut WilkinsonLabeling,
) {
    let min_start = ((hi / step).floor() * j - ((k - 1) as f64) * j) as i64;
    let max_start = ((lo / step).ceil() * j) as i64;
    if min_start > max_start || (max_start - min_start) > 64 {
        return;
    }
    for start in min_start..=max_start {
        let lmin = (start as f64) * (step / j);
        let lmax = lmin + step * ((k - 1) as f64);
        if only_loose && (lmin > lo + 1e-9 || lmax < hi - 1e-9) {
            continue;
        }
        let s = wilkinson_simplicity(q, qi, q_len, j, lmin, lmax, step);
        let c = wilkinson_coverage(lo, hi, lmin, lmax);
        let d = wilkinson_density(k as f64, m, lo, hi, lmin, lmax);
        let leg = wilkinson_legibility(step, k);
        let score = combine_wilkinson_score(s, c, d, leg, weights);
        if score > best.score {
            let ticks = build_linear_tick_vec(lmin, lmax, step);
            *best = WilkinsonLabeling {
                min: lmin,
                max: lmax,
                step,
                ticks,
                score,
            };
        }
    }
}

fn wilkinson_simplicity(
    _q: f64,
    qi: usize,
    q_len: usize,
    j: f64,
    lmin: f64,
    lmax: f64,
    step: f64,
) -> f64 {
    let eps = 1e-9;
    let zero_mod = (lmin.rem_euclid(step)).min(step - lmin.rem_euclid(step));
    let v = if zero_mod < eps && lmin <= eps && lmax >= -eps {
        1.0
    } else {
        0.0
    };
    1.0 - (qi as f64) / ((q_len - 1) as f64) - j + v
}

fn wilkinson_simplicity_max(qi: usize, q_len: usize, j: f64) -> f64 {
    1.0 - (qi as f64) / ((q_len - 1) as f64) - j + 1.0
}

fn wilkinson_coverage(dmin: f64, dmax: f64, lmin: f64, lmax: f64) -> f64 {
    let range = (dmax - dmin).max(1e-12);
    let a = dmax - lmax;
    let b = dmin - lmin;
    1.0 - 0.5 * (a * a + b * b) / ((0.1 * range) * (0.1 * range))
}

fn wilkinson_coverage_max(dmin: f64, dmax: f64, span: f64) -> f64 {
    let range = (dmax - dmin).max(1e-12);
    if span > range {
        let half = (span - range) * 0.5;
        1.0 - (half * half) / ((0.1 * range) * (0.1 * range))
    } else {
        1.0
    }
}

fn wilkinson_density(k: f64, m: f64, dmin: f64, dmax: f64, lmin: f64, lmax: f64) -> f64 {
    let r = (k - 1.0) / (lmax - lmin).max(1e-12);
    let rt = (m - 1.0) / (lmax.max(dmax) - lmin.min(dmin)).max(1e-12);
    2.0 - (r / rt).max(rt / r)
}

fn wilkinson_density_max(k: f64, m: f64) -> f64 {
    if k >= m {
        2.0 - (k - 1.0) / (m - 1.0).max(1.0)
    } else {
        1.0
    }
}

fn wilkinson_legibility(step: f64, k: usize) -> f64 {
    let step_pen = if step > 0.0 && step.is_finite() {
        1.0
    } else {
        0.0
    };
    let count_pen = if (3..=9).contains(&k) { 1.0 } else { 0.7 };
    step_pen * count_pen
}

fn combine_wilkinson_score(s: f64, c: f64, d: f64, l: f64, w: &[f64; 4]) -> f64 {
    w[0] * s + w[1] * c + w[2] * d + w[3] * l
}

/// Computes major and minor ticks for a logarithmic scale (`logBase` 2, 10, e, or custom).
pub fn resolve_logarithmic_axis(
    data_min: f64,
    data_max: f64,
    base: f64,
    config: &AxisConfig,
) -> ResolvedAxis {
    let b = sanitize_log_base(base);
    let pos_min = config
        .min_override
        .filter(|&v| v > 0.0 && v.is_finite())
        .unwrap_or_else(|| data_min.max(1e-6));
    let pos_max = config
        .max_override
        .filter(|&v| v > pos_min && v.is_finite())
        .unwrap_or_else(|| data_max.max(pos_min * b));
    let e_lo = pos_min.log(b).floor() as i32;
    let e_hi = pos_max.log(b).ceil().max((e_lo + 1) as f64) as i32;
    let span_exp = (e_hi - e_lo).clamp(1, 24);
    let mut major_ticks = Vec::with_capacity((span_exp + 1) as usize);
    let mut minor_ticks = Vec::new();
    for e in e_lo..=(e_lo + span_exp) {
        let tv = b.powi(e);
        major_ticks.push(tv);
        if e < e_lo + span_exp && (b - 10.0).abs() < 1e-6 {
            for m in 2..=9 {
                minor_ticks.push(tv * (m as f64));
            }
        }
    }
    let min_v = major_ticks.first().copied().unwrap_or(1.0);
    let max_v = major_ticks.last().copied().unwrap_or(b);
    ResolvedAxis {
        min: min_v,
        max: max_v,
        major_step: b,
        major_ticks,
        minor_ticks,
        scale: AxisScaleKind::Logarithmic { base: b },
        orientation: config.orientation,
        format: ChartNumberFormat::parse(config.num_fmt_code.as_deref()),
    }
}

/// Resolves a numeric axis (linear or logarithmic) with overrides and minor ticks.
pub fn resolve_value_axis(
    data_min: f64,
    data_max: f64,
    target_ticks: usize,
    config: &AxisConfig,
) -> ResolvedAxis {
    if let AxisScaleKind::Logarithmic { base } = config.scale {
        return resolve_logarithmic_axis(data_min, data_max, base, config);
    }
    let (auto_min, auto_max, auto_step) =
        crate::compute_nice_axis(data_min, data_max, target_ticks);
    let ax_min = config.min_override.unwrap_or(auto_min);
    let ax_max = config
        .max_override
        .map(|v| v.max(ax_min + 1e-6))
        .unwrap_or(auto_max);
    let major_step = config
        .major_unit
        .filter(|&u| u > 0.0 && u.is_finite())
        .unwrap_or(auto_step);
    let major_ticks = build_linear_tick_vec(ax_min, ax_max, major_step);
    let minor_step = config
        .minor_unit
        .filter(|&u| u > 0.0 && u < major_step)
        .unwrap_or(major_step * 0.2);
    let minor_ticks = if config.show_minor_gridlines || config.minor_tick_mark != TickMarkPos::None
    {
        build_minor_ticks(ax_min, ax_max, minor_step, &major_ticks)
    } else {
        Vec::new()
    };
    ResolvedAxis {
        min: ax_min,
        max: ax_max,
        major_step,
        major_ticks,
        minor_ticks,
        scale: AxisScaleKind::Linear,
        orientation: config.orientation,
        format: ChartNumberFormat::parse(config.num_fmt_code.as_deref()),
    }
}

/// Groups axis definitions into primary and secondary X/Y pairs using `<c:axId>` linkage.
pub fn build_axis_pair_registry(
    axes: &[AxisConfig],
    primary_ax_ids: &[u32],
    secondary_ax_ids: &[u32],
) -> AxisPairRegistry {
    let mut reg = AxisPairRegistry::default();
    for ax in axes {
        let in_primary = primary_ax_ids.contains(&ax.ax_id);
        let is_sec = (!in_primary && secondary_ax_ids.contains(&ax.ax_id))
            || (primary_ax_ids.is_empty()
                && matches!(ax.position, AxisPosition::Right | AxisPosition::Top));
        let is_horiz = matches!(ax.position, AxisPosition::Bottom | AxisPosition::Top);
        match (is_sec, is_horiz) {
            (false, true) => {
                if reg.primary_x.is_none() {
                    reg.primary_x = Some(ax.clone());
                }
            }
            (false, false) => {
                if reg.primary_y.is_none() {
                    reg.primary_y = Some(ax.clone());
                }
            }
            (true, true) => {
                if reg.secondary_x.is_none() {
                    reg.secondary_x = Some(ax.clone());
                }
            }
            (true, false) => {
                if reg.secondary_y.is_none() {
                    reg.secondary_y = Some(ax.clone());
                }
            }
        }
    }
    reg
}

/// Converts an Excel 1900 serial date number into a `CalendarDate`.
pub fn excel_serial_to_date(serial: f64) -> Option<CalendarDate> {
    if !serial.is_finite() || serial < 1.0 || serial > 2_958_465.0 {
        return None;
    }
    let mut days = serial.floor() as i64;
    if days > 60 {
        days -= 1;
    }
    let z = days + 693_900;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    Some(CalendarDate {
        year,
        month: m as u8,
        day: d as u8,
    })
}

/// Parses an ISO `YYYY-MM-DD` date string or Excel serial number into a `CalendarDate`.
pub fn parse_date_category(raw: &str) -> Option<CalendarDate> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() == 3 {
        let y = parts[0].parse::<i32>().ok()?;
        let m = parts[1].parse::<u8>().ok()?;
        let d = parts[2].parse::<u8>().ok()?;
        if (1..=12).contains(&m) && (1..=31).contains(&d) {
            return Some(CalendarDate {
                year: y,
                month: m,
                day: d,
            });
        }
    }
    trimmed.parse::<f64>().ok().and_then(excel_serial_to_date)
}

/// Auto-groups date categories into day, month, or year buckets when cardinality is high.
pub fn group_date_categories(
    raw_labels: &[String],
    values: &[f64],
    forced_unit: Option<DateAxisUnit>,
) -> Option<(DateAxisUnit, Vec<String>, Vec<f64>)> {
    let parsed: Vec<(CalendarDate, f64)> = raw_labels
        .iter()
        .zip(values.iter())
        .filter_map(|(lbl, &v)| Some((parse_date_category(lbl)?, v)))
        .collect();
    if parsed.len() < 2 {
        return None;
    }
    let first = parsed.iter().map(|&(d, _)| d).min()?;
    let last = parsed.iter().map(|&(d, _)| d).max()?;
    let span_months = (last.year - first.year) * 12 + (last.month as i32 - first.month as i32);
    let unit = forced_unit.unwrap_or({
        if span_months >= 36 {
            DateAxisUnit::Years
        } else if parsed.len() > 14 || span_months >= 2 {
            DateAxisUnit::Months
        } else {
            DateAxisUnit::Days
        }
    });
    let mut keys: Vec<String> = Vec::new();
    let mut sums: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    for (d, v) in parsed {
        let key = format_date_bucket(d, unit);
        if !sums.contains_key(&key) {
            keys.push(key.clone());
        }
        *sums.entry(key).or_insert(0.0) += v;
    }
    let out_vals: Vec<f64> = keys
        .iter()
        .map(|k| sums.get(k).copied().unwrap_or(0.0))
        .collect();
    Some((unit, keys, out_vals))
}

impl ChartNumberFormat {
    /// Parses an OOXML `<c:numFmt formatCode="..."/>` string into structured formatting rules.
    pub fn parse(code_opt: Option<&str>) -> Self {
        let code = match code_opt {
            Some(c) if !c.trim().is_empty() && !c.eq_ignore_ascii_case("General") => c.trim(),
            _ => return Self::default(),
        };
        let pos = code.split(';').next().unwrap_or(code);
        let accounting_parens = code.contains('(') && code.contains(')');
        let use_thousands_sep = pos.contains("#,##") || pos.contains("0,0");
        let decimals = count_format_decimals(pos);
        let (kind, currency_symbol) = classify_format_kind(pos);
        Self {
            kind,
            decimals,
            use_thousands_sep: use_thousands_sep && kind != NumberFormatKind::Scientific,
            currency_symbol,
            accounting_parens,
        }
    }

    /// Formats a numeric value using the parsed OOXML formatting rules.
    pub(crate) fn format_value(&self, val: f64) -> String {
        if !val.is_finite() {
            return "0".to_string();
        }
        let v = if val.abs() < 1e-11 { 0.0 } else { val };
        match self.kind {
            NumberFormatKind::General => crate::format_axis_number(v),
            NumberFormatKind::Percentage => {
                format!("{:.prec$}%", v * 100.0, prec = self.decimals as usize)
            }
            NumberFormatKind::Scientific => {
                format!("{:.prec$E}", v, prec = self.decimals as usize)
            }
            NumberFormatKind::CompactScale => format_compact_magnitude(v, self.decimals),
            NumberFormatKind::Currency => {
                let sym = self.currency_symbol.as_deref().unwrap_or("$");
                let body = format_fixed_grouped(v.abs(), self.decimals, self.use_thousands_sep);
                if v < 0.0 && self.accounting_parens {
                    format!("({}{})", sym, body)
                } else if v < 0.0 {
                    format!("-{}{}", sym, body)
                } else {
                    format!("{}{}", sym, body)
                }
            }
            NumberFormatKind::Fixed => {
                let body = format_fixed_grouped(v.abs(), self.decimals, self.use_thousands_sep);
                if v < 0.0 && self.accounting_parens {
                    format!("({})", body)
                } else if v < 0.0 {
                    format!("-{}", body)
                } else {
                    body
                }
            }
        }
    }
}

/// Parses a `<c:valAx>`, `<c:catAx>`, or `<c:dateAx>` XML element into `AxisConfig`.
pub fn parse_axis_element(el: &XmlElement) -> AxisConfig {
    let mut cfg = AxisConfig::default();
    if el.local_name() == "catAx" {
        cfg.scale = AxisScaleKind::Category;
        cfg.position = AxisPosition::Bottom;
        cfg.show_major_gridlines = false;
    } else if el.local_name() == "dateAx" {
        cfg.scale = AxisScaleKind::Date {
            unit: DateAxisUnit::Days,
        };
        cfg.position = AxisPosition::Bottom;
        cfg.show_major_gridlines = false;
    } else {
        cfg.show_major_gridlines = false;
    }
    for c in el.child_elements() {
        apply_axis_child(c, &mut cfg);
    }
    cfg
}

fn apply_axis_child(c: &XmlElement, cfg: &mut AxisConfig) {
    match c.local_name() {
        "axId" => {
            cfg.ax_id = c
                .attr("val")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0)
        }
        "crossAx" => {
            cfg.cross_ax_id = c
                .attr("val")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0)
        }
        "delete" => {
            cfg.deleted = c
                .attr("val")
                .map(|v| v != "0" && v != "false")
                .unwrap_or(true)
        }
        "axPos" => cfg.position = parse_axis_pos(c.attr("val")),
        "scaling" => parse_scaling_element(c, cfg),
        "majorGridlines" => cfg.show_major_gridlines = true,
        "minorGridlines" => cfg.show_minor_gridlines = true,
        "majorTickMark" => cfg.major_tick_mark = parse_tick_mark_pos(c.attr("val")),
        "minorTickMark" => cfg.minor_tick_mark = parse_tick_mark_pos(c.attr("val")),
        "majorUnit" => cfg.major_unit = parse_pos_f64_attr(c),
        "minorUnit" => cfg.minor_unit = parse_pos_f64_attr(c),
        "majorTimeUnit" => {
            cfg.scale = AxisScaleKind::Date {
                unit: parse_date_unit(c.attr("val")),
            }
        }
        "numFmt" => cfg.num_fmt_code = c.attr("formatCode").map(str::to_string),
        "crossesAt" => cfg.crosses_at = c.attr("val").and_then(|v| v.parse::<f64>().ok()),
        "title" => {
            let t = extract_axis_title_text(c);
            if !t.is_empty() {
                cfg.title = Some(t);
            }
        }
        _ => {}
    }
}

fn classify_format_kind(pos: &str) -> (NumberFormatKind, Option<String>) {
    if pos.contains('%') {
        (NumberFormatKind::Percentage, None)
    } else if pos.contains("E+") || pos.contains("e+") || pos.contains("E-") {
        (NumberFormatKind::Scientific, None)
    } else if let Some(sym) = detect_currency_symbol(pos) {
        (NumberFormatKind::Currency, Some(sym))
    } else if pos.ends_with(',') && !pos.ends_with(",,") {
        (NumberFormatKind::CompactScale, None)
    } else {
        (NumberFormatKind::Fixed, None)
    }
}

fn parse_axis_pos(val: Option<&str>) -> AxisPosition {
    match val.unwrap_or("l") {
        "r" => AxisPosition::Right,
        "b" => AxisPosition::Bottom,
        "t" => AxisPosition::Top,
        _ => AxisPosition::Left,
    }
}

fn parse_date_unit(val: Option<&str>) -> DateAxisUnit {
    match val.unwrap_or("days") {
        "years" => DateAxisUnit::Years,
        "months" => DateAxisUnit::Months,
        _ => DateAxisUnit::Days,
    }
}

fn parse_pos_f64_attr(el: &XmlElement) -> Option<f64> {
    el.attr("val")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|&u| u > 0.0 && u.is_finite())
}

fn parse_scaling_element(el: &XmlElement, cfg: &mut AxisConfig) {
    for sc in el.child_elements() {
        match sc.local_name() {
            "orientation" => {
                cfg.orientation = if sc.attr("val") == Some("maxMin") {
                    AxisOrientation::MaxMin
                } else {
                    AxisOrientation::MinMax
                };
            }
            "logBase" => {
                if let Some(b) = sc.attr("val").and_then(|v| v.parse::<f64>().ok()) {
                    cfg.scale = AxisScaleKind::Logarithmic {
                        base: sanitize_log_base(b),
                    };
                }
            }
            "min" => {
                cfg.min_override = sc
                    .attr("val")
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|v| v.is_finite());
            }
            "max" => {
                cfg.max_override = sc
                    .attr("val")
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|v| v.is_finite());
            }
            _ => {}
        }
    }
}

/// Emits gridlines, tick marks, labels, and optional axis title for a primary or secondary Y-axis.
#[allow(clippy::too_many_arguments)]
pub fn emit_vertical_axis_primitives(
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    plot_h: i32,
    resolved: &ResolvedAxis,
    cfg: &AxisConfig,
    is_right_side: bool,
    prims: &mut Vec<ChartPrimitive>,
) {
    if cfg.deleted {
        return;
    }
    let axis_x = if is_right_side {
        plot_x + plot_w
    } else {
        plot_x
    };
    emit_vertical_minor_ticks(
        plot_x,
        plot_y,
        plot_w,
        plot_h,
        axis_x,
        resolved,
        cfg,
        is_right_side,
        prims,
    );
    for &tv in &resolved.major_ticks {
        let py =
            plot_y + plot_h - ((plot_h as f64) * resolved.value_to_fraction(tv)).round() as i32;
        if (cfg.show_major_gridlines || tv.abs() < 1e-9) && !is_right_side {
            emit_horizontal_gridline(plot_x, plot_x + plot_w, py, tv.abs() < 1e-9, prims);
        }
        emit_vertical_tick_mark(axis_x, py, 65, cfg.major_tick_mark, is_right_side, prims);
        let (lbl_x, align) = if is_right_side {
            (axis_x + 95, ChartTextAlign::Left)
        } else {
            (axis_x - 85, ChartTextAlign::Right)
        };
        prims.push(ChartPrimitive::Text {
            x: Twip(lbl_x),
            baseline_y: Twip(py + 55),
            align,
            size_hps: HalfPt(18),
            bold: false,
            color_hex: "595959".to_string(),
            text: resolved.format_tick(tv),
        });
    }
    emit_axis_title_if_present(
        plot_x,
        plot_y,
        plot_w,
        plot_h,
        cfg,
        is_right_side,
        false,
        prims,
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_vertical_minor_ticks(
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    plot_h: i32,
    axis_x: i32,
    resolved: &ResolvedAxis,
    cfg: &AxisConfig,
    is_right_side: bool,
    prims: &mut Vec<ChartPrimitive>,
) {
    if !cfg.show_minor_gridlines && cfg.minor_tick_mark == TickMarkPos::None {
        return;
    }
    for &mv in &resolved.minor_ticks {
        let py =
            plot_y + plot_h - ((plot_h as f64) * resolved.value_to_fraction(mv)).round() as i32;
        if cfg.show_minor_gridlines && !is_right_side {
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![
                    PointTwip::new(plot_x, py),
                    PointTwip::new(plot_x + plot_w, py),
                ],
                closed: false,
                stroke_twip: Twip(8),
                dash: DashPatternBits::DOT,
                stroke_hex: "EAECEF".to_string(),
            });
        }
        emit_vertical_tick_mark(axis_x, py, 42, cfg.minor_tick_mark, is_right_side, prims);
    }
}

fn emit_horizontal_gridline(
    x0: i32,
    x1: i32,
    py: i32,
    is_zero: bool,
    prims: &mut Vec<ChartPrimitive>,
) {
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![PointTwip::new(x0, py), PointTwip::new(x1, py)],
        closed: false,
        stroke_twip: Twip(if is_zero { 18 } else { 12 }),
        dash: DashPatternBits::SOLID,
        stroke_hex: if is_zero { "BFBFBF" } else { "D9D9D9" }.to_string(),
    });
}

/// Emits gridlines, tick marks, labels, and optional axis title for a horizontal numeric X-axis.
#[allow(clippy::too_many_arguments)]
pub fn emit_horizontal_numeric_axis_primitives(
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    plot_h: i32,
    resolved: &ResolvedAxis,
    cfg: &AxisConfig,
    prims: &mut Vec<ChartPrimitive>,
) {
    if cfg.deleted {
        return;
    }
    let axis_y = plot_y + plot_h;
    emit_horizontal_minor_ticks(plot_x, plot_y, plot_w, axis_y, resolved, cfg, prims);
    for &tv in &resolved.major_ticks {
        let px = plot_x + ((plot_w as f64) * resolved.value_to_fraction(tv)).round() as i32;
        if cfg.show_major_gridlines {
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![PointTwip::new(px, plot_y), PointTwip::new(px, axis_y)],
                closed: false,
                stroke_twip: Twip(12),
                dash: DashPatternBits::SOLID,
                stroke_hex: "E5E7EB".to_string(),
            });
        }
        emit_horizontal_tick_mark(px, axis_y, 65, cfg.major_tick_mark, prims);
        prims.push(ChartPrimitive::Text {
            x: Twip(px),
            baseline_y: Twip(axis_y + 210),
            align: ChartTextAlign::Center,
            size_hps: HalfPt(18),
            bold: false,
            color_hex: "595959".to_string(),
            text: resolved.format_tick(tv),
        });
    }
    emit_axis_title_if_present(plot_x, plot_y, plot_w, plot_h, cfg, false, true, prims);
}

#[allow(clippy::too_many_arguments)]
fn emit_horizontal_minor_ticks(
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    axis_y: i32,
    resolved: &ResolvedAxis,
    cfg: &AxisConfig,
    prims: &mut Vec<ChartPrimitive>,
) {
    for &mv in &resolved.minor_ticks {
        let px = plot_x + ((plot_w as f64) * resolved.value_to_fraction(mv)).round() as i32;
        if cfg.show_minor_gridlines {
            prims.push(ChartPrimitive::StrokePolyline {
                points: vec![PointTwip::new(px, plot_y), PointTwip::new(px, axis_y)],
                closed: false,
                stroke_twip: Twip(8),
                dash: DashPatternBits::DOT,
                stroke_hex: "EFEFEF".to_string(),
            });
        }
        emit_horizontal_tick_mark(px, axis_y, 42, cfg.minor_tick_mark, prims);
    }
}

fn emit_vertical_tick_mark(
    axis_x: i32,
    py: i32,
    len: i32,
    pos: TickMarkPos,
    is_right_side: bool,
    prims: &mut Vec<ChartPrimitive>,
) {
    let dir = if is_right_side { 1 } else { -1 };
    let (x0, x1) = match pos {
        TickMarkPos::None => return,
        TickMarkPos::Outside => (axis_x, axis_x + dir * len),
        TickMarkPos::Inside => (axis_x, axis_x - dir * len),
        TickMarkPos::Cross => (axis_x - len / 2, axis_x + len / 2),
    };
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![PointTwip::new(x0, py), PointTwip::new(x1, py)],
        closed: false,
        stroke_twip: Twip(12),
        dash: DashPatternBits::SOLID,
        stroke_hex: "8C8C8C".to_string(),
    });
}

fn emit_horizontal_tick_mark(
    px: i32,
    axis_y: i32,
    len: i32,
    pos: TickMarkPos,
    prims: &mut Vec<ChartPrimitive>,
) {
    let (y0, y1) = match pos {
        TickMarkPos::None => return,
        TickMarkPos::Outside => (axis_y, axis_y + len),
        TickMarkPos::Inside => (axis_y - len, axis_y),
        TickMarkPos::Cross => (axis_y - len / 2, axis_y + len / 2),
    };
    prims.push(ChartPrimitive::StrokePolyline {
        points: vec![PointTwip::new(px, y0), PointTwip::new(px, y1)],
        closed: false,
        stroke_twip: Twip(12),
        dash: DashPatternBits::SOLID,
        stroke_hex: "8C8C8C".to_string(),
    });
}

#[allow(clippy::too_many_arguments)]
fn emit_axis_title_if_present(
    plot_x: i32,
    plot_y: i32,
    plot_w: i32,
    plot_h: i32,
    cfg: &AxisConfig,
    is_right_side: bool,
    is_horizontal: bool,
    prims: &mut Vec<ChartPrimitive>,
) {
    let title = match &cfg.title {
        Some(t) if !t.trim().is_empty() => t.trim(),
        _ => return,
    };
    let (tx, ty, align, hps) = if is_horizontal {
        (
            plot_x + plot_w / 2,
            plot_y + plot_h + 390,
            ChartTextAlign::Center,
            HalfPt(20),
        )
    } else if is_right_side {
        (
            plot_x + plot_w + 120,
            plot_y - 70,
            ChartTextAlign::Left,
            HalfPt(18),
        )
    } else {
        (plot_x - 80, plot_y - 70, ChartTextAlign::Right, HalfPt(18))
    };
    prims.push(ChartPrimitive::Text {
        x: Twip(tx),
        baseline_y: Twip(ty),
        align,
        size_hps: hps,
        bold: true,
        color_hex: "404040".to_string(),
        text: title.to_string(),
    });
}

fn sanitize_data_range(dmin: f64, dmax: f64) -> (f64, f64) {
    let lo = if dmin.is_finite() { dmin } else { 0.0 };
    let hi = if dmax.is_finite() { dmax } else { lo + 1.0 };
    if (hi - lo).abs() < 1e-12 {
        (lo, lo + 1.0)
    } else if lo < hi {
        (lo, hi)
    } else {
        (hi, lo)
    }
}

fn sanitize_log_base(base: f64) -> f64 {
    if base.is_finite() && (2.0..=1000.0).contains(&base) {
        base
    } else {
        10.0
    }
}

fn build_linear_tick_vec(min_v: f64, max_v: f64, step: f64) -> Vec<f64> {
    let safe_step = step.abs().max(1e-9);
    let mut ticks = Vec::new();
    let mut tv = min_v;
    let mut guard = 0usize;
    while tv <= max_v + safe_step * 0.05 && guard < 40 {
        let cleaned = if tv.abs() < safe_step * 1e-9 { 0.0 } else { tv };
        ticks.push(cleaned);
        tv += safe_step;
        guard += 1;
    }
    ticks
}

fn build_minor_ticks(min_v: f64, max_v: f64, minor_step: f64, majors: &[f64]) -> Vec<f64> {
    let safe_step = minor_step.abs().max(1e-9);
    let mut out = Vec::new();
    let mut tv = min_v + safe_step;
    let mut guard = 0usize;
    while tv < max_v - safe_step * 0.05 && guard < 160 {
        let on_major = majors.iter().any(|&m| (m - tv).abs() < safe_step * 0.15);
        if !on_major {
            out.push(tv);
        }
        tv += safe_step;
        guard += 1;
    }
    out
}

fn format_date_bucket(d: CalendarDate, unit: DateAxisUnit) -> String {
    match unit {
        DateAxisUnit::Years => format!("{:04}", d.year),
        DateAxisUnit::Months => format!("{:04}-{:02}", d.year, d.month),
        DateAxisUnit::Days => format!("{:04}-{:02}-{:02}", d.year, d.month, d.day),
    }
}

fn count_format_decimals(part: &str) -> u8 {
    let after_dot = match part.split('.').nth(1) {
        Some(s) => s,
        None => return 0,
    };
    let mut count = 0u8;
    for ch in after_dot.chars() {
        if ch == '0' || ch == '#' {
            count = count.saturating_add(1);
        } else {
            break;
        }
    }
    count.min(6)
}

fn detect_currency_symbol(part: &str) -> Option<String> {
    for sym in ["$", "€", "£", "¥", "₩"] {
        if part.contains(sym) {
            return Some(sym.to_string());
        }
    }
    None
}

fn format_compact_magnitude(v: f64, decimals: u8) -> String {
    let av = v.abs();
    let prec = decimals.min(2) as usize;
    if av >= 1_000_000_000.0 {
        format!("{:.prec$}B", v / 1_000_000_000.0, prec = prec)
    } else if av >= 1_000_000.0 {
        format!("{:.prec$}M", v / 1_000_000.0, prec = prec)
    } else if av >= 1_000.0 {
        format!("{:.prec$}K", v / 1_000.0, prec = prec)
    } else {
        format!("{:.prec$}", v, prec = prec)
    }
}

fn format_fixed_grouped(abs_val: f64, decimals: u8, grouped: bool) -> String {
    let raw = format!("{:.prec$}", abs_val, prec = decimals as usize);
    if !grouped {
        return raw;
    }
    let mut split = raw.split('.');
    let int_part = split.next().unwrap_or("0");
    let frac_part = split.next();
    let bytes = int_part.as_bytes();
    let mut out = String::with_capacity(raw.len() + bytes.len() / 3);
    for (idx, &b) in bytes.iter().enumerate() {
        let rem = bytes.len() - idx;
        if idx > 0 && rem % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    if let Some(frac) = frac_part {
        out.push('.');
        out.push_str(frac);
    }
    out
}

fn parse_tick_mark_pos(val: Option<&str>) -> TickMarkPos {
    match val {
        Some("none") => TickMarkPos::None,
        Some("in") => TickMarkPos::Inside,
        Some("cross") => TickMarkPos::Cross,
        _ => TickMarkPos::Outside,
    }
}

fn extract_axis_title_text(el: &XmlElement) -> String {
    let mut parts = Vec::new();
    collect_axis_text_leaves(el, &mut parts);
    parts.join("").trim().to_string()
}

fn collect_axis_text_leaves(el: &XmlElement, out: &mut Vec<String>) {
    if el.local_name() == "t" || el.local_name() == "v" {
        let s = el.text_concat();
        if !s.is_empty() {
            out.push(s);
        }
        return;
    }
    for c in el.child_elements() {
        collect_axis_text_leaves(c, out);
    }
}
