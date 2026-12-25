// SPDX-License-Identifier: MIT OR Apache-2.0
//! Metric-twin & per-script font fallback chain resolver, optical size scaling curves,
//! synthetic bold/oblique calibration, kerning pair engine, and mark-to-base / mark-to-mark
//! anchor attachment solver.

use docx4_units::{HalfPt, Twip};

use crate::metric_twins::{
    aptos_calibrated_advance_twip, strip_legacy_charset_suffix, FallbackListMemo,
};
use crate::script_data::{classify_char_script_and_slot, ScriptTag, WordFontSlot};

/// Regional CJK font preference used when resolving Han ideograph fallback chains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CjkLocale {
    KoKr,
    JaJp,
    ZhCn,
    ZhTw,
}

/// Configuration for per-script and slot-aware font fallback resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptFallbackConfig {
    pub ascii_family: String,
    pub hansi_family: String,
    pub east_asia_family: String,
    pub complex_script_family: String,
    pub cjk_locale: CjkLocale,
}

impl Default for ScriptFallbackConfig {
    fn default() -> Self {
        Self {
            ascii_family: "Aptos".to_string(),
            hansi_family: "Aptos".to_string(),
            east_asia_family: "Malgun Gothic".to_string(),
            complex_script_family: "Traditional Arabic".to_string(),
            cjk_locale: CjkLocale::KoKr,
        }
    }
}

/// Resolved ordered font fallback chain for a given script and OOXML font slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFallbackChain {
    pub script: ScriptTag,
    pub slot: WordFontSlot,
    pub primary_family: String,
    pub candidates: Vec<String>,
}

/// Optical size design tier computed from font point size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpticalSizeTier {
    Micro,
    Caption,
    Text,
    Subhead,
    Display,
}

/// Optical size calibration factors scaled to integer permille and Twip adjustments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpticalSizeMetrics {
    pub tier: OpticalSizeTier,
    pub size_hps: HalfPt,
    pub tracking_twip: Twip,
    pub advance_scale_permille: u16,
    pub x_height_boost_permille: u16,
    pub stroke_contrast_permille: u16,
}

/// Parameters controlling synthetic bold emboldening and synthetic oblique slanting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntheticStyleParams {
    pub synthetic_bold: bool,
    pub synthetic_oblique: bool,
    pub bold_strength_permille: u16,
    pub oblique_shear_permille: i16,
}

impl Default for SyntheticStyleParams {
    fn default() -> Self {
        Self {
            synthetic_bold: false,
            synthetic_oblique: false,
            bold_strength_permille: 45,
            oblique_shear_permille: 212,
        }
    }
}

/// Calibrated advance and slant metrics for a synthetically styled glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntheticGlyphMetrics {
    pub base_advance_twip: Twip,
    pub adjusted_advance_twip: Twip,
    pub bold_extra_twip: Twip,
    pub oblique_overhang_twip: Twip,
    pub shear_permille: i16,
}

/// Attachment position class for a combining mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkAnchorClass {
    Base,
    Above,
    Below,
    CenterOverlay,
    AboveRight,
}

/// 2D anchor coordinate in Twip relative to the base glyph origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AnchorPoint {
    pub x_twip: Twip,
    pub y_twip: Twip,
}

/// Glyph placement output from the mark-to-base and mark-to-mark anchor solver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionedMarkGlyph {
    pub ch: char,
    pub logical_index: usize,
    pub anchor_class: MarkAnchorClass,
    pub base_index: Option<usize>,
    pub stack_depth: u8,
    pub x_advance_twip: Twip,
    pub x_offset_twip: Twip,
    pub y_offset_twip: Twip,
}

/// Resolves the ordered fallback chain for a character's script and ECMA-376 font slot.
pub fn resolve_script_fallback_chain(
    ch: char,
    config: &ScriptFallbackConfig,
    memo: &mut FallbackListMemo,
) -> ResolvedFallbackChain {
    let (script, _, slot) = classify_char_script_and_slot(ch);
    resolve_fallback_for_script_and_slot(script, slot, config, memo)
}

