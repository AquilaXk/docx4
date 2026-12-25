//! Statistical analysis and OOXML trendline regression solvers for `docx4-chart`.
//!
//! Implements OLS linear regression with exact `R²` and residual variance, degree 2..=6
//! polynomial regression via centered Householder QR factorization, exponential, logarithmic,
//! power, and moving-average trendlines, forward/backward forecasting, and descriptive statistics.

use docx4_units::DashPatternBits;
use docx4_xml::XmlElement;

/// Supported ECMA-376 DrawingML Chart trendline model families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendlineKind {
    Linear,
    Polynomial { order: u8 },
    Exponential,
    Logarithmic,
    Power,
    MovingAverage { period: usize },
}

/// Parsed `<c:trendline>` configuration attached to a chart series.
#[derive(Debug, Clone, PartialEq)]
pub struct TrendlineSpec {
    pub kind: TrendlineKind,
    pub name: Option<String>,
    pub display_eq: bool,
    pub display_r_squared: bool,
    pub disp_eq_override: Option<bool>,
    pub disp_r_sqr_override: Option<bool>,
    pub intercept_override: Option<f64>,
    pub forward: f64,
    pub backward: f64,
    pub color_hex: Option<String>,
    pub dash: DashPatternBits,
}

impl Default for TrendlineSpec {
    fn default() -> Self {
        Self {
            kind: TrendlineKind::Linear,
            name: None,
            display_eq: false,
            display_r_squared: false,
            disp_eq_override: None,
            disp_r_sqr_override: None,
            intercept_override: None,
            forward: 0.0,
            backward: 0.0,
            color_hex: None,
            dash: DashPatternBits::DASH,
        }
    }
}

/// Exact ordinary least squares linear regression summary with `R²` and standard errors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearRegressionResult {
    pub intercept: f64,
    pub slope: f64,
    pub r_squared: f64,
    pub residual_variance: f64,
    pub std_error_slope: f64,
    pub std_error_intercept: f64,
    pub sample_count: usize,
}

/// Fitted trendline model capable of evaluation, curve sampling, and equation formatting.
#[derive(Debug, Clone, PartialEq)]
pub struct TrendlineFit {
    pub kind: TrendlineKind,
    pub coefficients: Vec<f64>,
    pub r_squared: Option<f64>,
    pub residual_variance: f64,
    pub rmse: f64,
    pub mae: f64,
    pub moving_avg_points: Vec<(f64, f64)>,
    pub domain_min: f64,
    pub domain_max: f64,
}

/// Descriptive summary statistics used by box-and-whisker plots and error bars.
#[derive(Debug, Clone, PartialEq)]
pub struct DescriptiveStats {
    pub count: usize,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub median: f64,
    pub q1: f64,
    pub q3: f64,
    pub iqr: f64,
    pub whisker_low: f64,
    pub whisker_high: f64,
    pub sample_variance: f64,
    pub pop_variance: f64,
    pub sample_std_dev: f64,
    pub pop_std_dev: f64,
    pub std_error: f64,
    pub outliers: Vec<f64>,
}

/// Quartile interpolation convention used for box-and-whisker charts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuartileMethod {
    Exclusive,
    Inclusive,
}

/// Computes OLS linear regression `y = intercept + slope * x` with exact `R²` and residual variance.
pub fn compute_linear_regression_with_r2(xs: &[f64], ys: &[f64]) -> Option<LinearRegressionResult> {
    let pairs = collect_finite_pairs(xs, ys);
    let n = pairs.len();
    if n < 2 {
        return None;
    }
    let nf = n as f64;
    let mean_x = pairs.iter().map(|&(x, _)| x).sum::<f64>() / nf;
    let mean_y = pairs.iter().map(|&(_, y)| y).sum::<f64>() / nf;
    let (sxx, sxy, syy) = accumulate_centered_moments(&pairs, mean_x, mean_y);
    if sxx.abs() < 1e-15 {
        return None;
    }
    let slope = sxy / sxx;
    let intercept = mean_y - slope * mean_x;
    let ss_res: f64 = pairs
        .iter()
        .map(|&(x, y)| (y - (intercept + slope * x)).powi(2))
        .sum();
    let dof = (n.saturating_sub(2)).max(1) as f64;
    let residual_variance = ss_res / dof;
    let std_error_slope = (residual_variance / sxx).max(0.0).sqrt();
    let std_error_intercept = (residual_variance * (1.0 / nf + (mean_x * mean_x) / sxx))
        .max(0.0)
        .sqrt();
    Some(LinearRegressionResult {
        intercept,
        slope,
        r_squared: compute_r_squared_from_sums(ss_res, syy),
        residual_variance,
        std_error_slope,
        std_error_intercept,
        sample_count: n,
    })
}

fn accumulate_centered_moments(pairs: &[(f64, f64)], mean_x: f64, mean_y: f64) -> (f64, f64, f64) {
    let (mut sxx, mut sxy, mut syy) = (0.0f64, 0.0f64, 0.0f64);
    for &(x, y) in pairs {
        let dx = x - mean_x;
        let dy = y - mean_y;
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
    }
    (sxx, sxy, syy)
}

