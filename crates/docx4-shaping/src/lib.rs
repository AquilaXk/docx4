// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust spec-compliant Unicode & OpenType shaping pipeline (`docx4-shaping`, `#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

pub mod arabic_data;
pub mod arabic_join;
pub mod bidi_data;
pub mod bidi_full;
pub mod bidi_uax9;
pub mod complex_clusters;
pub mod font_fallback;
pub mod indic_complex;
pub mod indic_sea;
pub mod metric_twins;
pub mod script_data;
pub mod segmentation;
pub mod semitic_join;
pub mod vertical_layout;
pub mod vertical_uax50;

use docx4_ttf::TrueTypeFont;
use docx4_units::{HalfPt, Twip};

use crate::arabic_join::shape_arabic_logical_run;
use crate::bidi_uax9::{resolve_paragraph_bidi, ParagraphDirection};
use crate::metric_twins::{aptos_calibrated_advance_twip, remap_symbol_or_wingdings_char};
use crate::script_data::{classify_char_script_and_slot, EastAsianWidth, ScriptTag, WordFontSlot};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemizedTextRun {
    pub byte_start: usize,
    pub byte_end: usize,
    pub script: ScriptTag,
    pub font_slot: WordFontSlot,
    pub bidi_level: u8,
    pub is_rtl: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedGlyphCluster {
    pub ch: char,
    pub glyph_id: u16,
    pub x_advance_twip: Twip,
    pub x_offset_twip: Twip,
    pub y_offset_twip: Twip,
    pub bidi_level: u8,
    pub font_slot: WordFontSlot,
    pub script: ScriptTag,
    pub east_asian_width: EastAsianWidth,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedParagraphLine {
    pub base_bidi_level: u8,
    pub visual_text: String,
    pub clusters: Vec<ShapedGlyphCluster>,
    pub total_advance_twip: Twip,
}

pub fn itemize_paragraph_runs(text: &str, dir: ParagraphDirection) -> Vec<ItemizedTextRun> {
    if text.is_empty() {
        return Vec::new();
    }
    let bidi = resolve_paragraph_bidi(text, dir);
    let mut byte_offsets = Vec::with_capacity(bidi.chars.len() + 1);
    let mut cur_b = 0usize;
    for &ch in &bidi.chars {
        byte_offsets.push(cur_b);
        cur_b += ch.len_utf8();
    }
    byte_offsets.push(cur_b);

    let mut runs: Vec<ItemizedTextRun> = Vec::new();
    let mut start_idx = 0usize;
    let (mut cur_sc, _, mut cur_slot) = classify_char_script_and_slot(bidi.chars[0]);
    let mut cur_lvl = bidi.levels[0];

    for idx in 1..bidi.chars.len() {
        let ch = bidi.chars[idx];
        let (sc, _, slot) = classify_char_script_and_slot(ch);
        let eff_sc = if sc == ScriptTag::Common && cur_sc != ScriptTag::Common {
            cur_sc
        } else {
            sc
        };
        let lvl = bidi.levels[idx];
        if eff_sc != cur_sc || slot != cur_slot || lvl != cur_lvl {
            let b0 = byte_offsets[start_idx];
            let b1 = byte_offsets[idx];
            runs.push(ItemizedTextRun {
                byte_start: b0,
                byte_end: b1,
                script: cur_sc,
                font_slot: cur_slot,
                bidi_level: cur_lvl,
                is_rtl: (cur_lvl & 1) == 1,
                text: text[b0..b1].to_string(),
            });
            start_idx = idx;
            cur_sc = eff_sc;
            cur_slot = slot;
            cur_lvl = lvl;
        }
    }

    let b0 = byte_offsets[start_idx];
    let b1 = byte_offsets[bidi.chars.len()];
    runs.push(ItemizedTextRun {
        byte_start: b0,
        byte_end: b1,
        script: cur_sc,
        font_slot: cur_slot,
        bidi_level: cur_lvl,
        is_rtl: (cur_lvl & 1) == 1,
        text: text[b0..b1].to_string(),
    });
    runs
}

pub fn shape_line_visual(
    text: &str,
    font_family: &str,
    size_hps: HalfPt,
    bold: bool,
    dir: ParagraphDirection,
    ttf_opt: Option<&TrueTypeFont>,
) -> ShapedParagraphLine {
    if text.is_empty() {
        return ShapedParagraphLine {
            base_bidi_level: 0,
            visual_text: String::new(),
            clusters: Vec::new(),
            total_advance_twip: Twip(0),
        };
    }

    let pre_arabic = if text.chars().any(|c| {
        let cp = c as u32;
        (0x0600..=0x06FF).contains(&cp) || (0x0750..=0x08FF).contains(&cp)
    }) {
        shape_arabic_logical_run(text)
            .into_iter()
            .map(|s| s.shaped_char)
            .collect::<String>()
    } else {
        text.to_string()
    };

    let bidi = resolve_paragraph_bidi(&pre_arabic, dir);
    let (_, visual_indices, visual_text) = bidi.reorder_line(0..bidi.chars.len());
    let visual_chars: Vec<char> = visual_text
        .chars()
        .map(|c| remap_symbol_or_wingdings_char(font_family, c))
        .collect();

    let is_aptos = font_family.starts_with("Aptos") || font_family.eq_ignore_ascii_case("aptos");

    if let Some(ttf) = ttf_opt {
        let upem = ttf.units_per_em.max(16) as i64;
        let size_tw = size_hps.to_twip().0 as i64;
        let scale_twip = |units: i32| Twip((((units as i64) * size_tw + upem / 2) / upem) as i32);

        let raw_gids: Vec<u16> = visual_chars.iter().map(|&c| ttf.glyph_id(c)).collect();
        let gsub_gids = if let Some(gsub) = ttf.parse_gsub() {
            gsub.apply(&raw_gids, &[*b"ccmp", *b"liga", *b"clig", *b"calt"])
        } else {
            raw_gids.clone()
        };
        let pos_adj = if let Some(gpos) = ttf.parse_gpos() {
            gpos.apply(&gsub_gids, &[*b"kern", *b"mark", *b"mkmk"])
        } else {
            vec![docx4_ttf::gpos::GlyphPosAdjust::default(); gsub_gids.len()]
        };

        let mut clusters = Vec::with_capacity(gsub_gids.len());
        let mut total_tw: i32 = 0;

        for (i, &gid) in gsub_gids.iter().enumerate() {
            let ch = visual_chars.get(i).copied().unwrap_or(' ');
            let (sc, eaw, slot) = classify_char_script_and_slot(ch);
            let lvl = visual_indices
                .get(i)
                .and_then(|&orig_i| bidi.levels.get(orig_i))
                .copied()
                .unwrap_or(bidi.base_level);
            let base_adv = if is_aptos && ttf.glyph_id(ch) == 0 {
                aptos_calibrated_advance_twip(ch, size_hps, bold)
            } else {
                scale_twip(ttf.glyph_advance_units(gid) as i32)
            };
            let adj = pos_adj.get(i).copied().unwrap_or_default();
            let x_adv = Twip((base_adv.0 + scale_twip(adj.x_advance as i32).0).max(0));
            total_tw += x_adv.0;

            clusters.push(ShapedGlyphCluster {
                ch,
                glyph_id: gid,
                x_advance_twip: x_adv,
                x_offset_twip: scale_twip(adj.x_placement as i32),
                y_offset_twip: scale_twip(adj.y_placement as i32),
                bidi_level: lvl,
                font_slot: slot,
                script: sc,
                east_asian_width: eaw,
            });
        }

        return ShapedParagraphLine {
            base_bidi_level: bidi.base_level,
            visual_text: visual_chars.iter().collect(),
            clusters,
            total_advance_twip: Twip(total_tw),
        };
    }

    let mut clusters = Vec::with_capacity(visual_chars.len());
    let mut total_tw: i32 = 0;
    for (i, &ch) in visual_chars.iter().enumerate() {
        let (sc, eaw, slot) = classify_char_script_and_slot(ch);
        let lvl = visual_indices
            .get(i)
            .and_then(|&orig_i| bidi.levels.get(orig_i))
            .copied()
            .unwrap_or(bidi.base_level);
        let adv = aptos_calibrated_advance_twip(ch, size_hps, bold);
        total_tw += adv.0;
        clusters.push(ShapedGlyphCluster {
            ch,
            glyph_id: 0,
            x_advance_twip: adv,
            x_offset_twip: Twip(0),
            y_offset_twip: Twip(0),
            bidi_level: lvl,
            font_slot: slot,
            script: sc,
            east_asian_width: eaw,
        });
    }

    ShapedParagraphLine {
        base_bidi_level: bidi.base_level,
        visual_text: visual_chars.iter().collect(),
        clusters,
        total_advance_twip: Twip(total_tw),
    }
}

pub fn segment_complex_indic_and_hangul(
    text: &str,
) -> (
    Vec<crate::complex_clusters::GraphemeClusterSpan>,
    Vec<crate::indic_sea::IndicSyllableSpan>,
) {
    let clusters = crate::complex_clusters::segment_grapheme_clusters(text);
    let syllables = crate::indic_sea::shape_indic_and_sea_syllables(text);
    (clusters, syllables)
}

/// Options governing [`shape_paragraph_extended`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtendedShapingOptions {
    pub font_size_hps: HalfPt,
    pub direction: ParagraphDirection,
    pub fallback_config: crate::font_fallback::ScriptFallbackConfig,
    pub semitic_config: crate::semitic_join::SemiticShapingConfig,
    pub synthetic_style: crate::font_fallback::SyntheticStyleParams,
    pub apply_kerning: bool,
    pub apply_optical_sizing: bool,
}

impl Default for ExtendedShapingOptions {
    fn default() -> Self {
        Self {
            font_size_hps: HalfPt(22),
            direction: ParagraphDirection::Auto,
            fallback_config: crate::font_fallback::ScriptFallbackConfig::default(),
            semitic_config: crate::semitic_join::SemiticShapingConfig::default(),
            synthetic_style: crate::font_fallback::SyntheticStyleParams::default(),
            apply_kerning: true,
            apply_optical_sizing: true,
        }
    }
}

/// Comprehensive output of [`shape_paragraph_extended`] combining BiDi, Semitic, Indic/SEA,
/// optical/synthetic metrics, kerning, mark attachment, and line-break opportunities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtendedShapedParagraph {
    pub bidi: crate::bidi_full::BidiFullResult,
    pub reordered: crate::bidi_full::ReorderedLine,
    pub optical_metrics: crate::font_fallback::OpticalSizeMetrics,
    pub positioned_glyphs: Vec<crate::font_fallback::PositionedMarkGlyph>,
    pub kerning_delta_twip: Twip,
    pub total_advance_twip: Twip,
    pub kashida_opportunities: Vec<crate::semitic_join::KashidaOpportunity>,
    pub line_breaks: Vec<crate::segmentation::BreakOpportunity>,
}

