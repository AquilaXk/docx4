//! Parametric ECMA-376 DrawingML preset shape evaluators.
//!
//! Computes stars (`star4..star32`), regular polygons, callouts, curved/circular/U-turn/quad/striped
//! block arrows, banners/ribbons, braces/brackets, flowcharts, arcs/pies/chords, and 3D-projected
//! geometric primitives algorithmically with adjustment-handle (`avLst`) support.

use docx4_units::{DashPatternBits, PointTwip, Twip};

use crate::{StrokeStyleSpec, TessellatedContour};

/// Extended preset geometry catalog resolved by algorithmic parametric evaluators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtendedPresetKind {
    Star(u8),
    RegularPolygon(u8),
    Trapezoid,
    Snip1Rect,
    Snip2SameRect,
    Round1Rect,
    Round2SameRect,
    Plaque,
    Frame,
    MathPlus,
    MathMinus,
    MathMultiply,
    MathEqual,
    Donut,
    Moon,
    Heart,
    LightningBolt,
    Sun,
    Gear6,
    Teardrop,
    NoSmoking,
    WedgeRoundRectCallout,
    WedgeEllipseCallout,
    CloudCallout,
    AccentBorderCallout(u8),
    CurvedRightArrow,
    CurvedLeftArrow,
    CurvedUpArrow,
    CurvedDownArrow,
    CircularArrow,
    UturnArrow,
    QuadArrow,
    StripedRightArrow,
    Ribbon,
    Ribbon2,
    Wave,
    DoubleWave,
    HorizontalScroll,
    VerticalScroll,
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    BracePair,
    BracketPair,
    FlowChartDocument,
    FlowChartMultidocument,
    FlowChartPreparation,
    FlowChartManualInput,
    FlowChartManualOperation,
    FlowChartDelay,
    FlowChartMagneticDisk,
    FlowChartPredefinedProcess,
    FlowChartInternalStorage,
    FlowChartOr,
    FlowChartSummingJunction,
    Arc,
    BlockArc,
    Chord,
    Pie,
    PieWedge,
    Cube,
    Can,
    Bevel,
    FoldedCorner,
}

impl ExtendedPresetKind {
    /// Classifies an OOXML `prst="..."` attribute into an `ExtendedPresetKind` when supported.
    pub(crate) fn from_prst_name(name: &str) -> Option<Self> {
        if let Some(star) = parse_star_preset(name) {
            return Some(star);
        }
        if let Some(poly) = parse_polygon_or_basic_preset(name) {
            return Some(poly);
        }
        if let Some(callout_or_arrow) = parse_callout_or_arrow_preset(name) {
            return Some(callout_or_arrow);
        }
        parse_banner_flow_3d_preset(name)
    }
}

fn parse_star_preset(name: &str) -> Option<ExtendedPresetKind> {
    let count = match name {
        "star4" => 4,
        "star5" => 5,
        "star6" => 6,
        "star7" => 7,
        "star8" => 8,
        "star10" => 10,
        "star12" => 12,
        "star16" => 16,
        "star24" => 24,
        "star32" => 32,
        _ => return None,
    };
    Some(ExtendedPresetKind::Star(count))
}

fn parse_polygon_or_basic_preset(name: &str) -> Option<ExtendedPresetKind> {
    let kind = match name {
        "pentagon" => ExtendedPresetKind::RegularPolygon(5),
        "heptagon" => ExtendedPresetKind::RegularPolygon(7),
        "octagon" => ExtendedPresetKind::RegularPolygon(8),
        "decagon" => ExtendedPresetKind::RegularPolygon(10),
        "dodecagon" => ExtendedPresetKind::RegularPolygon(12),
        "trapezoid" => ExtendedPresetKind::Trapezoid,
        "snip1Rect" => ExtendedPresetKind::Snip1Rect,
        "snip2SameRect" => ExtendedPresetKind::Snip2SameRect,
        "round1Rect" => ExtendedPresetKind::Round1Rect,
        "round2SameRect" => ExtendedPresetKind::Round2SameRect,
        "plaque" => ExtendedPresetKind::Plaque,
        "frame" => ExtendedPresetKind::Frame,
        "plus" | "mathPlus" => ExtendedPresetKind::MathPlus,
        "mathMinus" => ExtendedPresetKind::MathMinus,
        "mathMultiply" => ExtendedPresetKind::MathMultiply,
        "mathEqual" => ExtendedPresetKind::MathEqual,
        "donut" => ExtendedPresetKind::Donut,
        "moon" => ExtendedPresetKind::Moon,
        "heart" => ExtendedPresetKind::Heart,
        "lightningBolt" => ExtendedPresetKind::LightningBolt,
        "sun" => ExtendedPresetKind::Sun,
        "gear6" => ExtendedPresetKind::Gear6,
        "teardrop" => ExtendedPresetKind::Teardrop,
        "noSmoking" => ExtendedPresetKind::NoSmoking,
        _ => return None,
    };
    Some(kind)
}

fn parse_callout_or_arrow_preset(name: &str) -> Option<ExtendedPresetKind> {
    let kind = match name {
        "wedgeRoundRectCallout" => ExtendedPresetKind::WedgeRoundRectCallout,
        "wedgeEllipseCallout" => ExtendedPresetKind::WedgeEllipseCallout,
        "cloudCallout" => ExtendedPresetKind::CloudCallout,
        "accentBorderCallout1" => ExtendedPresetKind::AccentBorderCallout(1),
        "accentBorderCallout2" => ExtendedPresetKind::AccentBorderCallout(2),
        "accentBorderCallout3" => ExtendedPresetKind::AccentBorderCallout(3),
        "curvedRightArrow" => ExtendedPresetKind::CurvedRightArrow,
        "curvedLeftArrow" => ExtendedPresetKind::CurvedLeftArrow,
        "curvedUpArrow" => ExtendedPresetKind::CurvedUpArrow,
        "curvedDownArrow" => ExtendedPresetKind::CurvedDownArrow,
        "circularArrow" => ExtendedPresetKind::CircularArrow,
        "uturnArrow" => ExtendedPresetKind::UturnArrow,
        "quadArrow" => ExtendedPresetKind::QuadArrow,
        "stripedRightArrow" => ExtendedPresetKind::StripedRightArrow,
        _ => return None,
    };
    Some(kind)
}

fn parse_banner_flow_3d_preset(name: &str) -> Option<ExtendedPresetKind> {
    let kind = match name {
        "ribbon" => ExtendedPresetKind::Ribbon,
        "ribbon2" => ExtendedPresetKind::Ribbon2,
        "wave" => ExtendedPresetKind::Wave,
        "doubleWave" => ExtendedPresetKind::DoubleWave,
        "horizontalScroll" => ExtendedPresetKind::HorizontalScroll,
        "verticalScroll" => ExtendedPresetKind::VerticalScroll,
        "leftBrace" => ExtendedPresetKind::LeftBrace,
        "rightBrace" => ExtendedPresetKind::RightBrace,
        "leftBracket" => ExtendedPresetKind::LeftBracket,
        "rightBracket" => ExtendedPresetKind::RightBracket,
        "bracePair" => ExtendedPresetKind::BracePair,
        "bracketPair" => ExtendedPresetKind::BracketPair,
        "flowChartDocument" => ExtendedPresetKind::FlowChartDocument,
        "flowChartMultidocument" => ExtendedPresetKind::FlowChartMultidocument,
        "flowChartPreparation" => ExtendedPresetKind::FlowChartPreparation,
        "flowChartManualInput" => ExtendedPresetKind::FlowChartManualInput,
        "flowChartManualOperation" => ExtendedPresetKind::FlowChartManualOperation,
        "flowChartDelay" => ExtendedPresetKind::FlowChartDelay,
        "flowChartMagneticDisk" => ExtendedPresetKind::FlowChartMagneticDisk,
        "flowChartPredefinedProcess" => ExtendedPresetKind::FlowChartPredefinedProcess,
        "flowChartInternalStorage" => ExtendedPresetKind::FlowChartInternalStorage,
        "flowChartOr" => ExtendedPresetKind::FlowChartOr,
        "flowChartSummingJunction" => ExtendedPresetKind::FlowChartSummingJunction,
        "arc" => ExtendedPresetKind::Arc,
        "blockArc" => ExtendedPresetKind::BlockArc,
        "chord" => ExtendedPresetKind::Chord,
        "pie" => ExtendedPresetKind::Pie,
        "pieWedge" => ExtendedPresetKind::PieWedge,
        "cube" => ExtendedPresetKind::Cube,
        "can" => ExtendedPresetKind::Can,
        "bevel" => ExtendedPresetKind::Bevel,
        "foldedCorner" => ExtendedPresetKind::FoldedCorner,
        _ => return None,
    };
    Some(kind)
}