/// Computes OLS linear regression constrained through a fixed y-intercept `(0, b0)`.
pub fn solve_linear_ols_forced_intercept(
    xs: &[f64],
    ys: &[f64],
    b0: f64,
) -> Option<LinearRegressionResult> {
    let pairs = collect_finite_pairs(xs, ys);
    let n = pairs.len();
    if n < 2 || !b0.is_finite() {
        return None;
    }
    let mut sum_xx = 0.0f64;
    let mut sum_xy = 0.0f64;
    for &(x, y) in &pairs {
        sum_xx += x * x;
        sum_xy += x * (y - b0);
    }
    if sum_xx.abs() < 1e-15 {
        return None;
    }
    let slope = sum_xy / sum_xx;
    let mean_y = pairs.iter().map(|&(_, y)| y).sum::<f64>() / (n as f64);
    let mut ss_res = 0.0f64;
    let mut ss_tot = 0.0f64;
    for &(x, y) in &pairs {
        let err = y - (b0 + slope * x);
        ss_res += err * err;
        let dy = y - mean_y;
        ss_tot += dy * dy;
    }
    let dof = (n.saturating_sub(1)).max(1) as f64;
    let residual_variance = ss_res / dof;
    Some(LinearRegressionResult {
        intercept: b0,
        slope,
        r_squared: compute_r_squared_from_sums(ss_res, ss_tot),
        residual_variance,
        std_error_slope: (residual_variance / sum_xx).max(0.0).sqrt(),
        std_error_intercept: 0.0,
        sample_count: n,
    })
}

/// Fits a polynomial of degree `2..=6` using centered Householder QR factorization.
pub fn fit_polynomial_qr(
    xs: &[f64],
    ys: &[f64],
    degree: usize,
    forced_intercept: Option<f64>,
) -> Option<TrendlineFit> {
    let deg = degree.clamp(1, 6);
    let pairs = collect_finite_pairs(xs, ys);
    let n = pairs.len();
    if n < deg + 1 {
        return None;
    }
    let (domain_min, domain_max) = pair_x_bounds(&pairs)?;
    let coeffs = if let Some(b0) = forced_intercept.filter(|v| v.is_finite()) {
        solve_polynomial_forced_intercept(&pairs, deg, b0)?
    } else {
        solve_polynomial_centered_qr(&pairs, deg)?
    };
    let preds: Vec<f64> = pairs
        .iter()
        .map(|&(x, _)| eval_horner(&coeffs, x))
        .collect();
    let (r2, res_var, rmse, mae) = compute_fit_metrics(&pairs, &preds, deg + 1);
    Some(TrendlineFit {
        kind: TrendlineKind::Polynomial { order: deg as u8 },
        coefficients: coeffs,
        r_squared: Some(r2),
        residual_variance: res_var,
        rmse,
        mae,
        moving_avg_points: Vec::new(),
        domain_min,
        domain_max,
    })
}

/// Fits an exponential model `y = a * exp(b * x)` with log-linear initialization and Gauss-Newton polish.
pub fn fit_exponential(
    xs: &[f64],
    ys: &[f64],
    forced_intercept: Option<f64>,
) -> Option<TrendlineFit> {
    let pairs: Vec<(f64, f64)> = collect_finite_pairs(xs, ys)
        .into_iter()
        .filter(|&(_, y)| y > 0.0)
        .collect();
    if pairs.len() < 2 {
        return None;
    }
    let (domain_min, domain_max) = pair_x_bounds(&pairs)?;
    let x_vec: Vec<f64> = pairs.iter().map(|&(x, _)| x).collect();
    let ln_y: Vec<f64> = pairs.iter().map(|&(_, y)| y.ln()).collect();
    let lin = if let Some(b0) = forced_intercept.filter(|&v| v.is_finite() && v > 0.0) {
        solve_linear_ols_forced_intercept(&x_vec, &ln_y, b0.ln())?
    } else {
        compute_linear_regression_with_r2(&x_vec, &ln_y)?
    };
    let mut a = lin.intercept.exp();
    let mut b = lin.slope;
    if forced_intercept.is_none() {
        (a, b) = refine_exponential_gauss_newton(&pairs, a, b, 6);
    }
    if !a.is_finite() || !b.is_finite() {
        return None;
    }
    let preds: Vec<f64> = pairs.iter().map(|&(x, _)| a * (b * x).exp()).collect();
    let (r2, res_var, rmse, mae) = compute_fit_metrics(&pairs, &preds, 2);
    Some(TrendlineFit {
        kind: TrendlineKind::Exponential,
        coefficients: vec![a, b],
        r_squared: Some(r2),
        residual_variance: res_var,
        rmse,
        mae,
        moving_avg_points: Vec::new(),
        domain_min,
        domain_max,
    })
}

/// Fits a logarithmic model `y = a * ln(x) + b` over positive `x` samples.
pub fn fit_logarithmic(xs: &[f64], ys: &[f64]) -> Option<TrendlineFit> {
    let pairs: Vec<(f64, f64)> = collect_finite_pairs(xs, ys)
        .into_iter()
        .filter(|&(x, _)| x > 0.0)
        .collect();
    if pairs.len() < 2 {
        return None;
    }
    let (domain_min, domain_max) = pair_x_bounds(&pairs)?;
    let ln_x: Vec<f64> = pairs.iter().map(|&(x, _)| x.ln()).collect();
    let y_vec: Vec<f64> = pairs.iter().map(|&(_, y)| y).collect();
    let lin = compute_linear_regression_with_r2(&ln_x, &y_vec)?;
    let preds: Vec<f64> = pairs
        .iter()
        .map(|&(x, _)| lin.slope * x.ln() + lin.intercept)
        .collect();
    let (r2, res_var, rmse, mae) = compute_fit_metrics(&pairs, &preds, 2);
    Some(TrendlineFit {
        kind: TrendlineKind::Logarithmic,
        coefficients: vec![lin.slope, lin.intercept],
        r_squared: Some(r2),
        residual_variance: res_var,
        rmse,
        mae,
        moving_avg_points: Vec::new(),
        domain_min,
        domain_max,
    })
}

