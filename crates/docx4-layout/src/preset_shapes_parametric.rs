// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, PartialEq)]
pub struct ParametricShapeGeometry {
    pub name: String,
    pub polygons: Vec<Vec<(f32, f32)>>,
    pub text_rect: (f32, f32, f32, f32),
}

pub(crate) fn evaluate_preset_shape_geometry(
    preset_name: &str,
    w: f32,
    h: f32,
    adjustments_100k: &[i32],
) -> ParametricShapeGeometry {
    let adj0 = adjustments_100k
        .first()
        .copied()
        .unwrap_or(16_667)
        .clamp(0, 50_000) as f32
        / 100_000.0;
    let min_side = w.min(h).max(1.0);
    let r = min_side * adj0;

    let poly = match preset_name {
        "roundRect" | "flowChartAlternateProcess" => {
            let mut pts = Vec::with_capacity(16);
            let steps = 4usize;
            for i in 0..=steps {
                let t = (i as f32 / steps as f32) * std::f32::consts::FRAC_PI_2;
                pts.push((w - r + r * t.sin(), r - r * t.cos()));
            }
            for i in 0..=steps {
                let t = (i as f32 / steps as f32) * std::f32::consts::FRAC_PI_2;
                pts.push((w - r + r * t.cos(), h - r + r * t.sin()));
            }
            for i in 0..=steps {
                let t = (i as f32 / steps as f32) * std::f32::consts::FRAC_PI_2;
                pts.push((r - r * t.sin(), h - r + r * t.cos()));
            }
            for i in 0..=steps {
                let t = (i as f32 / steps as f32) * std::f32::consts::FRAC_PI_2;
                pts.push((r - r * t.cos(), r - r * t.sin()));
            }
            pts
        }
        "snip1Rect" => vec![(0.0, 0.0), (w - r, 0.0), (w, r), (w, h), (0.0, h)],
        "snip2SameRect" => vec![(r, 0.0), (w - r, 0.0), (w, r), (w, h), (0.0, h), (0.0, r)],
        "diamond" | "flowChartDecision" => {
            vec![(w * 0.5, 0.0), (w, h * 0.5), (w * 0.5, h), (0.0, h * 0.5)]
        }
        "triangle" | "isoscelesTriangle" => vec![(w * 0.5, 0.0), (w, h), (0.0, h)],
        "rtTriangle" => vec![(0.0, 0.0), (w, h), (0.0, h)],
        "parallelogram" => vec![(r, 0.0), (w, 0.0), (w - r, h), (0.0, h)],
        "trapezoid" => vec![(r, 0.0), (w - r, 0.0), (w, h), (0.0, h)],
        "hexagon" => vec![
            (r, 0.0),
            (w - r, 0.0),
            (w, h * 0.5),
            (w - r, h),
            (r, h),
            (0.0, h * 0.5),
        ],
        "octagon" => vec![
            (r, 0.0),
            (w - r, 0.0),
            (w, r),
            (w, h - r),
            (w - r, h),
            (r, h),
            (0.0, h - r),
            (0.0, r),
        ],
        "rightArrow" => {
            let head_w = (min_side * 0.5).min(w * 0.6);
            let shaft_y0 = h * 0.25;
            let shaft_y1 = h * 0.75;
            vec![
                (0.0, shaft_y0),
                (w - head_w, shaft_y0),
                (w - head_w, 0.0),
                (w, h * 0.5),
                (w - head_w, h),
                (w - head_w, shaft_y1),
                (0.0, shaft_y1),
            ]
        }
        "leftArrow" => {
            let head_w = (min_side * 0.5).min(w * 0.6);
            vec![
                (0.0, h * 0.5),
                (head_w, 0.0),
                (head_w, h * 0.25),
                (w, h * 0.25),
                (w, h * 0.75),
                (head_w, h * 0.75),
                (head_w, h),
            ]
        }
        "ellipse" | "oval" => {
            let mut pts = Vec::with_capacity(24);
            for i in 0..24 {
                let th = (i as f32 / 24.0) * std::f32::consts::TAU;
                pts.push((w * 0.5 + w * 0.5 * th.cos(), h * 0.5 + h * 0.5 * th.sin()));
            }
            pts
        }
        _ => vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)],
    };

    let inset = r * 0.35;
    ParametricShapeGeometry {
        name: preset_name.to_string(),
        polygons: vec![poly],
        text_rect: (
            inset,
            inset,
            (w - 2.0 * inset).max(1.0),
            (h - 2.0 * inset).max(1.0),
        ),
    }
}
