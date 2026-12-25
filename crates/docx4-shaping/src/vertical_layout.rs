// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unicode `UAX #50` vertical text orientation (`U`/`R`/`Tu`/`Tr`), tate-chu-yoko
//! (horizontal-in-vertical) run detection and box metrics, upright/rotated segmentation,
//! and CJK vertical punctuation shift and rotation layout helpers.

use docx4_units::{HalfPt, Twip};

use crate::metric_twins::aptos_calibrated_advance_twip;
use crate::vertical_uax50::{vertical_presentation_substitute, VerticalOrientation};

/// Vertical writing mode variant defined by CSS Writing Modes / OOXML `textDirection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VerticalWritingMode {
    TbRl,
    TbLr,
    SidewaysRl,
    SidewaysLr,
}

/// Configuration policy governing automatic tate-chu-yoko (`text-combine-upright`) detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TateChuYokoPolicy {
    pub max_digits: usize,
    pub allow_short_ascii_upper: bool,
    pub max_upper_len: usize,
    pub allow_exclamation_question_pair: bool,
}

impl Default for TateChuYokoPolicy {
    fn default() -> Self {
        Self {
            max_digits: 2,
            allow_short_ascii_upper: true,
            max_upper_len: 2,
            allow_exclamation_question_pair: true,
        }
    }
}

/// Classification of a segmented vertical run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VerticalRunKind {
    Upright,
    Rotated90Cw,
    Rotated90Ccw,
    TateChuYoko,
}

/// Box metrics for a tate-chu-yoko horizontal-in-vertical cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TateChuYokoMetrics {
    pub natural_width_twip: Twip,
    pub fitted_width_twip: Twip,
    pub block_advance_twip: Twip,
    pub horizontal_scale_permille: u16,
    pub center_offset_x_twip: Twip,
}

/// A segmented run inside a vertical text column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerticalLayoutRun {
    pub byte_start: usize,
    pub byte_end: usize,
    pub kind: VerticalRunKind,
    pub text: String,
    pub tcy_metrics: Option<TateChuYokoMetrics>,
}

/// Punctuation shift and rotation adjustment computed for a vertical CJK glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerticalPunctuationAdjust {
    pub substitute_char: Option<char>,
    pub shift_x_twip: Twip,
    pub shift_y_twip: Twip,
    pub advance_compression_twip: Twip,
    pub rotation_deg: i16,
    pub hangs_margin: bool,
}

/// Positioned glyph output from vertical column layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerticalGlyphPlacement {
    pub logical_char: char,
    pub display_char: char,
    pub orientation: VerticalOrientation,
    pub run_kind: VerticalRunKind,
    pub x_offset_twip: Twip,
    pub y_offset_twip: Twip,
    pub vertical_advance_twip: Twip,
    pub rotation_deg: i16,
}

/// Complete vertical column layout output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerticalColumnLayout {
    pub mode: VerticalWritingMode,
    pub runs: Vec<VerticalLayoutRun>,
    pub placements: Vec<VerticalGlyphPlacement>,
    pub total_column_advance_twip: Twip,
}

/// Classifies a Unicode scalar value according to UAX #50 `Vertical_Orientation` (`U`/`R`/`Tu`/`Tr`).
pub fn classify_uax50_orientation(ch: char) -> VerticalOrientation {
    let cp = ch as u32;
    if is_uax50_transformed_upright(cp) {
        return VerticalOrientation::TransformedUpright;
    }
    if is_uax50_transformed_rotated(cp) {
        return VerticalOrientation::TransformedRotated;
    }
    if is_uax50_upright(cp) {
        return VerticalOrientation::Upright;
    }
    VerticalOrientation::Rotated
}

fn is_uax50_transformed_upright(cp: u32) -> bool {
    matches!(
        cp,
        0x3001 | 0x3002 | 0x3041 | 0x3043 | 0x3045 | 0x3047 | 0x3049 | 0x3063 | 0x3083
            | 0x3085 | 0x3087 | 0x308E | 0x3095 | 0x3096 | 0x30A1 | 0x30A3 | 0x30A5 | 0x30A7
            | 0x30A9 | 0x30C3 | 0x30E3 | 0x30E5 | 0x30E7 | 0x30EE | 0x30F5 | 0x30F6
            | 0x31F0..=0x31FF | 0x3300..=0x3357 | 0xFF01 | 0xFF0C | 0xFF0E | 0xFF1F
    )
}

