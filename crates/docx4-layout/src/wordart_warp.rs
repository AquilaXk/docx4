// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::{AabbTwip, PointTwip};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordArtWarpPreset {
    TextNoShape,
    TextPlain,
    TextStop,
    TextTriangle,
    TextTriangleInverted,
    TextChevron,
    TextChevronInverted,
    TextRingInside,
    TextRingOutside,
    TextArchUp,
    TextArchDown,
    TextCircle,
    TextButton,
    TextArchUpPour,
    TextArchDownPour,
    TextCirclePour,
    TextButtonPour,
    TextCurveUp,
    TextCurveDown,
    TextCanUp,
    TextCanDown,
    TextWave1,
    TextWave2,
    TextDoubleWave1,
    TextWave4,
    TextInflate,
    TextDeflate,
    TextInflateBottom,
    TextDeflateBottom,
    TextInflateTop,
    TextDeflateTop,
    TextDeflateInflate,
    TextDeflateInflateDeflate,
    TextFadeRight,
    TextFadeLeft,
    TextFadeUp,
    TextFadeDown,
    TextSlantUp,
    TextSlantDown,
    TextCascadeUp,
    TextCascadeDown,
}

impl WordArtWarpPreset {
    pub fn from_ooxml(raw: &str) -> Self {
        match raw.trim() {
            "textNoShape" => Self::TextNoShape,
            "textStop" => Self::TextStop,
            "textTriangle" => Self::TextTriangle,
            "textTriangleInverted" => Self::TextTriangleInverted,
            "textChevron" => Self::TextChevron,
            "textChevronInverted" => Self::TextChevronInverted,
            "textRingInside" => Self::TextRingInside,
            "textRingOutside" => Self::TextRingOutside,
            "textArchUp" => Self::TextArchUp,
            "textArchDown" => Self::TextArchDown,
            "textCircle" => Self::TextCircle,
            "textButton" => Self::TextButton,
            "textArchUpPour" => Self::TextArchUpPour,
            "textArchDownPour" => Self::TextArchDownPour,
            "textCirclePour" => Self::TextCirclePour,
            "textButtonPour" => Self::TextButtonPour,
            "textCurveUp" => Self::TextCurveUp,
            "textCurveDown" => Self::TextCurveDown,
            "textCanUp" => Self::TextCanUp,
            "textCanDown" => Self::TextCanDown,
            "textWave1" => Self::TextWave1,
            "textWave2" => Self::TextWave2,
            "textDoubleWave1" => Self::TextDoubleWave1,
            "textWave4" => Self::TextWave4,
            "textInflate" => Self::TextInflate,
            "textDeflate" => Self::TextDeflate,
            "textInflateBottom" => Self::TextInflateBottom,
            "textDeflateBottom" => Self::TextDeflateBottom,
            "textInflateTop" => Self::TextInflateTop,
            "textDeflateTop" => Self::TextDeflateTop,
            "textDeflateInflate" => Self::TextDeflateInflate,
            "textDeflateInflateDeflate" => Self::TextDeflateInflateDeflate,
            "textFadeRight" => Self::TextFadeRight,
            "textFadeLeft" => Self::TextFadeLeft,
            "textFadeUp" => Self::TextFadeUp,
            "textFadeDown" => Self::TextFadeDown,
            "textSlantUp" => Self::TextSlantUp,
            "textSlantDown" => Self::TextSlantDown,
            "textCascadeUp" => Self::TextCascadeUp,
            "textCascadeDown" => Self::TextCascadeDown,
            _ => Self::TextPlain,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WarpedSample {
    pub pos: PointTwip,
    pub tangent_radians: f64,
    pub vertical_scale: f64,
}

pub fn evaluate_wordart_warp(
    preset: WordArtWarpPreset,
    bounds: AabbTwip,
    u_norm: f64,
    v_norm: f64,
    adj_ratio: f64,
) -> WarpedSample {
    let u = u_norm.clamp(0.0, 1.0);
    let v = v_norm.clamp(0.0, 1.0);
    let amp = adj_ratio.clamp(0.05, 0.95);
    let w = (bounds.max_x.0 - bounds.min_x.0).max(1) as f64;
    let h = (bounds.max_y.0 - bounds.min_y.0).max(1) as f64;

    if matches!(
        preset,
        WordArtWarpPreset::TextArchUp
            | WordArtWarpPreset::TextArchUpPour
            | WordArtWarpPreset::TextArchDown
            | WordArtWarpPreset::TextArchDownPour
            | WordArtWarpPreset::TextCircle
            | WordArtWarpPreset::TextCirclePour
    ) {
        let cx = (bounds.min_x.0 as f64) + w * 0.5;
        let cy = (bounds.min_y.0 as f64) + h * 0.5;
        let (theta_start, theta_end) = match preset {
            WordArtWarpPreset::TextArchUp | WordArtWarpPreset::TextArchUpPour => (-PI, 0.0),
            WordArtWarpPreset::TextArchDown | WordArtWarpPreset::TextArchDownPour => (PI, 0.0),
            _ => (-PI, PI),
        };
        let theta = theta_start + (theta_end - theta_start) * u;
        let rx_outer = w * 0.5;
        let ry_outer = h * 0.5;
        let band = 0.35 * amp.max(0.25);
        let r_factor = 1.0 - band * v;
        let px = cx + rx_outer * r_factor * theta.cos();
        let py = cy + ry_outer * r_factor * theta.sin();
        let dx = -rx_outer * theta.sin() * (theta_end - theta_start);
        let dy = ry_outer * theta.cos() * (theta_end - theta_start);
        return WarpedSample {
            pos: PointTwip::new(px.round() as i32, py.round() as i32),
            tangent_radians: dy.atan2(dx),
            vertical_scale: band.max(0.2),
        };
    }

    let (top_y, bot_y) = envelope_top_bottom(preset, u, amp);
    let du = 0.002;
    let u2 = (u + du).min(1.0);
    let u1 = (u - du).max(0.0);
    let (t1, b1) = envelope_top_bottom(preset, u1, amp);
    let (t2, b2) = envelope_top_bottom(preset, u2, amp);
    let mid1 = t1 + (b1 - t1) * v;
    let mid2 = t2 + (b2 - t2) * v;
    let slope_y = ((mid2 - mid1) * h) / (((u2 - u1).max(1e-6)) * w);

    let y_frac = top_y + (bot_y - top_y) * v;
    let px = (bounds.min_x.0 as f64) + u * w;
    let py = (bounds.min_y.0 as f64) + y_frac * h;
    WarpedSample {
        pos: PointTwip::new(px.round() as i32, py.round() as i32),
        tangent_radians: slope_y.atan(),
        vertical_scale: (bot_y - top_y).abs().max(0.1),
    }
}

fn envelope_top_bottom(preset: WordArtWarpPreset, u: f64, amp: f64) -> (f64, f64) {
    let tent = 1.0 - (2.0 * u - 1.0).abs();
    let arch = (PI * u).sin();
    match preset {
        WordArtWarpPreset::TextNoShape | WordArtWarpPreset::TextPlain => (0.0, 1.0),
        WordArtWarpPreset::TextStop => {
            let corner = (u.min(1.0 - u) / 0.25).min(1.0);
            let inset = 0.30 * (1.0 - corner);
            (inset, 1.0 - inset)
        }
        WordArtWarpPreset::TextTriangle => ((1.0 - tent) * 0.75 * amp, 1.0),
        WordArtWarpPreset::TextTriangleInverted => (0.0, 1.0 - (1.0 - tent) * 0.75 * amp),
        WordArtWarpPreset::TextChevron => {
            let shift = (1.0 - tent) * 0.35 * amp;
            (shift, 0.65 + shift)
        }
        WordArtWarpPreset::TextChevronInverted => {
            let shift = tent * 0.35 * amp;
            (shift, 0.65 + shift)
        }
        WordArtWarpPreset::TextRingInside | WordArtWarpPreset::TextCanDown => {
            let dip = arch * 0.25 * amp;
            (dip, 0.75 + dip)
        }
        WordArtWarpPreset::TextRingOutside
        | WordArtWarpPreset::TextCanUp
        | WordArtWarpPreset::TextButton
        | WordArtWarpPreset::TextButtonPour => {
            let lift = (1.0 - arch) * 0.25 * amp;
            (lift, 0.75 + lift)
        }
        WordArtWarpPreset::TextCurveUp => ((1.0 - u * u) * 0.45 * amp, 1.0),
        WordArtWarpPreset::TextCurveDown => (0.0, 1.0 - (1.0 - (1.0 - u) * (1.0 - u)) * 0.45 * amp),
        WordArtWarpPreset::TextWave1 => {
            let wv = (2.0 * PI * u).sin() * 0.14 * amp;
            (0.15 + wv, 0.85 + wv)
        }
        WordArtWarpPreset::TextWave2 => {
            let wv = -(2.0 * PI * u).sin() * 0.14 * amp;
            (0.15 + wv, 0.85 + wv)
        }
        WordArtWarpPreset::TextDoubleWave1 | WordArtWarpPreset::TextWave4 => {
            let wv = (4.0 * PI * u).sin() * 0.10 * amp;
            (0.15 + wv, 0.85 + wv)
        }
        WordArtWarpPreset::TextInflate => {
            let d = (1.0 - arch) * 0.28 * amp;
            (d, 1.0 - d)
        }
        WordArtWarpPreset::TextDeflate => {
            let d = arch * 0.28 * amp;
            (d, 1.0 - d)
        }
        WordArtWarpPreset::TextInflateBottom => (0.0, 0.65 + arch * 0.35 * amp),
        WordArtWarpPreset::TextDeflateBottom => (0.0, 1.0 - arch * 0.35 * amp),
        WordArtWarpPreset::TextInflateTop => ((1.0 - arch) * 0.35 * amp, 1.0),
        WordArtWarpPreset::TextDeflateTop => (arch * 0.35 * amp, 1.0),
        WordArtWarpPreset::TextDeflateInflate => {
            let d = (2.0 * PI * u).cos() * 0.18 * amp;
            (0.20 + d, 0.80 - d)
        }
        WordArtWarpPreset::TextDeflateInflateDeflate => {
            let d = (3.0 * PI * u).sin() * 0.16 * amp;
            (0.20 + d, 0.80 - d)
        }
        WordArtWarpPreset::TextFadeRight => {
            let d = u * 0.32 * amp;
            (d, 1.0 - d)
        }
        WordArtWarpPreset::TextFadeLeft => {
            let d = (1.0 - u) * 0.32 * amp;
            (d, 1.0 - d)
        }
        WordArtWarpPreset::TextFadeUp => (0.25 * amp * (1.0 - tent), 1.0),
        WordArtWarpPreset::TextFadeDown => (0.0, 1.0 - 0.25 * amp * (1.0 - tent)),
        WordArtWarpPreset::TextSlantUp => {
            let s = (1.0 - u) * 0.35 * amp;
            (s, 0.65 + s)
        }
        WordArtWarpPreset::TextSlantDown => {
            let s = u * 0.35 * amp;
            (s, 0.65 + s)
        }
        WordArtWarpPreset::TextCascadeUp => ((1.0 - u) * 0.45 * amp, 0.65 + (1.0 - u) * 0.20 * amp),
        WordArtWarpPreset::TextCascadeDown => (u * 0.20 * amp, 0.55 + u * 0.45 * amp),
        _ => (0.0, 1.0),
    }
}