/// Fits a power-law model `y = a * x^b` over strictly positive `(x, y)` pairs.
pub fn fit_power(xs: &[f64], ys: &[f64]) -> Option<TrendlineFit> {
    let pairs: Vec<(f64, f64)> = collect_finite_pairs(xs, ys)
        .into_iter()
        .filter(|&(x, y)| x > 0.0 && y > 0.0)
        .collect();
    if pairs.len() < 2 {
        return None;
    }
    let (domain_min, domain_max) = pair_x_bounds(&pairs)?;
    let ln_x: Vec<f64> = pairs.iter().map(|&(x, _)| x.ln()).collect();
    let ln_y: Vec<f64> = pairs.iter().map(|&(_, y)| y.ln()).collect();
    let lin = compute_linear_regression_with_r2(&ln_x, &ln_y)?;
    let a = lin.intercept.exp();
    let b = lin.slope;
    if !a.is_finite() || !b.is_finite() {
        return None;
    }
    let preds: Vec<f64> = pairs.iter().map(|&(x, _)| a * x.powf(b)).collect();
    let (r2, res_var, rmse, mae) = compute_fit_metrics(&pairs, &preds, 2);
    Some(TrendlineFit {
        kind: TrendlineKind::Power,
        coefficients: vec![a, b],
        r_squared: Some(r2),
        residual_variance: res_var,
        rmse,
        mae,
        moving_avg_points: Vec::new(),
        domain_min,
        domain_max,
    })
}