/// Aggregated Unicode boundary analysis produced by [`segment_text_boundaries`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBoundaryAnalysis {
    pub grapheme_ranges: Vec<(usize, usize)>,
    pub word_ranges: Vec<(usize, usize, bool)>,
    pub sentence_ranges: Vec<(usize, usize)>,
    pub line_breaks: Vec<crate::segmentation::BreakOpportunity>,
}

/// Shapes a paragraph through the extended multi-script shaping pipeline.
pub fn shape_paragraph_extended(
    text: &str,
    options: &ExtendedShapingOptions,
) -> ExtendedShapedParagraph {
    let normalized = preprocess_scripts_for_extended(text, options.semitic_config);
    let kashida_opportunities = collect_paragraph_kashidas(text, options.semitic_config);
    let bidi = crate::bidi_full::resolve_bidi_with_trace(&normalized, options.direction);
    let reordered = crate::bidi_full::reorder_line_full(&bidi, 0..bidi.chars.len());
    let optical_metrics = crate::font_fallback::compute_optical_size_metrics(options.font_size_hps);
    let (positioned_glyphs, kerning_delta_twip, total_advance_twip) =
        compute_extended_positions(&reordered.visual_text, options, optical_metrics);
    let line_breaks = crate::segmentation::iter_line_break_opportunities(text).collect();
    ExtendedShapedParagraph {
        bidi,
        reordered,
        optical_metrics,
        positioned_glyphs,
        kerning_delta_twip,
        total_advance_twip,
        kashida_opportunities,
        line_breaks,
    }
}