fn is_uax50_transformed_rotated(cp: u32) -> bool {
    matches!(
        cp,
        0x2014 | 0x2015 | 0x2025 | 0x2026 | 0x3008..=0x3011 | 0x3014..=0x301F | 0x3030
            | 0x30A0 | 0x30FC | 0xFF08 | 0xFF09 | 0xFF0D | 0xFF1A | 0xFF1B | 0xFF1C..=0xFF1E
            | 0xFF3B | 0xFF3D | 0xFF3F | 0xFF5B..=0xFF60
    )
}

fn is_uax50_upright(cp: u32) -> bool {
    matches!(
        cp,
        0x00A7 | 0x00A9 | 0x00AE | 0x00B1 | 0x00BC..=0x00BE | 0x00D7 | 0x00F7
            | 0x1100..=0x11FF | 0x2100..=0x214F | 0x2150..=0x2189 | 0x2460..=0x24FF
            | 0x25A0..=0x27BF | 0x2E80..=0x303F | 0x3040..=0x30FF | 0x3100..=0x32FF
            | 0x3358..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19 | 0xFE30..=0xFE4F | 0xFF02..=0xFF07 | 0xFF10..=0xFF19
            | 0xFF21..=0xFF3A | 0xFF41..=0xFF5A | 0x1F000..=0x1FAFF | 0x20000..=0x2FA1F
    )
}

/// Computes box metrics for a tate-chu-yoko horizontal-in-vertical cluster at `size_hps`.
pub fn compute_tate_chu_yoko_metrics(
    text: &str,
    size_hps: HalfPt,
    bold: bool,
) -> TateChuYokoMetrics {
    let em_twip = size_hps.to_twip().0.max(20);
    let natural: i32 = text
        .chars()
        .map(|c| aptos_calibrated_advance_twip(c, size_hps, bold).0)
        .sum();
    let max_box = (em_twip * 110) / 100;
    let (fitted, scale) = if natural <= max_box || natural == 0 {
        (natural, 1000u16)
    } else {
        (
            max_box,
            ((max_box as i64 * 1000) / natural as i64).clamp(500, 1000) as u16,
        )
    };
    TateChuYokoMetrics {
        natural_width_twip: Twip(natural),
        fitted_width_twip: Twip(fitted),
        block_advance_twip: Twip(em_twip),
        horizontal_scale_permille: scale,
        center_offset_x_twip: Twip((em_twip - fitted) / 2),
    }
}

fn scan_isolated_ascii_run(
    chars: &[char],
    idx: usize,
    max_len: usize,
    pred: fn(&char) -> bool,
) -> Option<usize> {
    if max_len == 0 || !chars.get(idx).is_some_and(pred) {
        return None;
    }
    let mut len = 1usize;
    while idx + len < chars.len() && pred(&chars[idx + len]) {
        len += 1;
    }
    let prev_alnum = idx > 0 && chars[idx - 1].is_ascii_alphanumeric();
    let next_alnum = chars
        .get(idx + len)
        .is_some_and(|c| c.is_ascii_alphanumeric());
    (!prev_alnum && !next_alnum && len <= max_len).then_some(len)
}

/// Detects whether a slice of characters starting at `idx` qualifies as a tate-chu-yoko run.
pub fn detect_tate_chu_yoko_len(
    chars: &[char],
    idx: usize,
    policy: TateChuYokoPolicy,
) -> Option<usize> {
    if let Some(len) = scan_isolated_ascii_run(chars, idx, policy.max_digits, char::is_ascii_digit)
    {
        return Some(len);
    }
    if policy.allow_short_ascii_upper {
        if let Some(len) =
            scan_isolated_ascii_run(chars, idx, policy.max_upper_len, char::is_ascii_uppercase)
        {
            return Some(len);
        }
    }
    if policy.allow_exclamation_question_pair
        && chars.get(idx).is_some_and(|c| matches!(c, '!' | '?'))
        && chars.get(idx + 1).is_some_and(|c| matches!(c, '!' | '?'))
        && !chars.get(idx + 2).is_some_and(|c| matches!(c, '!' | '?'))
    {
        return Some(2);
    }
    None
}