/// Computes a trailing simple moving average of window `period` over sorted `(x, y)` pairs.
pub fn fit_moving_average(xs: &[f64], ys: &[f64], period: usize) -> Option<TrendlineFit> {
    let mut pairs = collect_finite_pairs(xs, ys);
    let k = period.max(2);
    if pairs.len() < k {
        return None;
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (domain_min, domain_max) = pair_x_bounds(&pairs)?;
    let mut ma_pts = Vec::with_capacity(pairs.len() - k + 1);
    let mut window_sum: f64 = pairs[..k].iter().map(|&(_, y)| y).sum();
    ma_pts.push((pairs[k - 1].0, window_sum / (k as f64)));
    for i in k..pairs.len() {
        window_sum += pairs[i].1 - pairs[i - k].1;
        ma_pts.push((pairs[i].0, window_sum / (k as f64)));
    }
    let tail_pairs = &pairs[(k - 1)..];
    let preds: Vec<f64> = ma_pts.iter().map(|&(_, y)| y).collect();
    let (_, res_var, rmse, mae) = compute_fit_metrics(tail_pairs, &preds, 1);
    Some(TrendlineFit {
        kind: TrendlineKind::MovingAverage { period: k },
        coefficients: Vec::new(),
        r_squared: None,
        residual_variance: res_var,
        rmse,
        mae,
        moving_avg_points: ma_pts,
        domain_min,
        domain_max,
    })
}

/// Dispatches trendline fitting from a parsed `TrendlineSpec` and series coordinates.
pub fn fit_trendline(spec: &TrendlineSpec, xs: &[f64], ys: &[f64]) -> Option<TrendlineFit> {
    match spec.kind {
        TrendlineKind::Linear => fit_linear_trendline(xs, ys, spec.intercept_override),
        TrendlineKind::Polynomial { order } => {
            fit_polynomial_qr(xs, ys, order as usize, spec.intercept_override)
        }
        TrendlineKind::Exponential => fit_exponential(xs, ys, spec.intercept_override),
        TrendlineKind::Logarithmic => fit_logarithmic(xs, ys),
        TrendlineKind::Power => fit_power(xs, ys),
        TrendlineKind::MovingAverage { period } => fit_moving_average(xs, ys, period),
    }
}

/// Fits a linear trendline into the unified `TrendlineFit` representation.
fn fit_linear_trendline(
    xs: &[f64],
    ys: &[f64],
    intercept_override: Option<f64>,
) -> Option<TrendlineFit> {
    let pairs = collect_finite_pairs(xs, ys);
    let (domain_min, domain_max) = pair_x_bounds(&pairs)?;
    let reg = if let Some(b0) = intercept_override.filter(|v| v.is_finite()) {
        solve_linear_ols_forced_intercept(xs, ys, b0)?
    } else {
        compute_linear_regression_with_r2(xs, ys)?
    };
    let preds: Vec<f64> = pairs
        .iter()
        .map(|&(x, _)| reg.intercept + reg.slope * x)
        .collect();
    let (_, res_var, rmse, mae) = compute_fit_metrics(&pairs, &preds, 2);
    Some(TrendlineFit {
        kind: TrendlineKind::Linear,
        coefficients: vec![reg.intercept, reg.slope],
        r_squared: Some(reg.r_squared),
        residual_variance: res_var,
        rmse,
        mae,
        moving_avg_points: Vec::new(),
        domain_min,
        domain_max,
    })
}

impl TrendlineFit {
    /// Evaluates the fitted model at `x`, returning `None` outside the mathematical domain.
    pub fn evaluate(&self, x: f64) -> Option<f64> {
        if !x.is_finite() {
            return None;
        }
        match self.kind {
            TrendlineKind::Linear | TrendlineKind::Polynomial { .. } => {
                let y = eval_horner(&self.coefficients, x);
                y.is_finite().then_some(y)
            }
            TrendlineKind::Exponential => {
                let a = *self.coefficients.first()?;
                let b = *self.coefficients.get(1)?;
                let y = a * (b * x).exp();
                y.is_finite().then_some(y)
            }
            TrendlineKind::Logarithmic => {
                if x <= 0.0 {
                    return None;
                }
                let a = *self.coefficients.first()?;
                let b = *self.coefficients.get(1)?;
                let y = a * x.ln() + b;
                y.is_finite().then_some(y)
            }
            TrendlineKind::Power => {
                if x <= 0.0 {
                    return None;
                }
                let a = *self.coefficients.first()?;
                let b = *self.coefficients.get(1)?;
                let y = a * x.powf(b);
                y.is_finite().then_some(y)
            }
            TrendlineKind::MovingAverage { .. } => interpolate_polyline(&self.moving_avg_points, x),
        }
    }

    /// Samples `(x, y)` curve vertices including optional backward and forward extrapolation.
    pub(crate) fn sample_curve(
        &self,
        backward: f64,
        forward: f64,
        sample_count: usize,
    ) -> Vec<(f64, f64)> {
        if matches!(self.kind, TrendlineKind::MovingAverage { .. }) {
            return self.moving_avg_points.clone();
        }
        let mut x0 = self.domain_min - backward.max(0.0);
        let x1 = self.domain_max + forward.max(0.0);
        if matches!(self.kind, TrendlineKind::Logarithmic | TrendlineKind::Power) {
            x0 = x0.max(self.domain_min.clamp(1e-9, 1e-6));
        }
        if !x0.is_finite() || !x1.is_finite() || x1 <= x0 {
            return Vec::new();
        }
        let steps = if matches!(self.kind, TrendlineKind::Linear) {
            2
        } else {
            sample_count.clamp(12, 128)
        };
        let mut out = Vec::with_capacity(steps);
        for i in 0..steps {
            let t = (i as f64) / ((steps - 1) as f64);
            let x = x0 + t * (x1 - x0);
            if let Some(y) = self.evaluate(x) {
                out.push((x, y));
            }
        }
        out
    }

    /// Formats a clean human-readable equation string matching ECMA-376 chart equation style.
    pub(crate) fn format_equation(&self) -> String {
        match self.kind {
            TrendlineKind::Linear => format_linear_eq(&self.coefficients),
            TrendlineKind::Polynomial { .. } => format_poly_eq(&self.coefficients),
            TrendlineKind::Exponential => format_exp_eq(&self.coefficients),
            TrendlineKind::Logarithmic => format_log_eq(&self.coefficients),
            TrendlineKind::Power => format_power_eq(&self.coefficients),
            TrendlineKind::MovingAverage { period } => format!("{} per. Mov. Avg.", period),
        }
    }

    /// Formats the coefficient of determination as `R² = ...` when defined.
    pub(crate) fn format_r_squared(&self) -> Option<String> {
        let r2 = self.r_squared?;
        let clamped = r2.clamp(0.0, 1.0);
        if (clamped - 1.0).abs() < 1e-6 {
            Some("R² = 1".to_string())
        } else {
            Some(format!("R² = {:.4}", clamped))
        }
    }

    /// Returns the default OOXML legend label for this trendline and series name.
    pub(crate) fn default_legend_label(&self, series_name: &str) -> String {
        let sname = if series_name.trim().is_empty() {
            "Series 1"
        } else {
            series_name.trim()
        };
        match self.kind {
            TrendlineKind::Linear => format!("Linear ({})", sname),
            TrendlineKind::Polynomial { order } => format!("Poly. ({}, deg {})", sname, order),
            TrendlineKind::Exponential => format!("Expon. ({})", sname),
            TrendlineKind::Logarithmic => format!("Log. ({})", sname),
            TrendlineKind::Power => format!("Power ({})", sname),
            TrendlineKind::MovingAverage { period } => {
                format!("{} per. Mov. Avg. ({})", period, sname)
            }
        }
    }
}

/// Parses a `<c:trendline>` XML element into a `TrendlineSpec`.
pub fn parse_trendline_element(el: &XmlElement) -> TrendlineSpec {
    let mut spec = TrendlineSpec::default();
    let mut order = 2u8;
    let mut period = 2usize;
    let mut raw_kind = "linear";
    for c in el.child_elements() {
        apply_trendline_child(c, &mut spec, &mut raw_kind, &mut order, &mut period);
    }
    spec.kind = match raw_kind {
        "poly" => TrendlineKind::Polynomial { order },
        "exp" => TrendlineKind::Exponential,
        "log" => TrendlineKind::Logarithmic,
        "power" => TrendlineKind::Power,
        "movingAvg" => TrendlineKind::MovingAverage { period },
        _ => TrendlineKind::Linear,
    };
    spec
}

fn apply_trendline_child<'a>(
    c: &'a XmlElement,
    spec: &mut TrendlineSpec,
    raw_kind: &mut &'a str,
    order: &mut u8,
    period: &mut usize,
) {
    match c.local_name() {
        "trendlineType" => *raw_kind = c.attr("val").unwrap_or("linear"),
        "order" => {
            *order = c
                .attr("val")
                .and_then(|v| v.parse::<u8>().ok())
                .map(|o| o.clamp(2, 6))
                .unwrap_or(*order)
        }
        "period" => {
            *period = c
                .attr("val")
                .and_then(|v| v.parse::<usize>().ok())
                .map(|p| p.max(2))
                .unwrap_or(*period)
        }
        "name" => {
            let s = c.text_concat();
            if !s.trim().is_empty() {
                spec.name = Some(s.trim().to_string());
            }
        }
        "dispEq" => {
            let v = parse_ooxml_bool_val(c, true);
            spec.display_eq = v;
            spec.disp_eq_override = Some(v);
        }
        "dispRSqr" => {
            let v = parse_ooxml_bool_val(c, true);
            spec.display_r_squared = v;
            spec.disp_r_sqr_override = Some(v);
        }
        "intercept" => {
            spec.intercept_override = c
                .attr("val")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        }
        "forward" => spec.forward = parse_nonneg_f64_attr(c),
        "backward" => spec.backward = parse_nonneg_f64_attr(c),
        "spPr" => parse_trendline_sp_pr(c, spec),
        _ => {}
    }
}