/// Resolves an ordered, deduplicated font fallback chain for an explicit `ScriptTag` and `WordFontSlot`.
pub(crate) fn resolve_fallback_for_script_and_slot(
    script: ScriptTag,
    slot: WordFontSlot,
    config: &ScriptFallbackConfig,
    memo: &mut FallbackListMemo,
) -> ResolvedFallbackChain {
    let raw_primary = match slot {
        WordFontSlot::Ascii => config.ascii_family.as_str(),
        WordFontSlot::HAnsi => config.hansi_family.as_str(),
        WordFontSlot::EastAsia => config.east_asia_family.as_str(),
        WordFontSlot::ComplexScript => config.complex_script_family.as_str(),
    };
    let primary = strip_legacy_charset_suffix(raw_primary).to_string();
    let mut candidates = Vec::new();
    for cand in memo.resolve_candidates(&primary) {
        push_unique_family(&mut candidates, &cand);
    }
    for &script_fam in script_default_families(script, config.cjk_locale) {
        push_unique_family(&mut candidates, script_fam);
        for twin in memo.resolve_candidates(script_fam) {
            push_unique_family(&mut candidates, &twin);
        }
    }
    ResolvedFallbackChain {
        script,
        slot,
        primary_family: primary,
        candidates,
    }
}

fn push_unique_family(list: &mut Vec<String>, family: &str) {
    let clean = strip_legacy_charset_suffix(family);
    if !clean.is_empty()
        && !list
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(clean))
    {
        list.push(clean.to_string());
    }
}

fn script_default_families(script: ScriptTag, cjk_locale: CjkLocale) -> &'static [&'static str] {
    match script {
        ScriptTag::Common | ScriptTag::Latin => {
            &["Aptos", "Calibri", "Liberation Sans", "DejaVu Sans"]
        }
        ScriptTag::Greek => &["Aptos", "Liberation Sans", "Noto Sans"],
        ScriptTag::Cyrillic => &["Aptos", "Liberation Sans", "PT Sans", "Noto Sans"],
        ScriptTag::Hebrew => &["David", "Noto Serif Hebrew", "Noto Sans Hebrew"],
        ScriptTag::Arabic => &["Traditional Arabic", "Amiri", "Noto Naskh Arabic"],
        ScriptTag::Devanagari => &["Mangal", "Nirmala UI", "Noto Sans Devanagari"],
        ScriptTag::Indic => &["Nirmala UI", "Noto Sans Bengali", "Noto Sans Tamil"],
        ScriptTag::Thai => &["TH Sarabun New", "Cordia New", "Noto Sans Thai"],
        ScriptTag::Lao => &["DokChampa", "Noto Sans Lao"],
        ScriptTag::Hangul => &["Malgun Gothic", "Noto Sans CJK KR", "Apple SD Gothic Neo"],
        ScriptTag::Hiragana | ScriptTag::Katakana => {
            &["Yu Gothic", "MS Gothic", "Noto Sans CJK JP"]
        }
        ScriptTag::Han => match cjk_locale {
            CjkLocale::KoKr => &["Malgun Gothic", "Noto Sans CJK KR", "Batang"],
            CjkLocale::JaJp => &["Yu Gothic", "MS Mincho", "Noto Sans CJK JP"],
            CjkLocale::ZhCn => &["Microsoft YaHei", "SimSun", "Noto Sans CJK SC"],
            CjkLocale::ZhTw => &["Microsoft JhengHei", "PMingLiU", "Noto Sans CJK TC"],
        },
        ScriptTag::Math => &["Cambria Math", "STIX Two Math", "Latin Modern Math"],
        ScriptTag::Emoji => &["Segoe UI Emoji", "Apple Color Emoji", "Noto Color Emoji"],
    }
}