/// Segments text into upright, rotated, and tate-chu-yoko runs for a vertical writing mode.
pub fn segment_vertical_runs(
    text: &str,
    mode: VerticalWritingMode,
    size_hps: HalfPt,
    bold: bool,
    policy: TateChuYokoPolicy,
) -> Vec<VerticalLayoutRun> {
    if text.is_empty() {
        return Vec::new();
    }
    let indexed: Vec<(usize, char)> = text.char_indices().collect();
    let chars: Vec<char> = indexed.iter().map(|x| x.1).collect();
    let mut runs = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if matches!(mode, VerticalWritingMode::TbRl | VerticalWritingMode::TbLr) {
            if let Some(tcy_len) = detect_tate_chu_yoko_len(&chars, i, policy) {
                let b0 = indexed[i].0;
                let b1 = indexed.get(i + tcy_len).map(|x| x.0).unwrap_or(text.len());
                let slice = &text[b0..b1];
                runs.push(VerticalLayoutRun {
                    byte_start: b0,
                    byte_end: b1,
                    kind: VerticalRunKind::TateChuYoko,
                    text: slice.to_string(),
                    tcy_metrics: Some(compute_tate_chu_yoko_metrics(slice, size_hps, bold)),
                });
                i += tcy_len;
                continue;
            }
        }
        let kind = run_kind_for_char(chars[i], mode);
        let b0 = indexed[i].0;
        let b1 = indexed.get(i + 1).map(|x| x.0).unwrap_or(text.len());
        append_or_merge_vertical_run(&mut runs, b0, b1, kind, &text[b0..b1]);
        i += 1;
    }
    runs
}

fn run_kind_for_char(ch: char, mode: VerticalWritingMode) -> VerticalRunKind {
    match mode {
        VerticalWritingMode::SidewaysRl => VerticalRunKind::Rotated90Cw,
        VerticalWritingMode::SidewaysLr => VerticalRunKind::Rotated90Ccw,
        VerticalWritingMode::TbRl | VerticalWritingMode::TbLr => {
            if classify_uax50_orientation(ch).draws_upright() {
                VerticalRunKind::Upright
            } else {
                VerticalRunKind::Rotated90Cw
            }
        }
    }
}

fn append_or_merge_vertical_run(
    runs: &mut Vec<VerticalLayoutRun>,
    byte_start: usize,
    byte_end: usize,
    kind: VerticalRunKind,
    slice: &str,
) {
    if let Some(last) = runs.last_mut() {
        if last.kind == kind && kind != VerticalRunKind::TateChuYoko && last.byte_end == byte_start
        {
            last.byte_end = byte_end;
            last.text.push_str(slice);
            return;
        }
    }
    runs.push(VerticalLayoutRun {
        byte_start,
        byte_end,
        kind,
        text: slice.to_string(),
        tcy_metrics: None,
    });
}

fn punct_adjust(
    sub: Option<char>,
    sx: i32,
    sy: i32,
    comp: i32,
    rot: i16,
    hangs: bool,
) -> VerticalPunctuationAdjust {
    VerticalPunctuationAdjust {
        substitute_char: sub,
        shift_x_twip: Twip(sx),
        shift_y_twip: Twip(sy),
        advance_compression_twip: Twip(comp),
        rotation_deg: rot,
        hangs_margin: hangs,
    }
}

/// Computes punctuation shift, vertical presentation substitution, and rotation for a character.
pub fn compute_vertical_punctuation_shift(
    ch: char,
    size_hps: HalfPt,
    mode: VerticalWritingMode,
) -> VerticalPunctuationAdjust {
    if mode == VerticalWritingMode::SidewaysRl {
        return punct_adjust(None, 0, 0, 0, 90, false);
    }
    if mode == VerticalWritingMode::SidewaysLr {
        return punct_adjust(None, 0, 0, 0, -90, false);
    }
    let em = size_hps.to_twip().0;
    let sub = vertical_presentation_substitute(ch);
    let rot_if_no_sub = if sub.is_some() { 0 } else { 90 };
    match ch {
        '、' | '。' | '，' | '．' => {
            punct_adjust(sub, (em * 55) / 100, -(em * 45) / 100, em / 2, 0, true)
        }
        '「' | '『' | '（' | '【' | '〔' | '《' | '〈' | '［' | '｛' => {
            punct_adjust(sub, 0, 0, em / 2, rot_if_no_sub, false)
        }
        '」' | '』' | '）' | '】' | '〕' | '》' | '〉' | '］' | '｝' => {
            punct_adjust(sub, 0, -(em / 4), em / 2, rot_if_no_sub, true)
        }
        'ー' | '—' | '…' | '‥' => punct_adjust(sub, 0, 0, 0, rot_if_no_sub, false),
        _ => {
            let rot = if classify_uax50_orientation(ch).draws_rotated_90_cw() && sub.is_none() {
                90
            } else {
                0
            };
            punct_adjust(sub, 0, 0, 0, rot, false)
        }
    }
}