fn parse_nonneg_f64_attr(el: &XmlElement) -> f64 {
    el.attr("val")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|v| v.max(0.0))
        .unwrap_or(0.0)
}

/// Computes descriptive statistics, quartiles, Tukey 1.5*IQR whiskers, and outliers.
pub fn compute_descriptive_stats(
    values: &[f64],
    method: QuartileMethod,
) -> Option<DescriptiveStats> {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(|a, b| a.total_cmp(b));
    let n = sorted.len();
    let nf = n as f64;
    let mean = sorted.iter().sum::<f64>() / nf;
    let ss: f64 = sorted.iter().map(|&v| (v - mean).powi(2)).sum();
    let pop_variance = ss / nf;
    let sample_variance = if n > 1 { ss / ((n - 1) as f64) } else { 0.0 };
    let sample_std_dev = sample_variance.max(0.0).sqrt();
    let median = percentile_sorted(&sorted, 0.5, method);
    let q1 = percentile_sorted(&sorted, 0.25, method);
    let q3 = percentile_sorted(&sorted, 0.75, method);
    let iqr = (q3 - q1).max(0.0);
    let (whisker_low, whisker_high, outliers) = compute_tukey_whiskers(&sorted, q1, q3, iqr);
    Some(DescriptiveStats {
        count: n,
        min: sorted[0],
        max: sorted[n - 1],
        mean,
        median,
        q1,
        q3,
        iqr,
        whisker_low,
        whisker_high,
        sample_variance,
        pop_variance,
        sample_std_dev,
        pop_std_dev: pop_variance.max(0.0).sqrt(),
        std_error: sample_std_dev / nf.sqrt(),
        outliers,
    })
}

fn compute_tukey_whiskers(sorted: &[f64], q1: f64, q3: f64, iqr: f64) -> (f64, f64, Vec<f64>) {
    let lo_fence = q1 - 1.5 * iqr;
    let hi_fence = q3 + 1.5 * iqr;
    let outliers: Vec<f64> = sorted
        .iter()
        .copied()
        .filter(|&v| v < lo_fence || v > hi_fence)
        .collect();
    let whisker_low = sorted
        .iter()
        .copied()
        .find(|&v| v >= lo_fence)
        .unwrap_or(sorted[0]);
    let whisker_high = sorted
        .iter()
        .rev()
        .copied()
        .find(|&v| v <= hi_fence)
        .unwrap_or(sorted[sorted.len() - 1]);
    (whisker_low, whisker_high, outliers)
}

/// Computes a quantile `p` in `[0, 1]` from an already-sorted non-empty slice.
pub fn percentile_sorted(sorted: &[f64], p: f64, method: QuartileMethod) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return sorted[0];
    }
    let pc = p.clamp(0.0, 1.0);
    let pos = match method {
        QuartileMethod::Inclusive => pc * ((n - 1) as f64),
        QuartileMethod::Exclusive => {
            let raw = pc * ((n + 1) as f64) - 1.0;
            raw.clamp(0.0, (n - 1) as f64)
        }
    };
    let lo = (pos.floor() as usize).min(n - 1);
    let hi = (pos.ceil() as usize).min(n - 1);
    let frac = pos - (lo as f64);
    sorted[lo] + frac * (sorted[hi] - sorted[lo])
}