/// Computes optical size tracking, advance scaling, x-height boost, and contrast factors.
pub fn compute_optical_size_metrics(size_hps: HalfPt) -> OpticalSizeMetrics {
    let hps = size_hps.0.max(4);
    let em_twip = size_hps.to_twip().0.max(20);
    let (tier, track_pm, adv_scale, x_boost, contrast) = if hps <= 12 {
        (OpticalSizeTier::Micro, 32i32, 1055u16, 1080u16, 860u16)
    } else if hps <= 18 {
        (OpticalSizeTier::Caption, 14i32, 1025u16, 1040u16, 930u16)
    } else if hps <= 28 {
        (OpticalSizeTier::Text, 0i32, 1000u16, 1000u16, 1000u16)
    } else if hps <= 48 {
        (OpticalSizeTier::Subhead, -10i32, 988u16, 975u16, 1080u16)
    } else {
        (OpticalSizeTier::Display, -22i32, 972u16, 945u16, 1180u16)
    };
    OpticalSizeMetrics {
        tier,
        size_hps,
        tracking_twip: Twip((em_twip * track_pm) / 1000),
        advance_scale_permille: adv_scale,
        x_height_boost_permille: x_boost,
        stroke_contrast_permille: contrast,
    }
}

/// Computes synthetic bold advance inflation and synthetic oblique overhang metrics.
pub fn compute_synthetic_style_metrics(
    ch: char,
    size_hps: HalfPt,
    params: SyntheticStyleParams,
) -> SyntheticGlyphMetrics {
    let base_adv = aptos_calibrated_advance_twip(ch, size_hps, false);
    let em_twip = size_hps.to_twip().0.max(20);
    let bold_extra = if params.synthetic_bold {
        let strength = params.bold_strength_permille.min(180) as i32;
        let scaled = if (ch as u32) >= 0x2E80 {
            (em_twip * strength) / 2000
        } else {
            (base_adv.0 * strength + 500) / 1000
        };
        scaled.max(1)
    } else {
        0
    };
    let (oblique_overhang, shear) = if params.synthetic_oblique {
        let clamped = params.oblique_shear_permille.clamp(-400, 400);
        let cap_h = (em_twip * 72) / 100;
        (
            ((cap_h as i64 * clamped.abs() as i64) / 1000) as i32,
            clamped,
        )
    } else {
        (0, 0)
    };
    SyntheticGlyphMetrics {
        base_advance_twip: base_adv,
        adjusted_advance_twip: Twip(base_adv.0 + bold_extra),
        bold_extra_twip: Twip(bold_extra),
        oblique_overhang_twip: Twip(oblique_overhang),
        shear_permille: shear,
    }
}

/// Returns built-in kerning adjustment in 2048-UPEM font design units (negative = tighter).
pub fn kerning_pair_units(left: char, right: char) -> i16 {
    match (left, right) {
        ('A', 'V') | ('V', 'A') | ('A', 'W') | ('W', 'A') => -120,
        ('A', 'T') | ('T', 'A') | ('A', 'Y') | ('Y', 'A') => -110,
        ('A', 'v') | ('A', 'w') | ('A', 'y') => -72,
        ('F', 'A') | ('P', 'A') => -96,
        ('F', '.') | ('F', ',') | ('P', '.') | ('P', ',') => -135,
        ('L', 'T') | ('L', 'V') | ('L', 'W') | ('L', 'Y') => -115,
        ('L', '\'') | ('L', '"') | ('L', '\u{201D}') => -105,
        ('T', 'o') | ('T', 'e') | ('T', 'a') | ('T', 'r') | ('T', 'u') | ('T', 'y') => -92,
        ('T', '.') | ('T', ',') | ('T', ':') | ('T', ';') => -128,
        ('V', 'a') | ('V', 'e') | ('V', 'o') | ('V', 'u') => -98,
        ('V', '.') | ('V', ',') | ('V', ':') => -140,
        ('W', 'a') | ('W', 'e') | ('W', 'o') | ('W', 'u') => -82,
        ('W', '.') | ('W', ',') => -118,
        ('Y', 'a') | ('Y', 'e') | ('Y', 'o') | ('Y', 'u') => -112,
        ('Y', '.') | ('Y', ',') | ('Y', ':') => -145,
        ('f', '"') | ('f', '\'') | ('f', ')') | ('f', ']') => 42,
        ('r', '.') | ('r', ',') => -84,
        ('v', '.') | ('v', ',') | ('w', '.') | ('w', ',') | ('y', '.') | ('y', ',') => -90,
        ('"', 'A') | ('\u{201C}', 'A') | ('\'', 'A') => -88,
        ('(', 'A') | ('(', 'J') => -40,
        ('А', 'Т') | ('Т', 'А') | ('А', 'У') | ('У', 'А') => -104,
        ('Α', 'Τ') | ('Τ', 'Α') | ('Α', 'Υ') | ('Υ', 'Α') => -104,
        _ => 0,
    }
}

