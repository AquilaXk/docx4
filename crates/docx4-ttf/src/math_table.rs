// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust OpenType `MATH` table parser (`MathConstants`, `MathGlyphInfo`, `MathVariants`)
//! and stretchy delimiter / integral / radical multi-part `GlyphAssembly` solver.

use std::collections::BTreeMap;

use crate::gsub::{parse_coverage, r_i16, r_u16};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MathConstants {
    pub script_percent_scale_down: i16,
    pub script_script_percent_scale_down: i16,
    pub delimited_sub_formula_min_height: u16,
    pub display_operator_min_height: u16,
    pub math_leading: i16,
    pub axis_height: i16,
    pub accent_base_height: i16,
    pub flattened_accent_base_height: i16,
    pub subscript_shift_down: i16,
    pub subscript_top_max: i16,
    pub subscript_baseline_drop_min: i16,
    pub superscript_shift_up: i16,
    pub superscript_shift_up_cramped: i16,
    pub superscript_bottom_min: i16,
    pub superscript_baseline_drop_max: i16,
    pub sub_superscript_gap_min: i16,
    pub superscript_bottom_max_with_subscript: i16,
    pub space_after_script: i16,
    pub upper_limit_gap_min: i16,
    pub upper_limit_baseline_rise_min: i16,
    pub lower_limit_gap_min: i16,
    pub lower_limit_baseline_drop_min: i16,
    pub stack_top_shift_up: i16,
    pub stack_top_display_style_shift_up: i16,
    pub stack_bottom_shift_down: i16,
    pub stack_bottom_display_style_shift_down: i16,
    pub stack_gap_min: i16,
    pub stack_display_style_gap_min: i16,
    pub stretch_stack_top_shift_up: i16,
    pub stretch_stack_bottom_shift_down: i16,
    pub stretch_stack_gap_above_min: i16,
    pub stretch_stack_gap_below_min: i16,
    pub fraction_numerator_shift_up: i16,
    pub fraction_numerator_display_style_shift_up: i16,
    pub fraction_denominator_shift_down: i16,
    pub fraction_denominator_display_style_shift_down: i16,
    pub fraction_numerator_gap_min: i16,
    pub fraction_num_display_style_gap_min: i16,
    pub fraction_rule_thickness: i16,
    pub fraction_denominator_gap_min: i16,
    pub fraction_denom_display_style_gap_min: i16,
    pub skewed_fraction_horizontal_gap: i16,
    pub skewed_fraction_vertical_gap: i16,
    pub overbar_vertical_gap: i16,
    pub overbar_rule_thickness: i16,
    pub overbar_extra_ascender: i16,
    pub underbar_vertical_gap: i16,
    pub underbar_rule_thickness: i16,
    pub underbar_extra_descender: i16,
    pub radical_vertical_gap: i16,
    pub radical_display_style_vertical_gap: i16,
    pub radical_rule_thickness: i16,
    pub radical_extra_ascender: i16,
    pub radical_kern_before_degree: i16,
    pub radical_kern_after_degree: i16,
    pub radical_degree_bottom_raise_percent: i16,
}