/// Solves a dense square linear system `A x = b` via Gaussian elimination with partial pivoting.
pub fn solve_linear_system_pivoted(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = b.len();
    if n == 0 || a.len() != n || a.iter().any(|r| r.len() != n) {
        return None;
    }
    let mut aug: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            let mut row = a[i].clone();
            row.push(b[i]);
            row
        })
        .collect();
    for col in 0..n {
        let mut pivot_row = col;
        let mut max_abs = aug[col][col].abs();
        for (r, row) in aug.iter().enumerate().skip(col + 1) {
            if row[col].abs() > max_abs {
                max_abs = row[col].abs();
                pivot_row = r;
            }
        }
        if max_abs < 1e-14 || !max_abs.is_finite() {
            return None;
        }
        if pivot_row != col {
            aug.swap(col, pivot_row);
        }
        let piv = aug[col][col];
        let (piv_rows, rem_rows) = aug.split_at_mut(col + 1);
        let pivot_row_vals = &piv_rows[col];
        for row in rem_rows {
            let factor = row[col] / piv;
            for (cell, &p_val) in row[col..=n].iter_mut().zip(&pivot_row_vals[col..=n]) {
                *cell -= factor * p_val;
            }
        }
    }
    back_substitute_augmented(&aug)
}

fn back_substitute_augmented(aug: &[Vec<f64>]) -> Option<Vec<f64>> {
    let n = aug.len();
    let mut x = vec![0.0f64; n];
    for i in (0..n).rev() {
        let mut sum = aug[i][n];
        for j in (i + 1)..n {
            sum -= aug[i][j] * x[j];
        }
        let diag = aug[i][i];
        if diag.abs() < 1e-14 {
            return None;
        }
        x[i] = sum / diag;
        if !x[i].is_finite() {
            return None;
        }
    }
    Some(x)
}

fn solve_polynomial_centered_qr(pairs: &[(f64, f64)], deg: usize) -> Option<Vec<f64>> {
    let n = pairs.len();
    let cols = deg + 1;
    let mean_x = pairs.iter().map(|&(x, _)| x).sum::<f64>() / (n as f64);
    let max_dev = pairs
        .iter()
        .map(|&(x, _)| (x - mean_x).abs())
        .fold(0.0f64, f64::max);
    let scale = if max_dev > 1e-12 { max_dev } else { 1.0 };
    let mut mat = vec![vec![0.0f64; cols]; n];
    let mut rhs = vec![0.0f64; n];
    for (r, &(x, y)) in pairs.iter().enumerate() {
        let u = (x - mean_x) / scale;
        let mut pow = 1.0f64;
        for cell in &mut mat[r] {
            *cell = pow;
            pow *= u;
        }
        rhs[r] = y;
    }
    let u_coeffs = solve_least_squares_householder_qr(&mut mat, &mut rhs)?;
    Some(uncenter_polynomial_coeffs(&u_coeffs, mean_x, scale))
}

fn solve_polynomial_forced_intercept(
    pairs: &[(f64, f64)],
    deg: usize,
    b0: f64,
) -> Option<Vec<f64>> {
    let n = pairs.len();
    let max_abs = pairs
        .iter()
        .map(|&(x, _)| x.abs())
        .fold(0.0f64, f64::max)
        .max(1e-12);
    let mut mat = vec![vec![0.0f64; deg]; n];
    let mut rhs = vec![0.0f64; n];
    for (r, &(x, y)) in pairs.iter().enumerate() {
        let u = x / max_abs;
        let mut pow = u;
        for cell in &mut mat[r] {
            *cell = pow;
            pow *= u;
        }
        rhs[r] = y - b0;
    }
    let scaled = solve_least_squares_householder_qr(&mut mat, &mut rhs)?;
    let mut coeffs = Vec::with_capacity(deg + 1);
    coeffs.push(b0);
    let mut inv_pow = 1.0 / max_abs;
    for c in scaled {
        coeffs.push(c * inv_pow);
        inv_pow /= max_abs;
    }
    Some(coeffs)
}

/// Solves `min ||A x - b||_2` via in-place Householder QR reflection factorization.
pub fn solve_least_squares_householder_qr(a: &mut [Vec<f64>], b: &mut [f64]) -> Option<Vec<f64>> {
    let m = a.len();
    let n = a.first()?.len();
    if m < n || b.len() != m || n == 0 {
        return None;
    }
    for k in 0..n {
        let mut norm_sq = 0.0f64;
        for row in a.iter().skip(k) {
            norm_sq += row[k] * row[k];
        }
        let norm = norm_sq.sqrt();
        if norm < 1e-14 || !norm.is_finite() {
            return None;
        }
        let sign = if a[k][k] >= 0.0 { 1.0 } else { -1.0 };
        let v0 = a[k][k] + sign * norm;
        let mut v = vec![0.0f64; m - k];
        v[0] = v0;
        for i in (k + 1)..m {
            v[i - k] = a[i][k];
        }
        let v_dot: f64 = v.iter().map(|&val| val * val).sum();
        if v_dot < 1e-30 {
            continue;
        }
        apply_householder_to_matrix(a, b, k, &v, 2.0 / v_dot);
    }
    back_substitute_upper_tri(a, b, n)
}