/// Lays out a vertical text column with UAX #50 orientation, tate-chu-yoko, and punctuation shifts.
pub fn layout_vertical_column(
    text: &str,
    mode: VerticalWritingMode,
    size_hps: HalfPt,
    bold: bool,
    policy: TateChuYokoPolicy,
) -> VerticalColumnLayout {
    let runs = segment_vertical_runs(text, mode, size_hps, bold, policy);
    let em = size_hps.to_twip().0.max(20);
    let mut placements = Vec::with_capacity(text.chars().count());
    let mut total_advance = 0i32;

    for run in &runs {
        if run.kind == VerticalRunKind::TateChuYoko {
            total_advance += place_tate_chu_yoko_run(run, em, size_hps, bold, &mut placements);
        } else {
            total_advance +=
                place_standard_vertical_run(run, mode, em, size_hps, bold, &mut placements);
        }
    }
    VerticalColumnLayout {
        mode,
        runs,
        placements,
        total_column_advance_twip: Twip(total_advance),
    }
}

fn place_tate_chu_yoko_run(
    run: &VerticalLayoutRun,
    em: i32,
    size_hps: HalfPt,
    bold: bool,
    placements: &mut Vec<VerticalGlyphPlacement>,
) -> i32 {
    let tcy_adv = run
        .tcy_metrics
        .map(|m| m.block_advance_twip.0)
        .unwrap_or(em);
    let mut x_cursor = run
        .tcy_metrics
        .map(|m| m.center_offset_x_twip.0)
        .unwrap_or(0);
    let scale = run
        .tcy_metrics
        .map(|m| m.horizontal_scale_permille as i32)
        .unwrap_or(1000);
    for (idx, ch) in run.text.chars().enumerate() {
        let scaled_w = (aptos_calibrated_advance_twip(ch, size_hps, bold).0 * scale) / 1000;
        placements.push(VerticalGlyphPlacement {
            logical_char: ch,
            display_char: ch,
            orientation: VerticalOrientation::Upright,
            run_kind: VerticalRunKind::TateChuYoko,
            x_offset_twip: Twip(x_cursor),
            y_offset_twip: Twip(0),
            vertical_advance_twip: Twip(if idx == 0 { tcy_adv } else { 0 }),
            rotation_deg: 0,
        });
        x_cursor += scaled_w;
    }
    tcy_adv
}

fn place_standard_vertical_run(
    run: &VerticalLayoutRun,
    mode: VerticalWritingMode,
    em: i32,
    size_hps: HalfPt,
    bold: bool,
    placements: &mut Vec<VerticalGlyphPlacement>,
) -> i32 {
    let mut added = 0i32;
    for ch in run.text.chars() {
        let adj = compute_vertical_punctuation_shift(ch, size_hps, mode);
        let base_adv = if run.kind == VerticalRunKind::Upright {
            em
        } else {
            aptos_calibrated_advance_twip(ch, size_hps, bold).0
        };
        let adv = (base_adv - adj.advance_compression_twip.0).max(em / 2);
        added += adv;
        placements.push(VerticalGlyphPlacement {
            logical_char: ch,
            display_char: adj.substitute_char.unwrap_or(ch),
            orientation: classify_uax50_orientation(ch),
            run_kind: run.kind,
            x_offset_twip: adj.shift_x_twip,
            y_offset_twip: adj.shift_y_twip,
            vertical_advance_twip: Twip(adv),
            rotation_deg: adj.rotation_deg,
        });
    }
    added
}