/// Scales a kerning pair adjustment from 2048-UPEM units into Twip at `size_hps`.
pub fn kerning_pair_twip(left: char, right: char, size_hps: HalfPt) -> Twip {
    let units = kerning_pair_units(left, right) as i64;
    if units == 0 {
        return Twip(0);
    }
    let em_tw = size_hps.to_twip().0 as i64;
    let bias = if units >= 0 { 1024 } else { -1024 };
    Twip(((units * em_tw + bias) / 2048) as i32)
}

/// Applies pairwise kerning adjustments to an advance slice matching `chars`.
pub fn apply_kerning_adjustments(chars: &[char], advances: &mut [Twip], size_hps: HalfPt) -> Twip {
    let count = chars.len().min(advances.len());
    if count < 2 {
        return Twip(0);
    }
    let mut total_delta = 0i32;
    for i in 0..(count - 1) {
        let kern = kerning_pair_twip(chars[i], chars[i + 1], size_hps).0;
        if kern != 0 {
            let updated = (advances[i].0 + kern).max(0);
            total_delta += updated - advances[i].0;
            advances[i] = Twip(updated);
        }
    }
    Twip(total_delta)
}

/// Classifies a Unicode scalar value into a mark anchor attachment zone.
pub fn classify_mark_anchor(ch: char) -> MarkAnchorClass {
    match ch as u32 {
        0x0300..=0x0314
        | 0x033D..=0x0344
        | 0x0346
        | 0x034A..=0x034C
        | 0x0350..=0x0352
        | 0x064B..=0x064F
        | 0x0651..=0x0654
        | 0x0670
        | 0x0591..=0x05AF
        | 0x0E31
        | 0x0E34..=0x0E37
        | 0x0E47..=0x0E4E => MarkAnchorClass::Above,
        0x0316..=0x031A
        | 0x031C..=0x0333
        | 0x0339..=0x033C
        | 0x0345
        | 0x0347..=0x0349
        | 0x034D..=0x034E
        | 0x0353..=0x0356
        | 0x0650
        | 0x0655..=0x0656
        | 0x05B0..=0x05BD
        | 0x0E38..=0x0E3A => MarkAnchorClass::Below,
        0x0334..=0x0338 => MarkAnchorClass::CenterOverlay,
        0x0315 | 0x031B => MarkAnchorClass::AboveRight,
        _ => MarkAnchorClass::Base,
    }
}