fn apply_householder_to_matrix(a: &mut [Vec<f64>], b: &mut [f64], k: usize, v: &[f64], beta: f64) {
    let m = a.len();
    let n = a[0].len();
    let mut dots = vec![0.0f64; n - k];
    for (row, &vk) in a[k..m].iter().zip(v) {
        for (dot, &val) in dots.iter_mut().zip(&row[k..n]) {
            *dot += vk * val;
        }
    }
    for (row, &vk) in a[k..m].iter_mut().zip(v) {
        for (cell, &dot) in row[k..n].iter_mut().zip(&dots) {
            let scale = beta * dot;
            *cell -= scale * vk;
        }
    }
    let mut b_dot = 0.0f64;
    for i in k..m {
        b_dot += v[i - k] * b[i];
    }
    let b_scale = beta * b_dot;
    for i in k..m {
        b[i] -= b_scale * v[i - k];
    }
}

fn back_substitute_upper_tri(r: &[Vec<f64>], qty: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut x = vec![0.0f64; n];
    for i in (0..n).rev() {
        let mut sum = qty[i];
        for j in (i + 1)..n {
            sum -= r[i][j] * x[j];
        }
        let diag = r[i][i];
        if diag.abs() < 1e-13 {
            return None;
        }
        x[i] = sum / diag;
        if !x[i].is_finite() {
            return None;
        }
    }
    Some(x)
}

fn uncenter_polynomial_coeffs(u_coeffs: &[f64], mean_x: f64, scale: f64) -> Vec<f64> {
    let n = u_coeffs.len();
    let mut out = vec![0.0f64; n];
    let inv_s = 1.0 / scale;
    let shift = -mean_x * inv_s;
    let mut basis = vec![0.0f64; n];
    basis[0] = 1.0;
    for (k, &ck) in u_coeffs.iter().enumerate() {
        for j in 0..=k {
            out[j] += ck * basis[j];
        }
        if k + 1 < n {
            let mut next = vec![0.0f64; n];
            for j in 0..=k {
                next[j] += basis[j] * shift;
                next[j + 1] += basis[j] * inv_s;
            }
            basis = next;
        }
    }
    out
}

fn refine_exponential_gauss_newton(
    pairs: &[(f64, f64)],
    mut a: f64,
    mut b: f64,
    iters: usize,
) -> (f64, f64) {
    let mut best_sse = exponential_sse(pairs, a, b);
    for _ in 0..iters {
        let Some((da, db)) = exponential_gauss_newton_step(pairs, a, b) else {
            break;
        };
        let (cand_a, cand_b) = (a + da, b + db);
        let cand_sse = exponential_sse(pairs, cand_a, cand_b);
        if cand_a > 0.0 && cand_sse.is_finite() && cand_sse < best_sse {
            a = cand_a;
            b = cand_b;
            best_sse = cand_sse;
        } else {
            break;
        }
    }
    (a, b)
}