impl MathConstants {
    pub(crate) fn cambria_defaults_for_upem(upem: u16) -> Self {
        let s = |v_2048: i32| ((v_2048 * (upem as i32)) / 2048) as i16;
        let su = |v_2048: u32| ((v_2048 * (upem as u32)) / 2048) as u16;
        Self {
            script_percent_scale_down: 73,
            script_script_percent_scale_down: 60,
            delimited_sub_formula_min_height: su(3000),
            display_operator_min_height: su(2800),
            math_leading: s(311),
            axis_height: s(512),
            accent_base_height: s(920),
            flattened_accent_base_height: s(1332),
            subscript_shift_down: s(480),
            subscript_top_max: s(748),
            subscript_baseline_drop_min: s(382),
            superscript_shift_up: s(744),
            superscript_shift_up_cramped: s(589),
            superscript_bottom_min: s(426),
            superscript_baseline_drop_max: s(696),
            sub_superscript_gap_min: s(266),
            superscript_bottom_max_with_subscript: s(748),
            space_after_script: s(82),
            upper_limit_gap_min: s(276),
            upper_limit_baseline_rise_min: s(426),
            lower_limit_gap_min: s(276),
            lower_limit_baseline_drop_min: s(1229),
            stack_top_shift_up: s(908),
            stack_top_display_style_shift_up: s(1386),
            stack_bottom_shift_down: s(790),
            stack_bottom_display_style_shift_down: s(1392),
            stack_gap_min: s(266),
            stack_display_style_gap_min: s(621),
            stretch_stack_top_shift_up: s(426),
            stretch_stack_bottom_shift_down: s(1229),
            stretch_stack_gap_above_min: s(276),
            stretch_stack_gap_below_min: s(276),
            fraction_numerator_shift_up: s(892),
            fraction_numerator_display_style_shift_up: s(1386),
            fraction_denominator_shift_down: s(790),
            fraction_denominator_display_style_shift_down: s(1392),
            fraction_numerator_gap_min: s(132),
            fraction_num_display_style_gap_min: s(266),
            fraction_rule_thickness: s(132).max(20),
            fraction_denominator_gap_min: s(132),
            fraction_denom_display_style_gap_min: s(266),
            skewed_fraction_horizontal_gap: s(716),
            skewed_fraction_vertical_gap: s(196),
            overbar_vertical_gap: s(396),
            overbar_rule_thickness: s(132).max(20),
            overbar_extra_ascender: s(132),
            underbar_vertical_gap: s(396),
            underbar_rule_thickness: s(132).max(20),
            underbar_extra_descender: s(132),
            radical_vertical_gap: s(165),
            radical_display_style_vertical_gap: s(364),
            radical_rule_thickness: s(132).max(20),
            radical_extra_ascender: s(132),
            radical_kern_before_degree: s(276),
            radical_kern_after_degree: s(-1139),
            radical_degree_bottom_raise_percent: 60,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphPartRecord {
    pub glyph_id: u16,
    pub start_connector_length: u16,
    pub end_connector_length: u16,
    pub full_advance: u16,
    pub is_extender: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathGlyphConstruction {
    pub variants: Vec<(u16, u16)>,
    pub assembly_italics_correction: i16,
    pub assembly_parts: Vec<GlyphPartRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedAssemblyPiece {
    pub glyph_id: u16,
    pub offset_units: i32,
    pub advance_units: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StretchyGlyphSolution {
    SingleVariant {
        glyph_id: u16,
        advance_units: u16,
    },
    Assembled {
        pieces: Vec<PlacedAssemblyPiece>,
        total_span_units: i32,
        italics_correction: i16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenTypeMathTable {
    pub constants: MathConstants,
    pub min_connector_overlap: u16,
    pub italics_corrections: BTreeMap<u16, i16>,
    pub top_accent_attachments: BTreeMap<u16, i16>,
    pub vert_constructions: BTreeMap<u16, MathGlyphConstruction>,
    pub horiz_constructions: BTreeMap<u16, MathGlyphConstruction>,
}

impl OpenTypeMathTable {
    pub(crate) fn fallback_for_upem(upem: u16) -> Self {
        Self {
            constants: MathConstants::cambria_defaults_for_upem(upem),
            min_connector_overlap: ((40 * (upem as u32)) / 1000).max(8) as u16,
            italics_corrections: BTreeMap::new(),
            top_accent_attachments: BTreeMap::new(),
            vert_constructions: BTreeMap::new(),
            horiz_constructions: BTreeMap::new(),
        }
    }

    pub fn parse(bytes: &[u8], upem: u16) -> Option<Self> {
        if bytes.len() < 10 || r_u16(bytes, 0)? != 1 {
            return None;
        }
        let const_off = r_u16(bytes, 4)? as usize;
        let info_off = r_u16(bytes, 6)? as usize;
        let var_off = r_u16(bytes, 8)? as usize;

        let constants = parse_math_constants(bytes, const_off)
            .unwrap_or_else(|| MathConstants::cambria_defaults_for_upem(upem));
        let (italics_corrections, top_accent_attachments) =
            parse_math_glyph_info(bytes, info_off).unwrap_or_default();
        let (min_connector_overlap, vert_constructions, horiz_constructions) =
            parse_math_variants(bytes, var_off).unwrap_or((20, BTreeMap::new(), BTreeMap::new()));

        Some(Self {
            constants,
            min_connector_overlap,
            italics_corrections,
            top_accent_attachments,
            vert_constructions,
            horiz_constructions,
        })
    }

    pub fn solve_vertical_stretch(
        &self,
        base_gid: u16,
        target_height_units: u16,
    ) -> Option<StretchyGlyphSolution> {
        let cons = self.vert_constructions.get(&base_gid)?;
        solve_construction(cons, self.min_connector_overlap, target_height_units)
    }

    pub(crate) fn solve_horizontal_stretch(
        &self,
        base_gid: u16,
        target_width_units: u16,
    ) -> Option<StretchyGlyphSolution> {
        let cons = self.horiz_constructions.get(&base_gid)?;
        solve_construction(cons, self.min_connector_overlap, target_width_units)
    }
}

pub(crate) fn solve_construction(
    cons: &MathGlyphConstruction,
    min_overlap: u16,
    target_units: u16,
) -> Option<StretchyGlyphSolution> {
    for &(vgid, adv) in &cons.variants {
        if adv >= target_units {
            return Some(StretchyGlyphSolution::SingleVariant {
                glyph_id: vgid,
                advance_units: adv,
            });
        }
    }
    if cons.assembly_parts.is_empty() {
        return cons
            .variants
            .last()
            .map(|&(vgid, adv)| StretchyGlyphSolution::SingleVariant {
                glyph_id: vgid,
                advance_units: adv,
            });
    }

    for rep in 0usize..=32 {
        let mut seq: Vec<GlyphPartRecord> = Vec::new();
        for p in &cons.assembly_parts {
            if p.is_extender {
                for _ in 0..rep {
                    seq.push(*p);
                }
            } else {
                seq.push(*p);
            }
        }
        if seq.is_empty() {
            continue;
        }
        let min_ov = min_overlap as i32;
        let sum_adv: i32 = seq.iter().map(|p| p.full_advance as i32).sum();
        let mut max_total_ov: i32 = 0;
        let mut min_total_ov: i32 = 0;
        let mut pair_caps: Vec<i32> = Vec::with_capacity(seq.len().saturating_sub(1));

        for w in seq.windows(2) {
            let cap =
                (w[0].end_connector_length.min(w[1].start_connector_length) as i32).max(min_ov);
            pair_caps.push(cap);
            max_total_ov += cap;
            min_total_ov += min_ov.min(cap);
        }

        let max_reach = sum_adv - min_total_ov;
        let min_reach = sum_adv - max_total_ov;
        if max_reach >= (target_units as i32) || rep == 32 {
            let desired = (target_units as i32).max(min_reach).min(max_reach);
            let needed_ov = (sum_adv - desired).max(min_total_ov);
            let extra_avail = (max_total_ov - min_total_ov).max(1);
            let extra_need = (needed_ov - min_total_ov).max(0);

            let mut pieces = Vec::with_capacity(seq.len());
            let mut cursor: i32 = 0;
            for (idx, part) in seq.iter().enumerate() {
                pieces.push(PlacedAssemblyPiece {
                    glyph_id: part.glyph_id,
                    offset_units: cursor,
                    advance_units: part.full_advance,
                });
                if idx < pair_caps.len() {
                    let cap = pair_caps[idx];
                    let lo = min_ov.min(cap);
                    let ov = lo + ((cap - lo) * extra_need) / extra_avail;
                    cursor += (part.full_advance as i32) - ov;
                } else {
                    cursor += part.full_advance as i32;
                }
            }
            return Some(StretchyGlyphSolution::Assembled {
                pieces,
                total_span_units: cursor,
                italics_correction: cons.assembly_italics_correction,
            });
        }
    }
    None
}

fn parse_math_constants(bytes: &[u8], off: usize) -> Option<MathConstants> {
    if off == 0 || off + 214 > bytes.len() {
        return None;
    }
    let val_rec = |pos: usize| r_i16(bytes, off + pos);
    Some(MathConstants {
        script_percent_scale_down: r_i16(bytes, off)?,
        script_script_percent_scale_down: r_i16(bytes, off + 2)?,
        delimited_sub_formula_min_height: r_u16(bytes, off + 4)?,
        display_operator_min_height: r_u16(bytes, off + 6)?,
        math_leading: val_rec(8)?,
        axis_height: val_rec(12)?,
        accent_base_height: val_rec(16)?,
        flattened_accent_base_height: val_rec(20)?,
        subscript_shift_down: val_rec(24)?,
        subscript_top_max: val_rec(28)?,
        subscript_baseline_drop_min: val_rec(32)?,
        superscript_shift_up: val_rec(36)?,
        superscript_shift_up_cramped: val_rec(40)?,
        superscript_bottom_min: val_rec(44)?,
        superscript_baseline_drop_max: val_rec(48)?,
        sub_superscript_gap_min: val_rec(52)?,
        superscript_bottom_max_with_subscript: val_rec(56)?,
        space_after_script: val_rec(60)?,
        upper_limit_gap_min: val_rec(64)?,
        upper_limit_baseline_rise_min: val_rec(68)?,
        lower_limit_gap_min: val_rec(72)?,
        lower_limit_baseline_drop_min: val_rec(76)?,
        stack_top_shift_up: val_rec(80)?,
        stack_top_display_style_shift_up: val_rec(84)?,
        stack_bottom_shift_down: val_rec(88)?,
        stack_bottom_display_style_shift_down: val_rec(92)?,
        stack_gap_min: val_rec(96)?,
        stack_display_style_gap_min: val_rec(100)?,
        stretch_stack_top_shift_up: val_rec(104)?,
        stretch_stack_bottom_shift_down: val_rec(108)?,
        stretch_stack_gap_above_min: val_rec(112)?,
        stretch_stack_gap_below_min: val_rec(116)?,
        fraction_numerator_shift_up: val_rec(120)?,
        fraction_numerator_display_style_shift_up: val_rec(124)?,
        fraction_denominator_shift_down: val_rec(128)?,
        fraction_denominator_display_style_shift_down: val_rec(132)?,
        fraction_numerator_gap_min: val_rec(136)?,
        fraction_num_display_style_gap_min: val_rec(140)?,
        fraction_rule_thickness: val_rec(144)?,
        fraction_denominator_gap_min: val_rec(148)?,
        fraction_denom_display_style_gap_min: val_rec(152)?,
        skewed_fraction_horizontal_gap: val_rec(156)?,
        skewed_fraction_vertical_gap: val_rec(160)?,
        overbar_vertical_gap: val_rec(164)?,
        overbar_rule_thickness: val_rec(168)?,
        overbar_extra_ascender: val_rec(172)?,
        underbar_vertical_gap: val_rec(176)?,
        underbar_rule_thickness: val_rec(180)?,
        underbar_extra_descender: val_rec(184)?,
        radical_vertical_gap: val_rec(188)?,
        radical_display_style_vertical_gap: val_rec(192)?,
        radical_rule_thickness: val_rec(196)?,
        radical_extra_ascender: val_rec(200)?,
        radical_kern_before_degree: val_rec(204)?,
        radical_kern_after_degree: val_rec(208)?,
        radical_degree_bottom_raise_percent: r_i16(bytes, off + 212)?,
    })
}

fn parse_math_glyph_info(
    bytes: &[u8],
    off: usize,
) -> Option<(BTreeMap<u16, i16>, BTreeMap<u16, i16>)> {
    if off == 0 || off + 8 > bytes.len() {
        return None;
    }
    let ital_rel = r_u16(bytes, off)? as usize;
    let acc_rel = r_u16(bytes, off + 2)? as usize;
    let ital = if ital_rel != 0 {
        parse_covered_value_records(bytes, off + ital_rel).unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    let acc = if acc_rel != 0 {
        parse_covered_value_records(bytes, off + acc_rel).unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    Some((ital, acc))
}

fn parse_covered_value_records(bytes: &[u8], off: usize) -> Option<BTreeMap<u16, i16>> {
    if off + 4 > bytes.len() {
        return None;
    }
    let cov_off = off + (r_u16(bytes, off)? as usize);
    let count = r_u16(bytes, off + 2)? as usize;
    if off + 4 + count * 4 > bytes.len() {
        return None;
    }
    let cov = parse_coverage(bytes, cov_off)?;
    let mut map = BTreeMap::new();
    for (i, &gid) in cov.iter().take(count).enumerate() {
        map.insert(gid, r_i16(bytes, off + 4 + i * 4)?);
    }
    Some(map)
}

type MathVariantsTable = (
    u16,
    BTreeMap<u16, MathGlyphConstruction>,
    BTreeMap<u16, MathGlyphConstruction>,
);

fn parse_math_variants(bytes: &[u8], off: usize) -> Option<MathVariantsTable> {
    if off == 0 || off + 10 > bytes.len() {
        return None;
    }
    let min_ov = r_u16(bytes, off)?;
    let v_cov_rel = r_u16(bytes, off + 2)? as usize;
    let h_cov_rel = r_u16(bytes, off + 4)? as usize;
    let v_cnt = r_u16(bytes, off + 6)? as usize;
    let h_cnt = r_u16(bytes, off + 8)? as usize;
    if off + 10 + (v_cnt + h_cnt) * 2 > bytes.len() {
        return None;
    }

    let mut vert = BTreeMap::new();
    if v_cov_rel != 0 && v_cnt > 0 {
        if let Some(vcov) = parse_coverage(bytes, off + v_cov_rel) {
            for (i, &gid) in vcov.iter().take(v_cnt).enumerate() {
                let c_rel = r_u16(bytes, off + 10 + i * 2)? as usize;
                if c_rel != 0 {
                    if let Some(c) = parse_glyph_construction(bytes, off + c_rel) {
                        vert.insert(gid, c);
                    }
                }
            }
        }
    }

    let mut horiz = BTreeMap::new();
    if h_cov_rel != 0 && h_cnt > 0 {
        if let Some(hcov) = parse_coverage(bytes, off + h_cov_rel) {
            let base_arr = off + 10 + v_cnt * 2;
            for (i, &gid) in hcov.iter().take(h_cnt).enumerate() {
                let c_rel = r_u16(bytes, base_arr + i * 2)? as usize;
                if c_rel != 0 {
                    if let Some(c) = parse_glyph_construction(bytes, off + c_rel) {
                        horiz.insert(gid, c);
                    }
                }
            }
        }
    }
    Some((min_ov, vert, horiz))
}

fn parse_glyph_construction(bytes: &[u8], off: usize) -> Option<MathGlyphConstruction> {
    if off + 4 > bytes.len() {
        return None;
    }
    let asm_rel = r_u16(bytes, off)? as usize;
    let var_cnt = r_u16(bytes, off + 2)? as usize;
    if off + 4 + var_cnt * 4 > bytes.len() {
        return None;
    }
    let mut variants = Vec::with_capacity(var_cnt);
    for i in 0..var_cnt {
        let vg = r_u16(bytes, off + 4 + i * 4)?;
        let adv = r_u16(bytes, off + 6 + i * 4)?;
        variants.push((vg, adv));
    }

    let mut assembly_italics_correction = 0i16;
    let mut assembly_parts = Vec::new();
    if asm_rel != 0 {
        let a_off = off + asm_rel;
        if a_off + 6 <= bytes.len() {
            assembly_italics_correction = r_i16(bytes, a_off).unwrap_or(0);
            let p_cnt = r_u16(bytes, a_off + 4).unwrap_or(0) as usize;
            if a_off + 6 + p_cnt * 10 <= bytes.len() {
                for i in 0..p_cnt {
                    let p_pos = a_off + 6 + i * 10;
                    assembly_parts.push(GlyphPartRecord {
                        glyph_id: r_u16(bytes, p_pos)?,
                        start_connector_length: r_u16(bytes, p_pos + 2)?,
                        end_connector_length: r_u16(bytes, p_pos + 4)?,
                        full_advance: r_u16(bytes, p_pos + 6)?,
                        is_extender: (r_u16(bytes, p_pos + 8)? & 0x0001) != 0,
                    });
                }
            }
        }
    }

    Some(MathGlyphConstruction {
        variants,
        assembly_italics_correction,
        assembly_parts,
    })
}

/// Staircase kerning table for a single corner of a math glyph (`MathKern`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathKernStaircase {
    pub correction_heights: Vec<i16>,
    pub kern_values: Vec<i16>,
}

impl MathKernStaircase {
    /// Evaluates the horizontal kern adjustment at vertical height `height_units`.
    pub fn evaluate_at_height(&self, height_units: i16) -> i16 {
        if self.kern_values.is_empty() {
            return 0;
        }
        for (i, &h) in self.correction_heights.iter().enumerate() {
            if height_units < h {
                return self.kern_values.get(i).copied().unwrap_or(0);
            }
        }
        self.kern_values.last().copied().unwrap_or(0)
    }
}

/// Four-corner mathematical kerning staircases for a single glyph (`MathKernInfoRecord`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathGlyphKernInfo {
    pub top_right: Option<MathKernStaircase>,
    pub top_left: Option<MathKernStaircase>,
    pub bottom_right: Option<MathKernStaircase>,
    pub bottom_left: Option<MathKernStaircase>,
}

/// Extended OpenType `MATH` glyph info including `ExtendedShapes` coverage and `MathKernInfo`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathExtendedGlyphInfo {
    pub extended_shapes: Vec<u16>,
    pub kern_info: BTreeMap<u16, MathGlyphKernInfo>,
}

impl MathExtendedGlyphInfo {
    /// Parses `ExtendedShapes` and `MathKernInfo` directly from a binary `MATH` table.
    pub fn parse_from_math_table(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 10 || r_u16(bytes, 0)? != 1 {
            return None;
        }
        let info_off = r_u16(bytes, 6)? as usize;
        if info_off == 0 || info_off + 8 > bytes.len() {
            return Some(Self::default());
        }
        let ext_rel = r_u16(bytes, info_off + 4)? as usize;
        let kern_rel = r_u16(bytes, info_off + 6)? as usize;
        let extended_shapes = if ext_rel != 0 {
            parse_coverage(bytes, info_off + ext_rel).unwrap_or_default()
        } else {
            Vec::new()
        };
        let kern_info = if kern_rel != 0 {
            parse_math_kern_info(bytes, info_off + kern_rel).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        Some(Self {
            extended_shapes,
            kern_info,
        })
    }

    /// Returns true if `gid` is flagged as an extended shape in `MathGlyphInfo`.
    pub fn is_extended_shape(&self, gid: u16) -> bool {
        self.extended_shapes.binary_search(&gid).is_ok()
    }

    /// Computes cut-in kerning between base top-right and superscript bottom-left at `height`.
    pub fn superscript_kern(&self, base_gid: u16, sup_gid: u16, height_units: i16) -> i16 {
        let base_k = self
            .kern_info
            .get(&base_gid)
            .and_then(|k| k.top_right.as_ref())
            .map(|s| s.evaluate_at_height(height_units))
            .unwrap_or(0);
        let sup_k = self
            .kern_info
            .get(&sup_gid)
            .and_then(|k| k.bottom_left.as_ref())
            .map(|s| s.evaluate_at_height(height_units))
            .unwrap_or(0);
        base_k.saturating_add(sup_k)
    }
}

fn parse_math_kern_info(bytes: &[u8], off: usize) -> Option<BTreeMap<u16, MathGlyphKernInfo>> {
    if off + 4 > bytes.len() {
        return None;
    }
    let cov = parse_coverage(bytes, off + (r_u16(bytes, off)? as usize))?;
    let cnt = r_u16(bytes, off + 2)? as usize;
    if off + 4 + cnt * 8 > bytes.len() {
        return None;
    }
    let mut map = BTreeMap::new();
    for (i, &gid) in cov.iter().take(cnt).enumerate() {
        let p = off + 4 + i * 8;
        map.insert(
            gid,
            MathGlyphKernInfo {
                top_right: parse_optional_math_kern(bytes, off, r_u16(bytes, p)?),
                top_left: parse_optional_math_kern(bytes, off, r_u16(bytes, p + 2)?),
                bottom_right: parse_optional_math_kern(bytes, off, r_u16(bytes, p + 4)?),
                bottom_left: parse_optional_math_kern(bytes, off, r_u16(bytes, p + 6)?),
            },
        );
    }
    Some(map)
}

fn parse_optional_math_kern(bytes: &[u8], base: usize, rel: u16) -> Option<MathKernStaircase> {
    if rel == 0 {
        return None;
    }
    let k_off = base.checked_add(rel as usize)?;
    let h_cnt = r_u16(bytes, k_off)? as usize;
    let vals_off = k_off + 2 + h_cnt * 4;
    if vals_off + (h_cnt + 1) * 4 > bytes.len() {
        return None;
    }
    let mut correction_heights = Vec::with_capacity(h_cnt);
    for i in 0..h_cnt {
        correction_heights.push(r_i16(bytes, k_off + 2 + i * 4)?);
    }
    let mut kern_values = Vec::with_capacity(h_cnt + 1);
    for i in 0..=h_cnt {
        kern_values.push(r_i16(bytes, vals_off + i * 4)?);
    }
    Some(MathKernStaircase {
        correction_heights,
        kern_values,
    })
}

/// Synthesizes a valid minimal OpenType `MATH` binary table with Cambria-scaled constants,
/// italics correction, extended shape coverage, and vertical stretchy assembly for `base_gid`.
pub fn synthesize_math_table_binary(
    upem: u16,
    base_gid: u16,
    extender_gid: u16,
    top_gid: u16,
    bot_gid: u16,
) -> Vec<u8> {
    let consts = build_math_consts_bytes(upem);
    let info = build_math_info_bytes(base_gid);
    let variants = build_math_variants_bytes(base_gid, extender_gid, top_gid, bot_gid);
    let const_off = 10u16;
    let info_off = const_off + consts.len() as u16;
    let var_off = info_off + info.len() as u16;
    let mut out = Vec::with_capacity(var_off as usize + variants.len());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&const_off.to_be_bytes());
    out.extend_from_slice(&info_off.to_be_bytes());
    out.extend_from_slice(&var_off.to_be_bytes());
    out.extend_from_slice(&consts);
    out.extend_from_slice(&info);
    out.extend_from_slice(&variants);
    out
}

fn build_math_consts_bytes(upem: u16) -> Vec<u8> {
    let c = MathConstants::cambria_defaults_for_upem(upem);
    let mut b = Vec::with_capacity(214);
    b.extend_from_slice(&c.script_percent_scale_down.to_be_bytes());
    b.extend_from_slice(&c.script_script_percent_scale_down.to_be_bytes());
    b.extend_from_slice(&c.delimited_sub_formula_min_height.to_be_bytes());
    b.extend_from_slice(&c.display_operator_min_height.to_be_bytes());
    let rows: [i16; 51] = [
        c.math_leading,
        c.axis_height,
        c.accent_base_height,
        c.flattened_accent_base_height,
        c.subscript_shift_down,
        c.subscript_top_max,
        c.subscript_baseline_drop_min,
        c.superscript_shift_up,
        c.superscript_shift_up_cramped,
        c.superscript_bottom_min,
        c.superscript_baseline_drop_max,
        c.sub_superscript_gap_min,
        c.superscript_bottom_max_with_subscript,
        c.space_after_script,
        c.upper_limit_gap_min,
        c.upper_limit_baseline_rise_min,
        c.lower_limit_gap_min,
        c.lower_limit_baseline_drop_min,
        c.stack_top_shift_up,
        c.stack_top_display_style_shift_up,
        c.stack_bottom_shift_down,
        c.stack_bottom_display_style_shift_down,
        c.stack_gap_min,
        c.stack_display_style_gap_min,
        c.stretch_stack_top_shift_up,
        c.stretch_stack_bottom_shift_down,
        c.stretch_stack_gap_above_min,
        c.stretch_stack_gap_below_min,
        c.fraction_numerator_shift_up,
        c.fraction_numerator_display_style_shift_up,
        c.fraction_denominator_shift_down,
        c.fraction_denominator_display_style_shift_down,
        c.fraction_numerator_gap_min,
        c.fraction_num_display_style_gap_min,
        c.fraction_rule_thickness,
        c.fraction_denominator_gap_min,
        c.fraction_denom_display_style_gap_min,
        c.skewed_fraction_horizontal_gap,
        c.skewed_fraction_vertical_gap,
        c.overbar_vertical_gap,
        c.overbar_rule_thickness,
        c.overbar_extra_ascender,
        c.underbar_vertical_gap,
        c.underbar_rule_thickness,
        c.underbar_extra_descender,
        c.radical_vertical_gap,
        c.radical_display_style_vertical_gap,
        c.radical_rule_thickness,
        c.radical_extra_ascender,
        c.radical_kern_before_degree,
        c.radical_kern_after_degree,
    ];
    for v in rows {
        b.extend_from_slice(&v.to_be_bytes());
        b.extend_from_slice(&0u16.to_be_bytes());
    }
    b.extend_from_slice(&c.radical_degree_bottom_raise_percent.to_be_bytes());
    b
}

fn build_math_info_bytes(base_gid: u16) -> Vec<u8> {
    let words: [u16; 14] = [8, 0, 22, 0, 8, 1, 120, 0, 1, 1, base_gid, 1, 1, base_gid];
    let mut b = Vec::with_capacity(28);
    for w in words {
        b.extend_from_slice(&w.to_be_bytes());
    }
    b
}

fn build_math_variants_bytes(
    base_gid: u16,
    extender_gid: u16,
    top_gid: u16,
    bot_gid: u16,
) -> Vec<u8> {
    let hdr: [u16; 16] = [
        40, 12, 0, 1, 0, 18, 1, 1, base_gid, 8, 1, base_gid, 1000, 60, 0, 3,
    ];
    let mut b = Vec::with_capacity(64);
    for w in hdr {
        b.extend_from_slice(&w.to_be_bytes());
    }
    for (g, sc, ec, adv, ext) in [
        (bot_gid, 0u16, 150u16, 600u16, 0u16),
        (extender_gid, 150u16, 150u16, 500u16, 1u16),
        (top_gid, 150u16, 0u16, 600u16, 0u16),
    ] {
        for w in [g, sc, ec, adv, ext] {
            b.extend_from_slice(&w.to_be_bytes());
        }
    }
    b
}