/// Evaluates an `ExtendedPresetKind` into one or more `TessellatedContour`s inside `(0..w, 0..h)`.
pub fn tessellate_extended_preset(
    kind: ExtendedPresetKind,
    adjustments: &[(String, i32)],
    w_twip: Twip,
    h_twip: Twip,
    fill_hex: &Option<String>,
    stroke_opt: &Option<StrokeStyleSpec>,
) -> Vec<TessellatedContour> {
    let w = w_twip.0.max(1);
    let h = h_twip.0.max(1);
    let stroke = stroke_opt
        .as_ref()
        .map(|s| (s.color_hex.clone(), s.width_twip, s.dash));
    if let Some(multi) = tessellate_multi_contour_preset(kind, adjustments, w, h, fill_hex, &stroke)
    {
        return multi;
    }
    let (pts, closed) = tessellate_single_contour_preset(kind, adjustments, w, h);
    vec![TessellatedContour {
        points: pts,
        closed,
        fill_hex: if closed { fill_hex.clone() } else { None },
        stroke,
    }]
}

fn tessellate_multi_contour_preset(
    kind: ExtendedPresetKind,
    adj: &[(String, i32)],
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Option<Vec<TessellatedContour>> {
    match kind {
        ExtendedPresetKind::CloudCallout => Some(eval_cloud_callout(w, h, fill_hex, stroke)),
        ExtendedPresetKind::AccentBorderCallout(n) => {
            Some(eval_accent_border_callout(n, w, h, fill_hex, stroke))
        }
        ExtendedPresetKind::StripedRightArrow => {
            Some(eval_striped_right_arrow(w, h, fill_hex, stroke))
        }
        ExtendedPresetKind::BracePair => Some(eval_brace_pair(w, h, stroke)),
        ExtendedPresetKind::BracketPair => Some(eval_bracket_pair(w, h, stroke)),
        ExtendedPresetKind::FlowChartPredefinedProcess => {
            Some(eval_flowchart_predefined_process(w, h, fill_hex, stroke))
        }
        ExtendedPresetKind::FlowChartInternalStorage => {
            Some(eval_flowchart_internal_storage(w, h, fill_hex, stroke))
        }
        ExtendedPresetKind::FlowChartMultidocument => {
            Some(eval_flowchart_multidocument(w, h, fill_hex, stroke))
        }
        ExtendedPresetKind::MathEqual => Some(eval_math_equal(w, h, fill_hex, stroke)),
        ExtendedPresetKind::NoSmoking => Some(eval_no_smoking(w, h, fill_hex, stroke)),
        ExtendedPresetKind::Sun => Some(eval_sun(w, h, fill_hex, stroke)),
        ExtendedPresetKind::FlowChartMagneticDisk => Some(eval_cylinder_can(
            w,
            h,
            adj_or(adj, "adj", 18_000),
            fill_hex,
            stroke,
        )),
        ExtendedPresetKind::FlowChartOr | ExtendedPresetKind::FlowChartSummingJunction => {
            Some(eval_flowchart_circle_cross(
                kind == ExtendedPresetKind::FlowChartOr,
                w,
                h,
                fill_hex,
                stroke,
            ))
        }
        ExtendedPresetKind::Cube => Some(eval_3d_cube(
            w,
            h,
            adj_or(adj, "adj", 25_000),
            fill_hex,
            stroke,
        )),
        ExtendedPresetKind::Can => Some(eval_cylinder_can(
            w,
            h,
            adj_or(adj, "adj", 22_000),
            fill_hex,
            stroke,
        )),
        ExtendedPresetKind::Bevel => Some(eval_3d_bevel(
            w,
            h,
            adj_or(adj, "adj", 14_000),
            fill_hex,
            stroke,
        )),
        ExtendedPresetKind::FoldedCorner => Some(eval_folded_corner(
            w,
            h,
            adj_or(adj, "adj", 18_000),
            fill_hex,
            stroke,
        )),
        _ => None,
    }
}

fn tessellate_single_contour_preset(
    kind: ExtendedPresetKind,
    adj: &[(String, i32)],
    w: i32,
    h: i32,
) -> (Vec<PointTwip>, bool) {
    if let Some(res) = tessellate_basic_and_symbol_preset(kind, adj, w, h) {
        return res;
    }
    tessellate_arrow_banner_arc_preset(kind, adj, w, h)
}

fn tessellate_basic_and_symbol_preset(
    kind: ExtendedPresetKind,
    adj: &[(String, i32)],
    w: i32,
    h: i32,
) -> Option<(Vec<PointTwip>, bool)> {
    let pts = match kind {
        ExtendedPresetKind::Star(n) => {
            eval_star(n, adj_or(adj, "adj", default_star_inner(n)), w, h)
        }
        ExtendedPresetKind::RegularPolygon(sides) => eval_regular_polygon(sides, -90.0, w, h),
        ExtendedPresetKind::Trapezoid => eval_trapezoid(w, h, adj_or(adj, "adj", 20_000)),
        ExtendedPresetKind::Snip1Rect => eval_snip1_rect(w, h, adj_or(adj, "adj", 18_000)),
        ExtendedPresetKind::Snip2SameRect => {
            eval_snip2_same_rect(w, h, adj_or(adj, "adj1", 18_000))
        }
        ExtendedPresetKind::Round1Rect => eval_round1_rect(w, h, adj_or(adj, "adj", 18_000)),
        ExtendedPresetKind::Round2SameRect => {
            eval_round2_same_rect(w, h, adj_or(adj, "adj1", 18_000))
        }
        ExtendedPresetKind::Plaque => eval_plaque(w, h, adj_or(adj, "adj", 16_000)),
        ExtendedPresetKind::Frame => eval_frame(w, h, adj_or(adj, "adj", 12_500)),
        ExtendedPresetKind::MathPlus => eval_math_plus(w, h, adj_or(adj, "adj", 25_000)),
        ExtendedPresetKind::MathMinus => eval_math_minus(w, h),
        ExtendedPresetKind::MathMultiply => eval_math_multiply(w, h),
        ExtendedPresetKind::Donut => eval_block_arc(w, h, 0.0, 359.5, adj_or(adj, "adj", 25_000)),
        ExtendedPresetKind::Moon => eval_moon(w, h, adj_or(adj, "adj", 50_000)),
        ExtendedPresetKind::Heart => eval_heart(w, h),
        ExtendedPresetKind::LightningBolt => eval_lightning_bolt(w, h),
        ExtendedPresetKind::Gear6 => eval_gear(w, h, 6),
        ExtendedPresetKind::Teardrop => eval_teardrop(w, h),
        ExtendedPresetKind::WedgeRoundRectCallout => eval_wedge_round_rect_callout(w, h, adj),
        ExtendedPresetKind::WedgeEllipseCallout => eval_wedge_ellipse_callout(w, h, adj),
        _ => return None,
    };
    Some((pts, true))
}

fn tessellate_arrow_banner_arc_preset(
    kind: ExtendedPresetKind,
    adj: &[(String, i32)],
    w: i32,
    h: i32,
) -> (Vec<PointTwip>, bool) {
    match kind {
        ExtendedPresetKind::CurvedRightArrow => (eval_curved_arrow(w, h, 0), true),
        ExtendedPresetKind::CurvedLeftArrow => (eval_curved_arrow(w, h, 1), true),
        ExtendedPresetKind::CurvedUpArrow => (eval_curved_arrow(w, h, 2), true),
        ExtendedPresetKind::CurvedDownArrow => (eval_curved_arrow(w, h, 3), true),
        ExtendedPresetKind::CircularArrow => (eval_circular_arrow(w, h, adj), true),
        ExtendedPresetKind::UturnArrow => (eval_uturn_arrow(w, h), true),
        ExtendedPresetKind::QuadArrow => (eval_quad_arrow(w, h), true),
        ExtendedPresetKind::Ribbon => (eval_ribbon(w, h, false), true),
        ExtendedPresetKind::Ribbon2 => (eval_ribbon(w, h, true), true),
        ExtendedPresetKind::Wave => (eval_wave(w, h, 1.0), true),
        ExtendedPresetKind::DoubleWave => (eval_wave(w, h, 2.0), true),
        ExtendedPresetKind::HorizontalScroll => (eval_scroll(w, h, true), true),
        ExtendedPresetKind::VerticalScroll => (eval_scroll(w, h, false), true),
        ExtendedPresetKind::LeftBrace => (eval_brace(w, h, true), false),
        ExtendedPresetKind::RightBrace => (eval_brace(w, h, false), false),
        ExtendedPresetKind::LeftBracket => (eval_bracket(w, h, true), false),
        ExtendedPresetKind::RightBracket => (eval_bracket(w, h, false), false),
        ExtendedPresetKind::FlowChartDocument => (eval_flowchart_document(w, h), true),
        ExtendedPresetKind::FlowChartPreparation => (eval_flowchart_preparation(w, h), true),
        ExtendedPresetKind::FlowChartManualInput => (eval_flowchart_manual_input(w, h), true),
        ExtendedPresetKind::FlowChartManualOperation => {
            (eval_flowchart_manual_operation(w, h), true)
        }
        ExtendedPresetKind::FlowChartDelay => (eval_flowchart_delay(w, h), true),
        ExtendedPresetKind::Arc => (eval_open_arc(w, h, adj), false),
        ExtendedPresetKind::BlockArc => (eval_block_arc_from_adj(w, h, adj), true),
        ExtendedPresetKind::Chord => (eval_chord(w, h, adj), true),
        ExtendedPresetKind::Pie => (eval_pie(w, h, adj), true),
        ExtendedPresetKind::PieWedge => (eval_pie_wedge(w, h), true),
        _ => (
            vec![
                PointTwip::new(0, 0),
                PointTwip::new(w, 0),
                PointTwip::new(w, h),
                PointTwip::new(0, h),
            ],
            true,
        ),
    }
}

/// Evaluates an `n`-pointed star (`star4..star32`) using alternating outer and inner polar radii.
pub fn eval_star(n_points: u8, inner_adj: i32, w: i32, h: i32) -> Vec<PointTwip> {
    let n = (n_points.clamp(4, 32)) as usize;
    let ratio = ((inner_adj.clamp(5_000, 48_000) as f64) / 50_000.0).clamp(0.1, 0.96);
    let (cx, cy, rx, ry) = (
        w as f64 * 0.5,
        h as f64 * 0.5,
        w as f64 * 0.5,
        h as f64 * 0.5,
    );
    let mut pts = Vec::with_capacity(n * 2);
    for i in 0..(n * 2) {
        let ang = -std::f64::consts::FRAC_PI_2 + (i as f64) * std::f64::consts::PI / (n as f64);
        let scale = if i % 2 == 0 { 1.0 } else { ratio };
        pts.push(PointTwip::new(
            (cx + rx * scale * ang.cos()).round() as i32,
            (cy + ry * scale * ang.sin()).round() as i32,
        ));
    }
    pts
}

/// Evaluates a regular `sides`-gon inscribed in `(0..w, 0..h)` starting at `start_deg`.
pub fn eval_regular_polygon(sides: u8, start_deg: f64, w: i32, h: i32) -> Vec<PointTwip> {
    let n = (sides.clamp(3, 32)) as usize;
    let (cx, cy, rx, ry) = (
        w as f64 * 0.5,
        h as f64 * 0.5,
        w as f64 * 0.5,
        h as f64 * 0.5,
    );
    let start = start_deg.to_radians();
    (0..n)
        .map(|i| {
            let ang = start + (i as f64) * std::f64::consts::TAU / (n as f64);
            PointTwip::new(
                (cx + rx * ang.cos()).round() as i32,
                (cy + ry * ang.sin()).round() as i32,
            )
        })
        .collect()
}

fn eval_trapezoid(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let dx = (((w.min(h) as i64) * (adj.clamp(0, 48_000) as i64)) / 100_000) as i32;
    vec![
        PointTwip::new(dx, 0),
        PointTwip::new(w - dx, 0),
        PointTwip::new(w, h),
        PointTwip::new(0, h),
    ]
}

fn eval_snip1_rect(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let d = (((w.min(h) as i64) * (adj.clamp(0, 50_000) as i64)) / 100_000) as i32;
    vec![
        PointTwip::new(0, 0),
        PointTwip::new(w - d, 0),
        PointTwip::new(w, d),
        PointTwip::new(w, h),
        PointTwip::new(0, h),
    ]
}

fn eval_round1_rect(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let r = (((w.min(h) as i64) * (adj.clamp(0, 50_000) as i64)) / 100_000) as i32;
    let mut pts = vec![PointTwip::new(0, 0), PointTwip::new(w - r, 0)];
    append_arc_deg((w - r, r), (r, r), 270.0, 360.0, 5, &mut pts);
    pts.push(PointTwip::new(w, h));
    pts.push(PointTwip::new(0, h));
    pts
}

fn eval_plaque(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let r = (((w.min(h) as i64) * (adj.clamp(4_000, 45_000) as i64)) / 100_000) as i32;
    let mut pts = Vec::with_capacity(24);
    append_arc_deg((0, 0), (r, r), 90.0, 0.0, 4, &mut pts);
    append_arc_deg((w, 0), (r, r), 180.0, 90.0, 4, &mut pts);
    append_arc_deg((w, h), (r, r), 270.0, 180.0, 4, &mut pts);
    append_arc_deg((0, h), (r, r), 360.0, 270.0, 4, &mut pts);
    pts
}

fn eval_frame(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let t = ((((w.min(h) as i64) * (adj.clamp(4_000, 40_000) as i64)) / 100_000) as i32).max(1);
    vec![
        PointTwip::new(0, 0),
        PointTwip::new(w, 0),
        PointTwip::new(w, h),
        PointTwip::new(0, h),
        PointTwip::new(0, 0),
        PointTwip::new(t, t),
        PointTwip::new(t, h - t),
        PointTwip::new(w - t, h - t),
        PointTwip::new(w - t, t),
        PointTwip::new(t, t),
    ]
}

fn eval_math_plus(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let m = (((w.min(h) as i64) * (adj.clamp(10_000, 45_000) as i64)) / 100_000) as i32;
    vec![
        PointTwip::new(m, 0),
        PointTwip::new(w - m, 0),
        PointTwip::new(w - m, m),
        PointTwip::new(w, m),
        PointTwip::new(w, h - m),
        PointTwip::new(w - m, h - m),
        PointTwip::new(w - m, h),
        PointTwip::new(m, h),
        PointTwip::new(m, h - m),
        PointTwip::new(0, h - m),
        PointTwip::new(0, m),
        PointTwip::new(m, m),
    ]
}

fn eval_moon(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let frac = (adj.clamp(15_000, 85_000) as f64) / 100_000.0;
    let mut pts = Vec::with_capacity(34);
    let cy = h as f64 * 0.5;
    let ry = h as f64 * 0.5;
    let rx_out = w as f64;
    let rx_in = (w as f64) * (1.0 - frac);
    for i in 0..=16 {
        let ang = -std::f64::consts::FRAC_PI_2 - (i as f64) * std::f64::consts::PI / 16.0;
        pts.push(PointTwip::new(
            (w as f64 + rx_out * ang.cos()).round() as i32,
            (cy + ry * ang.sin()).round() as i32,
        ));
    }
    for i in (0..=16).rev() {
        let ang = -std::f64::consts::FRAC_PI_2 - (i as f64) * std::f64::consts::PI / 16.0;
        pts.push(PointTwip::new(
            (w as f64 + rx_in * ang.cos()).round() as i32,
            (cy + ry * ang.sin()).round() as i32,
        ));
    }
    pts
}

fn eval_heart(w: i32, h: i32) -> Vec<PointTwip> {
    let mut pts = Vec::with_capacity(36);
    for i in 0..36 {
        let t = (i as f64) * std::f64::consts::TAU / 36.0;
        let hx = 16.0 * t.sin().powi(3);
        let hy =
            -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
        let nx = (hx + 16.0) / 32.0;
        let ny = (hy + 12.0) / 29.0;
        pts.push(PointTwip::new(
            (nx * (w as f64)).round() as i32,
            (ny * (h as f64)).round() as i32,
        ));
    }
    pts
}

fn eval_lightning_bolt(w: i32, h: i32) -> Vec<PointTwip> {
    let norm = [
        (0.39, 0.0),
        (0.67, 0.28),
        (0.55, 0.34),
        (0.88, 0.58),
        (0.74, 0.64),
        (1.0, 1.0),
        (0.48, 0.72),
        (0.59, 0.66),
        (0.25, 0.45),
        (0.37, 0.38),
        (0.0, 0.17),
    ];
    norm.iter()
        .map(|&(u, v)| {
            PointTwip::new(
                (u * (w as f64)).round() as i32,
                (v * (h as f64)).round() as i32,
            )
        })
        .collect()
}

fn eval_wedge_round_rect_callout(w: i32, h: i32, adj: &[(String, i32)]) -> Vec<PointTwip> {
    let tip_x = w / 2 + (((w as i64) * (adj_or(adj, "adj1", -20_833) as i64)) / 100_000) as i32;
    let tip_y = h / 2 + (((h as i64) * (adj_or(adj, "adj2", 62_500) as i64)) / 100_000) as i32;
    let r = (((w.min(h) as i64) * (adj_or(adj, "adj3", 16_667).clamp(0, 35_000) as i64)) / 100_000)
        as i32;
    let body_h = if tip_y > h { h } else { (h * 78) / 100 };
    let mut pts = Vec::with_capacity(28);
    append_arc_deg((w - r, r), (r, r), 270.0, 360.0, 4, &mut pts);
    append_arc_deg((w - r, body_h - r), (r, r), 0.0, 90.0, 4, &mut pts);
    let base_r = (w * 46 / 100).clamp(r, w - r);
    let base_l = (w * 28 / 100).clamp(r, base_r);
    pts.push(PointTwip::new(base_r, body_h));
    pts.push(PointTwip::new(
        tip_x.clamp(-w / 2, w * 3 / 2),
        tip_y.max(body_h + 20),
    ));
    pts.push(PointTwip::new(base_l, body_h));
    append_arc_deg((r, body_h - r), (r, r), 90.0, 180.0, 4, &mut pts);
    append_arc_deg((r, r), (r, r), 180.0, 270.0, 4, &mut pts);
    pts
}

fn eval_wedge_ellipse_callout(w: i32, h: i32, adj: &[(String, i32)]) -> Vec<PointTwip> {
    let tip_x = w / 2 + (((w as i64) * (adj_or(adj, "adj1", -20_833) as i64)) / 100_000) as i32;
    let tip_y = h / 2 + (((h as i64) * (adj_or(adj, "adj2", 62_500) as i64)) / 100_000) as i32;
    let (cx, cy, rx, ry) = (
        w as f64 * 0.5,
        h as f64 * 0.42,
        w as f64 * 0.5,
        h as f64 * 0.42,
    );
    let tip_ang = ((tip_y as f64) - cy).atan2((tip_x as f64) - cx);
    let half_gap = 0.22f64;
    let mut pts = Vec::with_capacity(32);
    pts.push(PointTwip::new(tip_x, tip_y));
    let span = std::f64::consts::TAU - 2.0 * half_gap;
    for s in 0..=28 {
        let ang = tip_ang + half_gap + span * (s as f64) / 28.0;
        pts.push(PointTwip::new(
            (cx + rx * ang.cos()).round() as i32,
            (cy + ry * ang.sin()).round() as i32,
        ));
    }
    pts
}

fn eval_cloud_callout(
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let (cx, cy, rx, ry) = (
        w as f64 * 0.52,
        h as f64 * 0.40,
        w as f64 * 0.44,
        h as f64 * 0.34,
    );
    let puffs = 10usize;
    let mut cloud = Vec::with_capacity(puffs * 5);
    for p in 0..puffs {
        let a0 = (p as f64) * std::f64::consts::TAU / (puffs as f64);
        let a1 = ((p + 1) as f64) * std::f64::consts::TAU / (puffs as f64);
        let mid = (a0 + a1) * 0.5;
        for s in 0..5 {
            let t = (s as f64) / 5.0;
            let ang = a0 + (a1 - a0) * t;
            let bump = 1.0 + 0.14 * (t * std::f64::consts::PI).sin();
            let px = cx + rx * bump * ang.cos() + 0.04 * rx * mid.cos();
            let py = cy + ry * bump * ang.sin() + 0.04 * ry * mid.sin();
            cloud.push(PointTwip::new(px.round() as i32, py.round() as i32));
        }
    }
    let mut out = vec![TessellatedContour {
        points: cloud,
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    }];
    for &(u, v, r_frac) in &[(0.28, 0.78, 0.07), (0.18, 0.87, 0.05), (0.10, 0.94, 0.03)] {
        let r = ((w.min(h) as f64) * r_frac).max(16.0).round() as i32;
        out.push(TessellatedContour {
            points: eval_regular_polygon(12, 0.0, r * 2, r * 2)
                .into_iter()
                .map(|p| {
                    PointTwip::new(
                        p.x.0 + (u * w as f64) as i32 - r,
                        p.y.0 + (v * h as f64) as i32 - r,
                    )
                })
                .collect(),
            closed: true,
            fill_hex: fill_hex.clone(),
            stroke: stroke.clone(),
        });
    }
    out
}

fn eval_accent_border_callout(
    segments: u8,
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let body = TessellatedContour {
        points: vec![
            PointTwip::new(0, 0),
            PointTwip::new(w, 0),
            PointTwip::new(w, h),
            PointTwip::new(0, h),
        ],
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    };
    let accent = TessellatedContour {
        points: vec![PointTwip::new(-w / 10, 0), PointTwip::new(-w / 10, h)],
        closed: false,
        fill_hex: None,
        stroke: stroke.clone(),
    };
    let leader_pts = match segments {
        1 => vec![
            PointTwip::new(-w / 10, h / 2),
            PointTwip::new(-w / 2, h + h / 3),
        ],
        2 => vec![
            PointTwip::new(-w / 10, h / 2),
            PointTwip::new(-w / 3, h / 2),
            PointTwip::new(-w / 2, h + h / 3),
        ],
        _ => vec![
            PointTwip::new(-w / 10, h / 2),
            PointTwip::new(-w / 4, h / 2),
            PointTwip::new(-w / 3, h),
            PointTwip::new(-w / 2, h + h / 3),
        ],
    };
    let leader = TessellatedContour {
        points: leader_pts,
        closed: false,
        fill_hex: None,
        stroke: stroke.clone(),
    };
    vec![body, accent, leader]
}

fn eval_curved_arrow(w: i32, h: i32, dir: u8) -> Vec<PointTwip> {
    let base = eval_curved_right_arrow_base(w, h);
    match dir {
        1 => base
            .into_iter()
            .map(|p| PointTwip::new(w - p.x.0, p.y.0))
            .rev()
            .collect(),
        2 => base
            .into_iter()
            .map(|p| PointTwip::new(p.y.0 * w / h.max(1), w - p.x.0 * h / w.max(1)))
            .collect(),
        3 => base
            .into_iter()
            .map(|p| PointTwip::new(p.y.0 * w / h.max(1), p.x.0 * h / w.max(1)))
            .collect(),
        _ => base,
    }
}

fn eval_curved_right_arrow_base(w: i32, h: i32) -> Vec<PointTwip> {
    let mut pts = Vec::with_capacity(28);
    let rx_out = (w as f64) * 0.72;
    let rx_in = (w as f64) * 0.46;
    let cy = (h as f64) * 0.50;
    let ry = (h as f64) * 0.44;
    for i in 0..=10 {
        let ang = -std::f64::consts::FRAC_PI_2 + (i as f64) * std::f64::consts::PI / 10.0;
        pts.push(PointTwip::new(
            (rx_out - rx_out * ang.cos()).round() as i32,
            (cy + ry * ang.sin()).round() as i32,
        ));
    }
    pts.push(PointTwip::new(w, (h * 74) / 100));
    pts.push(PointTwip::new((w * 66) / 100, h));
    for i in (0..=10).rev() {
        let ang = -std::f64::consts::FRAC_PI_2 + (i as f64) * std::f64::consts::PI / 10.0;
        pts.push(PointTwip::new(
            (rx_out - rx_in * ang.cos()).round() as i32,
            (cy + (ry * 0.72) * ang.sin()).round() as i32,
        ));
    }
    pts
}

fn eval_circular_arrow(w: i32, h: i32, adj: &[(String, i32)]) -> Vec<PointTwip> {
    let thick = (adj_or(adj, "adj1", 12_500).clamp(5_000, 35_000) as f64) / 100_000.0;
    let (cx, cy) = (w as f64 * 0.5, h as f64 * 0.5);
    let (rx, ry) = (w as f64 * 0.46, h as f64 * 0.46);
    let (irx, iry) = (rx * (1.0 - thick * 2.0), ry * (1.0 - thick * 2.0));
    let mut pts = Vec::with_capacity(40);
    for i in 0..=18 {
        let ang = (15.0 + 255.0 * (i as f64) / 18.0).to_radians();
        pts.push(PointTwip::new(
            (cx + rx * ang.cos()).round() as i32,
            (cy + ry * ang.sin()).round() as i32,
        ));
    }
    let tip_ang = 305.0f64.to_radians();
    let base_ang = 270.0f64.to_radians();
    pts.push(PointTwip::new(
        (cx + (rx * 1.09) * base_ang.cos()).round() as i32,
        (cy + (ry * 1.09) * base_ang.sin()).round() as i32,
    ));
    pts.push(PointTwip::new(
        (cx + ((rx + irx) * 0.5) * tip_ang.cos()).round() as i32,
        (cy + ((ry + iry) * 0.5) * tip_ang.sin()).round() as i32,
    ));
    pts.push(PointTwip::new(
        (cx + (irx * 0.88) * base_ang.cos()).round() as i32,
        (cy + (iry * 0.88) * base_ang.sin()).round() as i32,
    ));
    for i in (0..=18).rev() {
        let ang = (15.0 + 255.0 * (i as f64) / 18.0).to_radians();
        pts.push(PointTwip::new(
            (cx + irx * ang.cos()).round() as i32,
            (cy + iry * ang.sin()).round() as i32,
        ));
    }
    pts
}

fn eval_uturn_arrow(w: i32, h: i32) -> Vec<PointTwip> {
    let t = (w / 5).max(16);
    let head_x = w - t - t / 2;
    let head_y = (h * 62) / 100;
    let mut pts = vec![PointTwip::new(0, h)];
    append_arc_deg(
        (w / 2, w / 2),
        (w / 2, (w / 2).min(h / 2)),
        180.0,
        360.0,
        12,
        &mut pts,
    );
    pts.push(PointTwip::new(w, head_y));
    pts.push(PointTwip::new(head_x + t * 2, head_y));
    pts.push(PointTwip::new(head_x + t / 2, h));
    pts.push(PointTwip::new(head_x - t, head_y));
    pts.push(PointTwip::new(w - t, head_y));
    append_arc_deg(
        (w / 2, w / 2),
        ((w / 2 - t).max(4), ((w / 2).min(h / 2) - t).max(4)),
        360.0,
        180.0,
        10,
        &mut pts,
    );
    pts.push(PointTwip::new(t, h));
    pts
}

fn eval_quad_arrow(w: i32, h: i32) -> Vec<PointTwip> {
    let (cx, cy) = (w / 2, h / 2);
    let (st_x, st_y) = (w / 10, h / 10);
    let (hl_x, hl_y) = (w / 5, h / 5);
    let (hw_x, hw_y) = (w / 5, h / 5);
    vec![
        PointTwip::new(cx, 0),
        PointTwip::new(cx + hw_x, hl_y),
        PointTwip::new(cx + st_x, hl_y),
        PointTwip::new(cx + st_x, cy - st_y),
        PointTwip::new(w - hl_x, cy - st_y),
        PointTwip::new(w - hl_x, cy - hw_y),
        PointTwip::new(w, cy),
        PointTwip::new(w - hl_x, cy + hw_y),
        PointTwip::new(w - hl_x, cy + st_y),
        PointTwip::new(cx + st_x, cy + st_y),
        PointTwip::new(cx + st_x, h - hl_y),
        PointTwip::new(cx + hw_x, h - hl_y),
        PointTwip::new(cx, h),
        PointTwip::new(cx - hw_x, h - hl_y),
        PointTwip::new(cx - st_x, h - hl_y),
        PointTwip::new(cx - st_x, cy + st_y),
        PointTwip::new(hl_x, cy + st_y),
        PointTwip::new(hl_x, cy + hw_y),
        PointTwip::new(0, cy),
        PointTwip::new(hl_x, cy - hw_y),
        PointTwip::new(hl_x, cy - st_y),
        PointTwip::new(cx - st_x, cy - st_y),
        PointTwip::new(cx - st_x, hl_y),
        PointTwip::new(cx - hw_x, hl_y),
    ]
}

fn eval_striped_right_arrow(
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let (yt, yb) = (h / 4, (h * 3) / 4);
    let s1 = rect_contour(0, yt, (w * 6) / 100, yb - yt, fill_hex, stroke);
    let s2 = rect_contour(
        (w * 11) / 100,
        yt,
        (w * 10) / 100,
        yb - yt,
        fill_hex,
        stroke,
    );
    let neck = (w * 65) / 100;
    let body = TessellatedContour {
        points: vec![
            PointTwip::new((w * 26) / 100, yt),
            PointTwip::new(neck, yt),
            PointTwip::new(neck, 0),
            PointTwip::new(w, h / 2),
            PointTwip::new(neck, h),
            PointTwip::new(neck, yb),
            PointTwip::new((w * 26) / 100, yb),
        ],
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    };
    vec![s1, s2, body]
}

fn eval_ribbon(w: i32, h: i32, flipped: bool) -> Vec<PointTwip> {
    let (top, bot) = if flipped {
        ((h * 22) / 100, h)
    } else {
        (0, (h * 78) / 100)
    };
    let (tail_y0, tail_y1) = if flipped {
        (0, (h * 78) / 100)
    } else {
        ((h * 22) / 100, h)
    };
    vec![
        PointTwip::new(0, tail_y0),
        PointTwip::new((w * 22) / 100, tail_y0),
        PointTwip::new((w * 22) / 100, top),
        PointTwip::new((w * 78) / 100, top),
        PointTwip::new((w * 78) / 100, tail_y0),
        PointTwip::new(w, tail_y0),
        PointTwip::new((w * 90) / 100, (tail_y0 + tail_y1) / 2),
        PointTwip::new(w, tail_y1),
        PointTwip::new((w * 78) / 100, tail_y1),
        PointTwip::new((w * 78) / 100, bot),
        PointTwip::new((w * 22) / 100, bot),
        PointTwip::new((w * 22) / 100, tail_y1),
        PointTwip::new(0, tail_y1),
        PointTwip::new((w * 10) / 100, (tail_y0 + tail_y1) / 2),
    ]
}

fn eval_wave(w: i32, h: i32, cycles: f64) -> Vec<PointTwip> {
    let amp = (h as f64) * 0.14;
    let steps = 20usize;
    let mut pts = Vec::with_capacity((steps + 1) * 2);
    for i in 0..=steps {
        let u = (i as f64) / (steps as f64);
        let y = amp + amp * (u * cycles * std::f64::consts::TAU).sin();
        pts.push(PointTwip::new(
            (u * w as f64).round() as i32,
            y.round() as i32,
        ));
    }
    for i in (0..=steps).rev() {
        let u = (i as f64) / (steps as f64);
        let y = (h as f64) - amp + amp * (u * cycles * std::f64::consts::TAU).sin();
        pts.push(PointTwip::new(
            (u * w as f64).round() as i32,
            y.round() as i32,
        ));
    }
    pts
}

fn eval_brace(w: i32, h: i32, is_left: bool) -> Vec<PointTwip> {
    let r = (w / 2).min(h / 8).max(4);
    let mut pts = Vec::with_capacity(22);
    let x_out = if is_left { w } else { 0 };
    let x_mid = w / 2;
    let x_tip = if is_left { 0 } else { w };
    pts.push(PointTwip::new(x_out, 0));
    pts.push(PointTwip::new(x_mid, r));
    pts.push(PointTwip::new(x_mid, h / 2 - r));
    pts.push(PointTwip::new(x_tip, h / 2));
    pts.push(PointTwip::new(x_mid, h / 2 + r));
    pts.push(PointTwip::new(x_mid, h - r));
    pts.push(PointTwip::new(x_out, h));
    pts
}

fn eval_bracket(w: i32, h: i32, is_left: bool) -> Vec<PointTwip> {
    let (x0, x1) = if is_left { (w, 0) } else { (0, w) };
    vec![
        PointTwip::new(x0, 0),
        PointTwip::new(x1, 0),
        PointTwip::new(x1, h),
        PointTwip::new(x0, h),
    ]
}

fn eval_brace_pair(
    w: i32,
    h: i32,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let bw = (w / 8).max(24);
    let left = eval_brace(bw, h, true);
    let right: Vec<PointTwip> = eval_brace(bw, h, false)
        .into_iter()
        .map(|p| PointTwip::new(p.x.0 + w - bw, p.y.0))
        .collect();
    vec![
        TessellatedContour {
            points: left,
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: right,
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
    ]
}

fn eval_bracket_pair(
    w: i32,
    h: i32,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let bw = (w / 8).max(24);
    let left = eval_bracket(bw, h, true);
    let right: Vec<PointTwip> = eval_bracket(bw, h, false)
        .into_iter()
        .map(|p| PointTwip::new(p.x.0 + w - bw, p.y.0))
        .collect();
    vec![
        TessellatedContour {
            points: left,
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: right,
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
    ]
}

fn eval_flowchart_document(w: i32, h: i32) -> Vec<PointTwip> {
    let mut pts = vec![PointTwip::new(0, 0), PointTwip::new(w, 0)];
    let base_y = (h as f64) * 0.86;
    let amp = (h as f64) * 0.12;
    for i in (0..=16).rev() {
        let u = (i as f64) / 16.0;
        let y = base_y + amp * (u * std::f64::consts::TAU).sin();
        pts.push(PointTwip::new(
            (u * w as f64).round() as i32,
            y.round() as i32,
        ));
    }
    pts
}

fn eval_flowchart_preparation(w: i32, h: i32) -> Vec<PointTwip> {
    let dx = (w / 6).max(16);
    vec![
        PointTwip::new(dx, 0),
        PointTwip::new(w - dx, 0),
        PointTwip::new(w, h / 2),
        PointTwip::new(w - dx, h),
        PointTwip::new(dx, h),
        PointTwip::new(0, h / 2),
    ]
}

fn eval_flowchart_manual_input(w: i32, h: i32) -> Vec<PointTwip> {
    vec![
        PointTwip::new(0, h / 5),
        PointTwip::new(w, 0),
        PointTwip::new(w, h),
        PointTwip::new(0, h),
    ]
}

fn eval_flowchart_delay(w: i32, h: i32) -> Vec<PointTwip> {
    let mut pts = vec![PointTwip::new(0, 0), PointTwip::new(w / 2, 0)];
    append_arc_deg((w / 2, h / 2), (w / 2, h / 2), 270.0, 450.0, 14, &mut pts);
    pts.push(PointTwip::new(0, h));
    pts
}

fn eval_flowchart_predefined_process(
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let inset = (w / 8).max(16);
    vec![
        rect_contour(0, 0, w, h, fill_hex, stroke),
        TessellatedContour {
            points: vec![PointTwip::new(inset, 0), PointTwip::new(inset, h)],
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: vec![PointTwip::new(w - inset, 0), PointTwip::new(w - inset, h)],
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
    ]
}

fn eval_flowchart_circle_cross(
    orthogonal: bool,
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let ring = TessellatedContour {
        points: eval_regular_polygon(24, 0.0, w, h),
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    };
    let (l1, l2) = if orthogonal {
        (
            vec![PointTwip::new(w / 2, 0), PointTwip::new(w / 2, h)],
            vec![PointTwip::new(0, h / 2), PointTwip::new(w, h / 2)],
        )
    } else {
        let d = ((w as f64) * 0.146).round() as i32;
        let dy = ((h as f64) * 0.146).round() as i32;
        (
            vec![PointTwip::new(d, dy), PointTwip::new(w - d, h - dy)],
            vec![PointTwip::new(w - d, dy), PointTwip::new(d, h - dy)],
        )
    };
    vec![
        ring,
        TessellatedContour {
            points: l1,
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: l2,
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
    ]
}

fn eval_open_arc(w: i32, h: i32, adj: &[(String, i32)]) -> Vec<PointTwip> {
    let a0 = (adj_or(adj, "adj1", 16_200_000) as f64) / 60_000.0;
    let a1 = (adj_or(adj, "adj2", 0) as f64) / 60_000.0;
    let end = if a1 <= a0 { a1 + 360.0 } else { a1 };
    let mut pts = Vec::new();
    append_arc_deg((w / 2, h / 2), (w / 2, h / 2), a0, end, 20, &mut pts);
    pts
}

fn eval_block_arc_from_adj(w: i32, h: i32, adj: &[(String, i32)]) -> Vec<PointTwip> {
    let a0 = (adj_or(adj, "adj1", 10_800_000) as f64) / 60_000.0;
    let a1 = (adj_or(adj, "adj2", 0) as f64) / 60_000.0;
    let end = if a1 <= a0 { a1 + 360.0 } else { a1 };
    eval_block_arc(w, h, a0, end, adj_or(adj, "adj3", 25_000))
}

fn eval_block_arc(w: i32, h: i32, a0_deg: f64, a1_deg: f64, thick_adj: i32) -> Vec<PointTwip> {
    let frac = (thick_adj.clamp(5_000, 48_000) as f64) / 50_000.0;
    let (cx, cy, rx, ry) = (w / 2, h / 2, w / 2, h / 2);
    let irx = ((rx as f64) * (1.0 - frac)).max(4.0).round() as i32;
    let iry = ((ry as f64) * (1.0 - frac)).max(4.0).round() as i32;
    let mut pts = Vec::with_capacity(44);
    append_arc_deg((cx, cy), (rx, ry), a0_deg, a1_deg, 20, &mut pts);
    append_arc_deg((cx, cy), (irx, iry), a1_deg, a0_deg, 20, &mut pts);
    pts
}

fn eval_chord(w: i32, h: i32, adj: &[(String, i32)]) -> Vec<PointTwip> {
    let a0 = (adj_or(adj, "adj1", 2_700_000) as f64) / 60_000.0;
    let a1 = (adj_or(adj, "adj2", 16_200_000) as f64) / 60_000.0;
    let end = if a1 <= a0 { a1 + 360.0 } else { a1 };
    let mut pts = Vec::new();
    append_arc_deg((w / 2, h / 2), (w / 2, h / 2), a0, end, 22, &mut pts);
    pts
}

fn eval_pie(w: i32, h: i32, adj: &[(String, i32)]) -> Vec<PointTwip> {
    let a0 = (adj_or(adj, "adj1", 0) as f64) / 60_000.0;
    let a1 = (adj_or(adj, "adj2", 16_200_000) as f64) / 60_000.0;
    let end = if a1 <= a0 { a1 + 360.0 } else { a1 };
    let mut pts = vec![PointTwip::new(w / 2, h / 2)];
    append_arc_deg((w / 2, h / 2), (w / 2, h / 2), a0, end, 22, &mut pts);
    pts
}

fn eval_3d_cube(
    w: i32,
    h: i32,
    adj: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let d = ((((w.min(h) as i64) * (adj.clamp(8_000, 45_000) as i64)) / 100_000) as i32).max(16);
    let front = rect_contour(0, d, w - d, h - d, fill_hex, stroke);
    let top = TessellatedContour {
        points: vec![
            PointTwip::new(0, d),
            PointTwip::new(d, 0),
            PointTwip::new(w, 0),
            PointTwip::new(w - d, d),
        ],
        closed: true,
        fill_hex: fill_hex.as_deref().map(|hex| shade_hex_factor(hex, 1.18)),
        stroke: stroke.clone(),
    };
    let side = TessellatedContour {
        points: vec![
            PointTwip::new(w - d, d),
            PointTwip::new(w, 0),
            PointTwip::new(w, h - d),
            PointTwip::new(w - d, h),
        ],
        closed: true,
        fill_hex: fill_hex.as_deref().map(|hex| shade_hex_factor(hex, 0.80)),
        stroke: stroke.clone(),
    };
    vec![front, top, side]
}

fn eval_cylinder_can(
    w: i32,
    h: i32,
    adj: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let ry = ((((h as i64) * (adj.clamp(8_000, 35_000) as i64)) / 200_000) as i32).max(12);
    let mut body = Vec::with_capacity(28);
    append_arc_deg((w / 2, ry), (w / 2, ry), 180.0, 360.0, 12, &mut body);
    append_arc_deg((w / 2, h - ry), (w / 2, ry), 0.0, 180.0, 12, &mut body);
    let mut cap = Vec::with_capacity(24);
    append_arc_deg((w / 2, ry), (w / 2, ry), 0.0, 360.0, 20, &mut cap);
    vec![
        TessellatedContour {
            points: body,
            closed: true,
            fill_hex: fill_hex.clone(),
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: cap,
            closed: true,
            fill_hex: fill_hex.as_deref().map(|hex| shade_hex_factor(hex, 1.15)),
            stroke: stroke.clone(),
        },
    ]
}

fn eval_3d_bevel(
    w: i32,
    h: i32,
    adj: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let b = ((((w.min(h) as i64) * (adj.clamp(5_000, 35_000) as i64)) / 100_000) as i32).max(12);
    let top = vec![
        PointTwip::new(0, 0),
        PointTwip::new(w, 0),
        PointTwip::new(w - b, b),
        PointTwip::new(b, b),
    ];
    let right = vec![
        PointTwip::new(w, 0),
        PointTwip::new(w, h),
        PointTwip::new(w - b, h - b),
        PointTwip::new(w - b, b),
    ];
    let bottom = vec![
        PointTwip::new(0, h),
        PointTwip::new(b, h - b),
        PointTwip::new(w - b, h - b),
        PointTwip::new(w, h),
    ];
    let left = vec![
        PointTwip::new(0, 0),
        PointTwip::new(b, b),
        PointTwip::new(b, h - b),
        PointTwip::new(0, h),
    ];
    vec![
        rect_contour(b, b, w - 2 * b, h - 2 * b, fill_hex, stroke),
        TessellatedContour {
            points: top,
            closed: true,
            fill_hex: fill_hex.as_deref().map(|x| shade_hex_factor(x, 1.25)),
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: left,
            closed: true,
            fill_hex: fill_hex.as_deref().map(|x| shade_hex_factor(x, 1.12)),
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: right,
            closed: true,
            fill_hex: fill_hex.as_deref().map(|x| shade_hex_factor(x, 0.82)),
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: bottom,
            closed: true,
            fill_hex: fill_hex.as_deref().map(|x| shade_hex_factor(x, 0.70)),
            stroke: stroke.clone(),
        },
    ]
}

fn eval_folded_corner(
    w: i32,
    h: i32,
    adj: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let d = ((((w.min(h) as i64) * (adj.clamp(6_000, 40_000) as i64)) / 100_000) as i32).max(16);
    let body = TessellatedContour {
        points: vec![
            PointTwip::new(0, 0),
            PointTwip::new(w, 0),
            PointTwip::new(w, h - d),
            PointTwip::new(w - d, h),
            PointTwip::new(0, h),
        ],
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    };
    let flap = TessellatedContour {
        points: vec![
            PointTwip::new(w - d, h),
            PointTwip::new(w - d, h - d),
            PointTwip::new(w, h - d),
        ],
        closed: true,
        fill_hex: fill_hex.as_deref().map(|x| shade_hex_factor(x, 0.78)),
        stroke: stroke.clone(),
    };
    vec![body, flap]
}

fn rect_contour(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> TessellatedContour {
    TessellatedContour {
        points: vec![
            PointTwip::new(x, y),
            PointTwip::new(x + w, y),
            PointTwip::new(x + w, y + h),
            PointTwip::new(x, y + h),
        ],
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    }
}

fn append_arc_deg(
    (cx, cy): (i32, i32),
    (rx, ry): (i32, i32),
    a0: f64,
    a1: f64,
    steps: usize,
    out: &mut Vec<PointTwip>,
) {
    let n = steps.max(2);
    for s in 0..=n {
        let ang = (a0 + (a1 - a0) * (s as f64) / (n as f64)).to_radians();
        out.push(PointTwip::new(
            cx + ((rx as f64) * ang.cos()).round() as i32,
            cy + ((ry as f64) * ang.sin()).round() as i32,
        ));
    }
}

fn adj_or(adjustments: &[(String, i32)], name: &str, def: i32) -> i32 {
    adjustments
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| *v)
        .unwrap_or(def)
}

fn default_star_inner(n: u8) -> i32 {
    match n {
        4 => 12_500,
        5 => 19_098,
        6 => 25_000,
        _ => 37_500,
    }
}

fn shade_hex_factor(hex: &str, factor: f64) -> String {
    let h = hex.trim_start_matches('#');
    if h.len() < 6 {
        return "B4C7E7".to_string();
    }
    let scale = |c: u8| -> u8 { ((c as f64) * factor).round().clamp(0.0, 255.0) as u8 };
    let r = scale(u8::from_str_radix(&h[0..2], 16).unwrap_or(180));
    let g = scale(u8::from_str_radix(&h[2..4], 16).unwrap_or(198));
    let b = scale(u8::from_str_radix(&h[4..6], 16).unwrap_or(231));
    format!("{:02X}{:02X}{:02X}", r, g, b)
}

fn eval_snip2_same_rect(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let d = (((w.min(h) as i64) * (adj.clamp(0, 50_000) as i64)) / 100_000) as i32;
    vec![
        PointTwip::new(d, 0),
        PointTwip::new(w - d, 0),
        PointTwip::new(w, d),
        PointTwip::new(w, h),
        PointTwip::new(0, h),
        PointTwip::new(0, d),
    ]
}

fn eval_round2_same_rect(w: i32, h: i32, adj: i32) -> Vec<PointTwip> {
    let r = (((w.min(h) as i64) * (adj.clamp(0, 50_000) as i64)) / 100_000) as i32;
    let mut pts = Vec::with_capacity(16);
    append_arc_deg((r, r), (r, r), 180.0, 270.0, 4, &mut pts);
    append_arc_deg((w - r, r), (r, r), 270.0, 360.0, 4, &mut pts);
    pts.push(PointTwip::new(w, h));
    pts.push(PointTwip::new(0, h));
    pts
}

fn eval_math_minus(w: i32, h: i32) -> Vec<PointTwip> {
    let (yt, yb) = ((h * 38) / 100, (h * 62) / 100);
    vec![
        PointTwip::new(0, yt),
        PointTwip::new(w, yt),
        PointTwip::new(w, yb),
        PointTwip::new(0, yb),
    ]
}

fn eval_math_multiply(w: i32, h: i32) -> Vec<PointTwip> {
    let (cx, cy) = (w as f64 * 0.5, h as f64 * 0.5);
    let base = eval_math_plus(w, h, 35_000);
    let c45 = std::f64::consts::FRAC_1_SQRT_2;
    base.into_iter()
        .map(|p| {
            let dx = (p.x.0 as f64) - cx;
            let dy = (p.y.0 as f64) - cy;
            PointTwip::new(
                (cx + dx * c45 - dy * c45).round() as i32,
                (cy + dx * c45 + dy * c45).round() as i32,
            )
        })
        .collect()
}

fn eval_math_equal(
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let bar_h = (h * 20) / 100;
    vec![
        rect_contour(0, (h * 22) / 100, w, bar_h, fill_hex, stroke),
        rect_contour(0, (h * 58) / 100, w, bar_h, fill_hex, stroke),
    ]
}

fn eval_gear(w: i32, h: i32, teeth: usize) -> Vec<PointTwip> {
    let (cx, cy, rx, ry) = (
        w as f64 * 0.5,
        h as f64 * 0.5,
        w as f64 * 0.5,
        h as f64 * 0.5,
    );
    let mut pts = Vec::with_capacity(teeth * 4);
    for t in 0..teeth {
        let base = (t as f64) * std::f64::consts::TAU / (teeth as f64);
        let step = std::f64::consts::TAU / ((teeth * 4) as f64);
        for (k, scale) in [(0, 0.76), (1, 1.0), (2, 1.0), (3, 0.76)] {
            let ang = base + (k as f64) * step;
            pts.push(PointTwip::new(
                (cx + rx * scale * ang.cos()).round() as i32,
                (cy + ry * scale * ang.sin()).round() as i32,
            ));
        }
    }
    pts
}

fn eval_teardrop(w: i32, h: i32) -> Vec<PointTwip> {
    let mut pts = vec![PointTwip::new(w, 0)];
    append_arc_deg((w / 2, h / 2), (w / 2, h / 2), 0.0, 270.0, 20, &mut pts);
    pts
}

fn eval_no_smoking(
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let ring = TessellatedContour {
        points: eval_block_arc(w, h, 0.0, 359.5, 18_000),
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    };
    let bar = TessellatedContour {
        points: vec![
            PointTwip::new((w * 18) / 100, (h * 12) / 100),
            PointTwip::new((w * 88) / 100, (h * 82) / 100),
            PointTwip::new((w * 82) / 100, (h * 88) / 100),
            PointTwip::new((w * 12) / 100, (h * 18) / 100),
        ],
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    };
    vec![ring, bar]
}

fn eval_sun(
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let mut out = vec![TessellatedContour {
        points: eval_regular_polygon(24, 0.0, w / 2, h / 2)
            .into_iter()
            .map(|p| PointTwip::new(p.x.0 + w / 4, p.y.0 + h / 4))
            .collect(),
        closed: true,
        fill_hex: fill_hex.clone(),
        stroke: stroke.clone(),
    }];
    let (cx, cy, rx, ry) = (
        w as f64 * 0.5,
        h as f64 * 0.5,
        w as f64 * 0.5,
        h as f64 * 0.5,
    );
    for k in 0..8 {
        let ang = (k as f64) * std::f64::consts::FRAC_PI_4;
        let tip = PointTwip::new(
            (cx + rx * ang.cos()).round() as i32,
            (cy + ry * ang.sin()).round() as i32,
        );
        let b1 = PointTwip::new(
            (cx + rx * 0.62 * (ang - 0.16).cos()).round() as i32,
            (cy + ry * 0.62 * (ang - 0.16).sin()).round() as i32,
        );
        let b2 = PointTwip::new(
            (cx + rx * 0.62 * (ang + 0.16).cos()).round() as i32,
            (cy + ry * 0.62 * (ang + 0.16).sin()).round() as i32,
        );
        out.push(TessellatedContour {
            points: vec![tip, b1, b2],
            closed: true,
            fill_hex: fill_hex.clone(),
            stroke: stroke.clone(),
        });
    }
    out
}

fn eval_scroll(w: i32, h: i32, horizontal: bool) -> Vec<PointTwip> {
    let (dx, dy) = if horizontal {
        (w / 10, h / 8)
    } else {
        (w / 8, h / 10)
    };
    vec![
        PointTwip::new(dx, 0),
        PointTwip::new(w, 0),
        PointTwip::new(w - dx, dy),
        PointTwip::new(w - dx, h),
        PointTwip::new(0, h),
        PointTwip::new(dx, h - dy),
    ]
}

fn eval_flowchart_manual_operation(w: i32, h: i32) -> Vec<PointTwip> {
    let dx = w / 5;
    vec![
        PointTwip::new(0, 0),
        PointTwip::new(w, 0),
        PointTwip::new(w - dx, h),
        PointTwip::new(dx, h),
    ]
}

fn eval_flowchart_internal_storage(
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let (dx, dy) = (w / 6, h / 6);
    vec![
        rect_contour(0, 0, w, h, fill_hex, stroke),
        TessellatedContour {
            points: vec![PointTwip::new(dx, 0), PointTwip::new(dx, h)],
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: vec![PointTwip::new(0, dy), PointTwip::new(w, dy)],
            closed: false,
            fill_hex: None,
            stroke: stroke.clone(),
        },
    ]
}

fn eval_flowchart_multidocument(
    w: i32,
    h: i32,
    fill_hex: &Option<String>,
    stroke: &Option<(String, Twip, DashPatternBits)>,
) -> Vec<TessellatedContour> {
    let (dx, dy) = (w / 12, h / 12);
    let (bw, bh) = (w - dx * 2, h - dy * 2);
    let back = eval_flowchart_document(bw, bh)
        .into_iter()
        .map(|p| PointTwip::new(p.x.0 + dx * 2, p.y.0))
        .collect();
    let mid = eval_flowchart_document(bw, bh)
        .into_iter()
        .map(|p| PointTwip::new(p.x.0 + dx, p.y.0 + dy))
        .collect();
    let front = eval_flowchart_document(bw, bh)
        .into_iter()
        .map(|p| PointTwip::new(p.x.0, p.y.0 + dy * 2))
        .collect();
    vec![
        TessellatedContour {
            points: back,
            closed: true,
            fill_hex: fill_hex.clone(),
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: mid,
            closed: true,
            fill_hex: fill_hex.clone(),
            stroke: stroke.clone(),
        },
        TessellatedContour {
            points: front,
            closed: true,
            fill_hex: fill_hex.clone(),
            stroke: stroke.clone(),
        },
    ]
}

fn eval_pie_wedge(w: i32, h: i32) -> Vec<PointTwip> {
    let mut pts = vec![PointTwip::new(0, h)];
    append_arc_deg((0, h), (w, h), 270.0, 360.0, 18, &mut pts);
    pts
}