fn preprocess_scripts_for_extended(
    text: &str,
    semitic_config: crate::semitic_join::SemiticShapingConfig,
) -> String {
    let composed = crate::indic_complex::compose_hangul_nfc(text);
    let has_complex = composed.chars().any(|c| {
        !matches!(
            crate::indic_complex::detect_complex_script(c),
            crate::indic_complex::ComplexScript::Other
                | crate::indic_complex::ComplexScript::Hangul
        )
    });
    let indic_stage = if has_complex {
        crate::indic_complex::shape_complex_syllables(&composed)
            .into_iter()
            .map(|s| s.visual_text())
            .collect()
    } else {
        composed
    };
    if !indic_stage.chars().any(|c| {
        crate::semitic_join::detect_semitic_script(c) != crate::semitic_join::SemiticScript::Other
    }) {
        return indic_stage;
    }
    let mut out = String::with_capacity(indic_stage.len());
    for cluster in crate::semitic_join::shape_semitic_run(&indic_stage, semitic_config) {
        out.push(cluster.shaped_char);
        out.extend(cluster.attached_marks);
    }
    out
}

fn collect_paragraph_kashidas(
    text: &str,
    semitic_config: crate::semitic_join::SemiticShapingConfig,
) -> Vec<crate::semitic_join::KashidaOpportunity> {
    if !text.chars().any(|c| {
        crate::semitic_join::detect_semitic_script(c) == crate::semitic_join::SemiticScript::Arabic
    }) {
        return Vec::new();
    }
    crate::semitic_join::analyze_kashida_opportunities(&crate::semitic_join::shape_semitic_run(
        text,
        semitic_config,
    ))
}