/// Computes base glyph anchor point in Twip for a given mark zone.
pub(crate) fn base_glyph_anchor(
    ch: char,
    base_advance: Twip,
    size_hps: HalfPt,
    zone: MarkAnchorClass,
) -> AnchorPoint {
    let em = size_hps.to_twip().0.max(20);
    let mid_x = base_advance.0 / 2;
    let is_tall = ch.is_ascii_uppercase() || matches!(ch, 'b' | 'd' | 'f' | 'h' | 'k' | 'l' | 't');
    let has_descender = matches!(ch, 'g' | 'j' | 'p' | 'q' | 'y');
    let top_y = if is_tall {
        (em * 74) / 100
    } else {
        (em * 54) / 100
    };
    let bottom_y = if has_descender {
        -(em * 26) / 100
    } else {
        -(em * 6) / 100
    };
    match zone {
        MarkAnchorClass::Above => AnchorPoint {
            x_twip: Twip(mid_x),
            y_twip: Twip(top_y),
        },
        MarkAnchorClass::Below => AnchorPoint {
            x_twip: Twip(mid_x),
            y_twip: Twip(bottom_y),
        },
        MarkAnchorClass::CenterOverlay => AnchorPoint {
            x_twip: Twip(mid_x),
            y_twip: Twip((em * 32) / 100),
        },
        MarkAnchorClass::AboveRight => AnchorPoint {
            x_twip: Twip((base_advance.0 * 82) / 100),
            y_twip: Twip(top_y),
        },
        MarkAnchorClass::Base => AnchorPoint::default(),
    }
}

struct MarkStackState {
    base: Option<(usize, char, Twip)>,
    above_stack: u8,
    below_stack: u8,
    stack_step: i32,
}

impl MarkStackState {
    fn reset_base(&mut self, idx: usize, ch: char, adv: Twip) {
        self.base = Some((idx, ch, adv));
        self.above_stack = 0;
        self.below_stack = 0;
    }

    fn attach(
        &mut self,
        ch: char,
        idx: usize,
        zone: MarkAnchorClass,
        size_hps: HalfPt,
    ) -> PositionedMarkGlyph {
        let Some((base_idx, base_ch, base_adv)) = self.base else {
            return PositionedMarkGlyph {
                ch,
                logical_index: idx,
                anchor_class: zone,
                base_index: None,
                stack_depth: 0,
                x_advance_twip: Twip(0),
                x_offset_twip: Twip(0),
                y_offset_twip: Twip(0),
            };
        };
        let anchor = base_glyph_anchor(base_ch, base_adv, size_hps, zone);
        let (depth, y_shift) = match zone {
            MarkAnchorClass::Above | MarkAnchorClass::AboveRight => {
                let d = self.above_stack;
                self.above_stack = self.above_stack.saturating_add(1);
                (d, (d as i32) * self.stack_step)
            }
            MarkAnchorClass::Below => {
                let d = self.below_stack;
                self.below_stack = self.below_stack.saturating_add(1);
                (d, -((d as i32) * self.stack_step))
            }
            MarkAnchorClass::CenterOverlay | MarkAnchorClass::Base => (0, 0),
        };
        PositionedMarkGlyph {
            ch,
            logical_index: idx,
            anchor_class: zone,
            base_index: Some(base_idx),
            stack_depth: depth,
            x_advance_twip: Twip(0),
            x_offset_twip: Twip(anchor.x_twip.0 - base_adv.0),
            y_offset_twip: Twip(anchor.y_twip.0 + y_shift),
        }
    }
}

/// Solves mark-to-base (`mark`) and mark-to-mark (`mkmk`) anchor positions for a sequence.
pub fn solve_mark_attachments(
    text: &str,
    size_hps: HalfPt,
    bold: bool,
) -> Vec<PositionedMarkGlyph> {
    let em = size_hps.to_twip().0.max(20);
    let mut state = MarkStackState {
        base: None,
        above_stack: 0,
        below_stack: 0,
        stack_step: (em * 22) / 100,
    };
    let mut out = Vec::with_capacity(text.chars().count());
    for (idx, ch) in text.chars().enumerate() {
        let zone = classify_mark_anchor(ch);
        if zone == MarkAnchorClass::Base {
            let adv = aptos_calibrated_advance_twip(ch, size_hps, bold);
            state.reset_base(idx, ch, adv);
            out.push(PositionedMarkGlyph {
                ch,
                logical_index: idx,
                anchor_class: zone,
                base_index: None,
                stack_depth: 0,
                x_advance_twip: adv,
                x_offset_twip: Twip(0),
                y_offset_twip: Twip(0),
            });
        } else {
            out.push(state.attach(ch, idx, zone, size_hps));
        }
    }
    out
}