fn exponential_gauss_newton_step(pairs: &[(f64, f64)], a: f64, b: f64) -> Option<(f64, f64)> {
    let (mut h00, mut h01, mut h11, mut g0, mut g1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &(x, y) in pairs {
        let ex = (b * x).clamp(-50.0, 50.0).exp();
        let res = y - a * ex;
        let j1 = a * x * ex;
        h00 += ex * ex;
        h01 += ex * j1;
        h11 += j1 * j1;
        g0 += ex * res;
        g1 += j1 * res;
    }
    let det = h00 * h11 - h01 * h01;
    if det.abs() < 1e-18 || !det.is_finite() {
        return None;
    }
    Some(((h11 * g0 - h01 * g1) / det, (-h01 * g0 + h00 * g1) / det))
}

fn exponential_sse(pairs: &[(f64, f64)], a: f64, b: f64) -> f64 {
    pairs
        .iter()
        .map(|&(x, y)| {
            let err = y - a * (b * x).clamp(-50.0, 50.0).exp();
            err * err
        })
        .sum()
}

fn collect_finite_pairs(xs: &[f64], ys: &[f64]) -> Vec<(f64, f64)> {
    let n = xs.len().min(ys.len());
    let mut pairs = Vec::with_capacity(n);
    for i in 0..n {
        if xs[i].is_finite() && ys[i].is_finite() {
            pairs.push((xs[i], ys[i]));
        }
    }
    pairs
}

fn pair_x_bounds(pairs: &[(f64, f64)]) -> Option<(f64, f64)> {
    let first = pairs.first()?.0;
    let mut lo = first;
    let mut hi = first;
    for &(x, _) in pairs.iter().skip(1) {
        if x < lo {
            lo = x;
        }
        if x > hi {
            hi = x;
        }
    }
    Some((lo, hi))
}

fn eval_horner(coeffs: &[f64], x: f64) -> f64 {
    let mut acc = 0.0f64;
    for &c in coeffs.iter().rev() {
        acc = acc * x + c;
    }
    acc
}

fn compute_r_squared_from_sums(ss_res: f64, ss_tot: f64) -> f64 {
    if ss_tot.abs() < 1e-18 {
        if ss_res.abs() < 1e-18 {
            1.0
        } else {
            0.0
        }
    } else {
        (1.0 - ss_res / ss_tot).clamp(0.0, 1.0)
    }
}

fn compute_fit_metrics(
    pairs: &[(f64, f64)],
    preds: &[f64],
    param_count: usize,
) -> (f64, f64, f64, f64) {
    let n = pairs.len().min(preds.len());
    if n == 0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let nf = n as f64;
    let mean_y = pairs[..n].iter().map(|&(_, y)| y).sum::<f64>() / nf;
    let mut ss_res = 0.0f64;
    let mut ss_tot = 0.0f64;
    let mut sum_abs = 0.0f64;
    for i in 0..n {
        let err = pairs[i].1 - preds[i];
        ss_res += err * err;
        sum_abs += err.abs();
        let dy = pairs[i].1 - mean_y;
        ss_tot += dy * dy;
    }
    let r2 = compute_r_squared_from_sums(ss_res, ss_tot);
    let dof = n.saturating_sub(param_count).max(1) as f64;
    let res_var = ss_res / dof;
    let rmse = (ss_res / nf).sqrt();
    let mae = sum_abs / nf;
    (r2, res_var, rmse, mae)
}

fn interpolate_polyline(pts: &[(f64, f64)], x: f64) -> Option<f64> {
    if pts.is_empty() {
        return None;
    }
    if x <= pts[0].0 {
        return Some(pts[0].1);
    }
    let last = pts.len() - 1;
    if x >= pts[last].0 {
        return Some(pts[last].1);
    }
    let idx = pts.partition_point(|&(px, _)| px < x);
    let (x0, y0) = pts[idx.saturating_sub(1)];
    let (x1, y1) = pts[idx];
    let dx = x1 - x0;
    if dx.abs() < 1e-12 {
        Some(y0)
    } else {
        Some(y0 + ((x - x0) / dx) * (y1 - y0))
    }
}

fn format_coeff_compact(v: f64) -> String {
    let av = v.abs();
    if av < 1e-12 {
        return "0".to_string();
    }
    if !(1e-4..1e5).contains(&av) {
        return format!("{:.4e}", v);
    }
    let raw = if av < 0.001 {
        format!("{:.6}", v)
    } else if av < 0.01 {
        format!("{:.5}", v)
    } else if av < 1.0 {
        format!("{:.4}", v)
    } else {
        format!("{:.3}", v)
    };
    raw.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn format_linear_eq(coeffs: &[f64]) -> String {
    let b = coeffs.first().copied().unwrap_or(0.0);
    let m = coeffs.get(1).copied().unwrap_or(0.0);
    let m_str = format_coeff_compact(m);
    if b.abs() < 1e-9 {
        format!("f(x) = {}x", m_str)
    } else if b >= 0.0 {
        format!("f(x) = {}x + {}", m_str, format_coeff_compact(b))
    } else {
        format!("f(x) = {}x - {}", m_str, format_coeff_compact(-b))
    }
}

fn format_poly_eq(coeffs: &[f64]) -> String {
    let mut parts = Vec::new();
    for (p, &c) in coeffs.iter().enumerate().rev() {
        if c.abs() < 1e-12 && coeffs.len() > 1 {
            continue;
        }
        let mag = format_coeff_compact(c.abs());
        let term = match p {
            0 => mag,
            1 => format!("{}x", mag),
            _ => format!("{}x^{}", mag, p),
        };
        if parts.is_empty() {
            if c < 0.0 {
                parts.push(format!("-{}", term));
            } else {
                parts.push(term);
            }
        } else if c < 0.0 {
            parts.push(format!(" - {}", term));
        } else {
            parts.push(format!(" + {}", term));
        }
    }
    if parts.is_empty() {
        "f(x) = 0".to_string()
    } else {
        format!("f(x) = {}", parts.concat())
    }
}

fn format_exp_eq(coeffs: &[f64]) -> String {
    let a = coeffs.first().copied().unwrap_or(1.0);
    let b = coeffs.get(1).copied().unwrap_or(0.0);
    format!(
        "f(x) = {}e^({}x)",
        format_coeff_compact(a),
        format_coeff_compact(b)
    )
}

fn format_log_eq(coeffs: &[f64]) -> String {
    let a = coeffs.first().copied().unwrap_or(0.0);
    let b = coeffs.get(1).copied().unwrap_or(0.0);
    let a_str = format_coeff_compact(a);
    if b >= 0.0 {
        format!("f(x) = {} ln(x) + {}", a_str, format_coeff_compact(b))
    } else {
        format!("f(x) = {} ln(x) - {}", a_str, format_coeff_compact(-b))
    }
}

fn format_power_eq(coeffs: &[f64]) -> String {
    let a = coeffs.first().copied().unwrap_or(1.0);
    let b = coeffs.get(1).copied().unwrap_or(1.0);
    format!(
        "f(x) = {}x^({})",
        format_coeff_compact(a),
        format_coeff_compact(b)
    )
}

fn parse_ooxml_bool_val(el: &XmlElement, default_when_absent: bool) -> bool {
    el.attr("val")
        .map(|v| v != "0" && v != "false")
        .unwrap_or(default_when_absent)
}

fn parse_trendline_sp_pr(sp_pr: &XmlElement, spec: &mut TrendlineSpec) {
    for c in sp_pr.child_elements() {
        if c.local_name() == "ln" {
            for lc in c.child_elements() {
                if lc.local_name() == "solidFill" {
                    for sc in lc.child_elements() {
                        if sc.local_name() == "srgbClr" {
                            if let Some(hex) = sc.attr("val").filter(|v| v.len() == 6) {
                                spec.color_hex = Some(hex.to_ascii_uppercase());
                            }
                        }
                    }
                } else if lc.local_name() == "prstDash" {
                    if let Some(v) = lc.attr("val") {
                        spec.dash = DashPatternBits::from_ooxml_prst(v);
                    }
                }
            }
        }
    }
}