fn compute_extended_positions(
    visual_text: &str,
    options: &ExtendedShapingOptions,
    optical: crate::font_fallback::OpticalSizeMetrics,
) -> (Vec<crate::font_fallback::PositionedMarkGlyph>, Twip, Twip) {
    let mut glyphs = crate::font_fallback::solve_mark_attachments(
        visual_text,
        options.font_size_hps,
        options.synthetic_style.synthetic_bold,
    );
    let chars: Vec<char> = glyphs.iter().map(|g| g.ch).collect();
    let mut advances: Vec<Twip> = glyphs
        .iter()
        .map(|g| adjust_glyph_advance(g, options, optical))
        .collect();
    let kern_delta = if options.apply_kerning {
        crate::font_fallback::apply_kerning_adjustments(
            &chars,
            &mut advances,
            options.font_size_hps,
        )
    } else {
        Twip(0)
    };
    let mut total = 0i32;
    for (glyph, adv) in glyphs.iter_mut().zip(advances) {
        glyph.x_advance_twip = adv;
        total += adv.0;
    }
    (glyphs, kern_delta, Twip(total))
}

fn adjust_glyph_advance(
    glyph: &crate::font_fallback::PositionedMarkGlyph,
    options: &ExtendedShapingOptions,
    optical: crate::font_fallback::OpticalSizeMetrics,
) -> Twip {
    if glyph.anchor_class != crate::font_fallback::MarkAnchorClass::Base {
        return Twip(0);
    }
    let synth = crate::font_fallback::compute_synthetic_style_metrics(
        glyph.ch,
        options.font_size_hps,
        options.synthetic_style,
    );
    if !options.apply_optical_sizing {
        return synth.adjusted_advance_twip;
    }
    let scaled = ((synth.adjusted_advance_twip.0 as i64 * optical.advance_scale_permille as i64)
        / 1000) as i32;
    Twip((scaled + optical.tracking_twip.0).max(0))
}

/// Analyzes vertical writing runs, tate-chu-yoko boxes, and CJK punctuation placements.
pub fn analyze_vertical_runs(
    text: &str,
    mode: crate::vertical_layout::VerticalWritingMode,
    size_hps: HalfPt,
    bold: bool,
    policy: crate::vertical_layout::TateChuYokoPolicy,
) -> crate::vertical_layout::VerticalColumnLayout {
    crate::vertical_layout::layout_vertical_column(text, mode, size_hps, bold, policy)
}

/// Segments text into UAX #29 graphemes, words, sentences and UAX #14 line-break opportunities.
pub fn segment_text_boundaries(text: &str) -> TextBoundaryAnalysis {
    TextBoundaryAnalysis {
        grapheme_ranges: crate::segmentation::iter_grapheme_clusters(text)
            .map(|g| (g.byte_start, g.byte_end))
            .collect(),
        word_ranges: crate::segmentation::iter_word_segments(text)
            .map(|w| (w.byte_start, w.byte_end, w.is_word_like))
            .collect(),
        sentence_ranges: crate::segmentation::iter_sentence_segments(text)
            .map(|s| (s.byte_start, s.byte_end))
            .collect(),
        line_breaks: crate::segmentation::iter_line_break_opportunities(text).collect(),
    }
}

/// Resolves a deduplicated per-script and metric-twin fallback chain for a sample character.
pub fn resolve_fallback_chain(
    sample_char: char,
    config: &crate::font_fallback::ScriptFallbackConfig,
    memo: &mut crate::metric_twins::FallbackListMemo,
) -> crate::font_fallback::ResolvedFallbackChain {
    crate::font_fallback::resolve_script_fallback_chain(sample_char, config, memo)
}
