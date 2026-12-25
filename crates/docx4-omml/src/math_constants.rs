// SPDX-License-Identifier: MIT OR Apache-2.0
//! OpenType `MATH` table (v1.0) constant profiles, binary subtable parser/encoder,
//! glyph italic-correction & kerning staircase evaluator, and optical base height metrics.

use docx4_units::HalfPt;

/// Normalized OpenType `MATH` table constants in `design_em` units (default 1000).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathConstantsProfile {
    pub design_em: i32,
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
    pub min_connector_overlap: u16,
}

impl Default for MathConstantsProfile {
    fn default() -> Self {
        Self::cambria_math()
    }
}

impl MathConstantsProfile {
    /// Cambria Math compatible normalized constants (`design_em = 1000`).
    pub const fn cambria_math() -> Self {
        Self {
            design_em: 1000,
            script_percent_scale_down: 73,
            script_script_percent_scale_down: 58,
            delimited_sub_formula_min_height: 1500,
            display_operator_min_height: 1250,
            math_leading: 165,
            axis_height: 255,
            accent_base_height: 465,
            flattened_accent_base_height: 665,
            subscript_shift_down: 225,
            subscript_top_max: 375,
            subscript_baseline_drop_min: 185,
            superscript_shift_up: 355,
            superscript_shift_up_cramped: 285,
            superscript_bottom_min: 120,
            superscript_baseline_drop_max: 230,
            sub_superscript_gap_min: 160,
            superscript_bottom_max_with_subscript: 355,
            space_after_script: 80,
            upper_limit_gap_min: 130,
            upper_limit_baseline_rise_min: 300,
            lower_limit_gap_min: 145,
            lower_limit_baseline_drop_min: 520,
            stack_top_shift_up: 470,
            stack_top_display_style_shift_up: 690,
            stack_bottom_shift_down: 380,
            stack_bottom_display_style_shift_down: 685,
            stack_gap_min: 170,
            stack_display_style_gap_min: 340,
            stretch_stack_top_shift_up: 460,
            stretch_stack_bottom_shift_down: 410,
            stretch_stack_gap_above_min: 140,
            stretch_stack_gap_below_min: 140,
            fraction_numerator_shift_up: 460,
            fraction_numerator_display_style_shift_up: 675,
            fraction_denominator_shift_down: 415,
            fraction_denominator_display_style_shift_down: 685,
            fraction_numerator_gap_min: 95,
            fraction_num_display_style_gap_min: 175,
            fraction_rule_thickness: 55,
            fraction_denominator_gap_min: 95,
            fraction_denom_display_style_gap_min: 175,
            skewed_fraction_horizontal_gap: 240,
            skewed_fraction_vertical_gap: 130,
            overbar_vertical_gap: 155,
            overbar_rule_thickness: 55,
            overbar_extra_ascender: 65,
            underbar_vertical_gap: 155,
            underbar_rule_thickness: 55,
            underbar_extra_descender: 65,
            radical_vertical_gap: 85,
            radical_display_style_vertical_gap: 135,
            radical_rule_thickness: 55,
            radical_extra_ascender: 65,
            radical_kern_before_degree: 240,
            radical_kern_after_degree: -480,
            radical_degree_bottom_raise_percent: 58,
            min_connector_overlap: 100,
        }
    }

    /// Latin Modern Math compatible constants (`design_em = 1000`).
    pub const fn latin_modern_math() -> Self {
        Self {
            design_em: 1000,
            script_percent_scale_down: 70,
            script_script_percent_scale_down: 50,
            delimited_sub_formula_min_height: 1310,
            display_operator_min_height: 1300,
            math_leading: 150,
            axis_height: 250,
            accent_base_height: 450,
            flattened_accent_base_height: 664,
            subscript_shift_down: 247,
            subscript_top_max: 344,
            subscript_baseline_drop_min: 200,
            superscript_shift_up: 363,
            superscript_shift_up_cramped: 289,
            superscript_bottom_min: 108,
            superscript_baseline_drop_max: 250,
            sub_superscript_gap_min: 160,
            superscript_bottom_max_with_subscript: 344,
            space_after_script: 80,
            upper_limit_gap_min: 200,
            upper_limit_baseline_rise_min: 300,
            lower_limit_gap_min: 167,
            lower_limit_baseline_drop_min: 600,
            stack_top_shift_up: 444,
            stack_top_display_style_shift_up: 677,
            stack_bottom_shift_down: 345,
            stack_bottom_display_style_shift_down: 686,
            stack_gap_min: 120,
            stack_display_style_gap_min: 280,
            stretch_stack_top_shift_up: 450,
            stretch_stack_bottom_shift_down: 400,
            stretch_stack_gap_above_min: 120,
            stretch_stack_gap_below_min: 120,
            fraction_numerator_shift_up: 444,
            fraction_numerator_display_style_shift_up: 677,
            fraction_denominator_shift_down: 345,
            fraction_denominator_display_style_shift_down: 686,
            fraction_numerator_gap_min: 60,
            fraction_num_display_style_gap_min: 140,
            fraction_rule_thickness: 48,
            fraction_denominator_gap_min: 60,
            fraction_denom_display_style_gap_min: 140,
            skewed_fraction_horizontal_gap: 260,
            skewed_fraction_vertical_gap: 110,
            overbar_vertical_gap: 120,
            overbar_rule_thickness: 48,
            overbar_extra_ascender: 48,
            underbar_vertical_gap: 120,
            underbar_rule_thickness: 48,
            underbar_extra_descender: 48,
            radical_vertical_gap: 65,
            radical_display_style_vertical_gap: 120,
            radical_rule_thickness: 48,
            radical_extra_ascender: 55,
            radical_kern_before_degree: 277,
            radical_kern_after_degree: -555,
            radical_degree_bottom_raise_percent: 60,
            min_connector_overlap: 80,
        }
    }

    /// STIX Two Math compatible constants (`design_em = 1000`).
    pub const fn stix_two_math() -> Self {
        Self {
            design_em: 1000,
            script_percent_scale_down: 71,
            script_script_percent_scale_down: 55,
            delimited_sub_formula_min_height: 1480,
            display_operator_min_height: 1320,
            math_leading: 160,
            axis_height: 258,
            accent_base_height: 460,
            flattened_accent_base_height: 670,
            subscript_shift_down: 232,
            subscript_top_max: 365,
            subscript_baseline_drop_min: 195,
            superscript_shift_up: 360,
            superscript_shift_up_cramped: 290,
            superscript_bottom_min: 115,
            superscript_baseline_drop_max: 240,
            sub_superscript_gap_min: 165,
            superscript_bottom_max_with_subscript: 350,
            space_after_script: 82,
            upper_limit_gap_min: 140,
            upper_limit_baseline_rise_min: 310,
            lower_limit_gap_min: 155,
            lower_limit_baseline_drop_min: 550,
            stack_top_shift_up: 460,
            stack_top_display_style_shift_up: 685,
            stack_bottom_shift_down: 370,
            stack_bottom_display_style_shift_down: 685,
            stack_gap_min: 155,
            stack_display_style_gap_min: 310,
            stretch_stack_top_shift_up: 460,
            stretch_stack_bottom_shift_down: 410,
            stretch_stack_gap_above_min: 135,
            stretch_stack_gap_below_min: 135,
            fraction_numerator_shift_up: 455,
            fraction_numerator_display_style_shift_up: 680,
            fraction_denominator_shift_down: 390,
            fraction_denominator_display_style_shift_down: 685,
            fraction_numerator_gap_min: 85,
            fraction_num_display_style_gap_min: 165,
            fraction_rule_thickness: 52,
            fraction_denominator_gap_min: 85,
            fraction_denom_display_style_gap_min: 165,
            skewed_fraction_horizontal_gap: 250,
            skewed_fraction_vertical_gap: 120,
            overbar_vertical_gap: 145,
            overbar_rule_thickness: 52,
            overbar_extra_ascender: 60,
            underbar_vertical_gap: 145,
            underbar_rule_thickness: 52,
            underbar_extra_descender: 60,
            radical_vertical_gap: 78,
            radical_display_style_vertical_gap: 128,
            radical_rule_thickness: 52,
            radical_extra_ascender: 60,
            radical_kern_before_degree: 250,
            radical_kern_after_degree: -510,
            radical_degree_bottom_raise_percent: 58,
            min_connector_overlap: 95,
        }
    }

    /// Resolves a default `MathConstantsProfile` matching the font family name.
    pub fn for_font_family(font_family: &str) -> Self {
        let lower = font_family.to_ascii_lowercase();
        if lower.contains("latin modern")
            || lower.contains("computer modern")
            || lower.contains("lmmath")
        {
            Self::latin_modern_math()
        } else if lower.contains("stix") || lower.contains("xits") {
            Self::stix_two_math()
        } else {
            Self::cambria_math()
        }
    }

    /// Scales a design-unit metric into twips at the given `em_twip` size.
    #[inline]
    pub fn scale_twip(&self, metric: i16, em_twip: i32) -> i32 {
        let denom = self.design_em.max(1) as i64;
        let num = (metric as i64) * (em_twip as i64);
        if num >= 0 {
            ((num + denom / 2) / denom) as i32
        } else {
            ((num - denom / 2) / denom) as i32
        }
    }

    /// Scales an unsigned design-unit metric into twips at the given `em_twip` size.
    #[inline]
    pub(crate) fn scale_u16_twip(&self, metric: u16, em_twip: i32) -> i32 {
        let denom = self.design_em.max(1) as i64;
        (((metric as i64) * (em_twip as i64) + denom / 2) / denom) as i32
    }

    /// Computes script font size in half-points at the requested script depth (`0`, `1`, `2+`).
    #[inline]
    pub(crate) fn script_size_hps(&self, base_hps: HalfPt, script_depth: u8) -> HalfPt {
        let base = base_hps.0;
        let pct = match script_depth {
            0 => 100i32,
            1 => (self.script_percent_scale_down as i32).clamp(50, 90),
            _ => (self.script_script_percent_scale_down as i32).clamp(40, 75),
        };
        HalfPt(((base * pct + 50) / 100).max(10))
    }

    /// Returns axis height in twips for `em_twip`.
    #[inline]
    pub(crate) fn axis_height_twip(&self, em_twip: i32) -> i32 {
        self.scale_twip(self.axis_height, em_twip)
    }

    /// Returns fraction rule thickness in twips clamped to at least 12 twips.
    #[inline]
    pub(crate) fn rule_thickness_twip(&self, em_twip: i32) -> i32 {
        self.scale_twip(self.fraction_rule_thickness, em_twip)
            .max(12)
    }
}

/// Corner identifier for OpenType `MathKernInfoRecord` four-corner cut-ins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathKernCorner {
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

/// OpenType `MathKern` staircase table (n heights, n+1 kern values).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathKernStaircase {
    pub correction_heights: Vec<i16>,
    pub kern_values: Vec<i16>,
}

impl MathKernStaircase {
    /// Evaluates the kern adjustment at `correction_height` using binary search on staircase steps.
    pub(crate) fn kern_at_height(&self, correction_height: i16) -> i16 {
        if self.kern_values.is_empty() {
            return 0;
        }
        let idx = self
            .correction_heights
            .partition_point(|&h| h <= correction_height);
        self.kern_values
            .get(idx)
            .or_else(|| self.kern_values.last())
            .copied()
            .unwrap_or(0)
    }
}

/// Four-corner math kerning record associated with a single glyph ID.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathGlyphKernRecord {
    pub glyph_id: u16,
    pub top_right: Option<MathKernStaircase>,
    pub top_left: Option<MathKernStaircase>,
    pub bottom_right: Option<MathKernStaircase>,
    pub bottom_left: Option<MathKernStaircase>,
}

impl MathGlyphKernRecord {
    /// Queries the staircase for a specific corner at `height`.
    pub fn kern(&self, corner: MathKernCorner, height: i16) -> i16 {
        let stair = match corner {
            MathKernCorner::TopRight => self.top_right.as_ref(),
            MathKernCorner::TopLeft => self.top_left.as_ref(),
            MathKernCorner::BottomRight => self.bottom_right.as_ref(),
            MathKernCorner::BottomLeft => self.bottom_left.as_ref(),
        };
        stair.map(|s| s.kern_at_height(height)).unwrap_or(0)
    }
}

/// Single glyph size variant record in `MathGlyphConstruction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MathVariantRecord {
    pub variant_glyph: u16,
    pub advance_measurement: u16,
}

/// Piece of a stretchy `GlyphAssembly` (extender or fixed glyph part).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MathGlyphPart {
    pub glyph_id: u16,
    pub start_connector_length: u16,
    pub end_connector_length: u16,
    pub full_advance: u16,
    pub is_extender: bool,
}

/// Full glyph construction rule for stretching a base delimiter or operator.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathGlyphConstruction {
    pub base_glyph: u16,
    pub italics_correction: i16,
    pub variants: Vec<MathVariantRecord>,
    pub assembly_parts: Vec<MathGlyphPart>,
}

impl MathGlyphConstruction {
    /// Selects the smallest pre-drawn variant whose advance meets or exceeds `target_advance`.
    pub fn pick_variant(&self, target_advance: u16) -> Option<MathVariantRecord> {
        self.variants
            .iter()
            .copied()
            .find(|v| v.advance_measurement >= target_advance)
    }
}

/// Parsed OpenType `MATH` v1.0 table bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenTypeMathTable {
    pub constants: MathConstantsProfile,
    pub italics_corrections: Vec<(u16, i16)>,
    pub top_accent_attachments: Vec<(u16, i16)>,
    pub extended_shapes: Vec<u16>,
    pub glyph_kerns: Vec<MathGlyphKernRecord>,
    pub vertical_constructions: Vec<MathGlyphConstruction>,
    pub horizontal_constructions: Vec<MathGlyphConstruction>,
}

impl OpenTypeMathTable {
    /// Parses a binary OpenType `MATH` table given the font's `units_per_em`.
    pub fn parse(bytes: &[u8], units_per_em: u16) -> Option<Self> {
        if bytes.len() < 10 {
            return None;
        }
        let major = rd_u16(bytes, 0)?;
        let _minor = rd_u16(bytes, 2)?;
        if major != 1 {
            return None;
        }
        let const_off = rd_u16(bytes, 4)? as usize;
        let glyph_info_off = rd_u16(bytes, 6)? as usize;
        let variants_off = rd_u16(bytes, 8)? as usize;

        let mut constants = MathConstantsProfile::cambria_math();
        constants.design_em = (units_per_em.max(1)) as i32;
        if const_off > 0 {
            if let Some(parsed_c) = parse_math_constants(bytes, const_off, units_per_em) {
                constants = parsed_c;
            }
        }

        let (italics_corrections, top_accent_attachments, extended_shapes, glyph_kerns) =
            if glyph_info_off > 0 && glyph_info_off + 8 <= bytes.len() {
                parse_math_glyph_info(bytes, glyph_info_off)
            } else {
                (Vec::new(), Vec::new(), Vec::new(), Vec::new())
            };

        let (min_overlap, vertical_constructions, horizontal_constructions) =
            if variants_off > 0 && variants_off + 10 <= bytes.len() {
                parse_math_variants(bytes, variants_off)
            } else {
                (constants.min_connector_overlap, Vec::new(), Vec::new())
            };
        constants.min_connector_overlap = min_overlap;

        Some(Self {
            constants,
            italics_corrections,
            top_accent_attachments,
            extended_shapes,
            glyph_kerns,
            vertical_constructions,
            horizontal_constructions,
        })
    }

    /// Looks up the italics correction in font design units for `gid`.
    pub fn italics_correction_for_gid(&self, gid: u16) -> Option<i16> {
        let idx = self
            .italics_corrections
            .binary_search_by_key(&gid, |&(g, _)| g)
            .ok()?;
        Some(self.italics_corrections[idx].1)
    }

    /// Looks up the horizontal top-accent attachment x-position for `gid`.
    pub fn top_accent_attachment_for_gid(&self, gid: u16) -> Option<i16> {
        let idx = self
            .top_accent_attachments
            .binary_search_by_key(&gid, |&(g, _)| g)
            .ok()?;
        Some(self.top_accent_attachments[idx].1)
    }

    /// Returns whether `gid` is listed in `ExtendedShapeCoverage`.
    pub fn is_extended_shape(&self, gid: u16) -> bool {
        self.extended_shapes.binary_search(&gid).is_ok()
    }

    /// Looks up a four-corner kerning value for `gid` at `height` in font units.
    pub fn corner_kern_at_height(&self, gid: u16, corner: MathKernCorner, height: i16) -> i16 {
        match self.glyph_kerns.binary_search_by_key(&gid, |r| r.glyph_id) {
            Ok(idx) => self.glyph_kerns[idx].kern(corner, height),
            Err(_) => 0,
        }
    }

    /// Finds the vertical stretch construction rule for `base_gid`.
    pub fn vertical_construction(&self, base_gid: u16) -> Option<&MathGlyphConstruction> {
        let idx = self
            .vertical_constructions
            .binary_search_by_key(&base_gid, |c| c.base_glyph)
            .ok()?;
        Some(&self.vertical_constructions[idx])
    }

    /// Finds the horizontal stretch construction rule for `base_gid`.
    pub fn horizontal_construction(&self, base_gid: u16) -> Option<&MathGlyphConstruction> {
        let idx = self
            .horizontal_constructions
            .binary_search_by_key(&base_gid, |c| c.base_glyph)
            .ok()?;
        Some(&self.horizontal_constructions[idx])
    }
}

/// Optical height class of a mathematical base expression for script attachment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseOpticalClass {
    LowercaseXHeight,
    DescenderLower,
    AscenderOrCap,
    CompoundBox,
}

/// Classifies a single character's optical height category for superscript placement.
pub(crate) fn classify_char_optical_class(ch: char) -> BaseOpticalClass {
    match ch {
        'a' | 'c' | 'e' | 'm' | 'n' | 'o' | 'r' | 's' | 'u' | 'v' | 'w' | 'x' | 'z' | 'ı' | 'α'
        | 'γ' | 'ε' | 'η' | 'ι' | 'κ' | 'μ' | 'ν' | 'ο' | 'π' | 'ρ' | 'σ' | 'ς' | 'τ' | 'υ'
        | 'χ' | 'ω' | 'ϵ' | 'ϖ' | 'ϱ' => BaseOpticalClass::LowercaseXHeight,
        'g' | 'j' | 'p' | 'q' | 'y' => BaseOpticalClass::DescenderLower,
        _ => BaseOpticalClass::AscenderOrCap,
    }
}

/// Computes effective optical ascent and descent (in twips) for a run's text string.
pub(crate) fn run_optical_vertical_extents(
    text: &str,
    em_twip: i32,
) -> (i32, i32, BaseOpticalClass) {
    let mut has_tall = false;
    let mut has_desc = false;
    let mut saw_char = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        saw_char = true;
        match classify_char_optical_class(ch) {
            BaseOpticalClass::LowercaseXHeight => {}
            BaseOpticalClass::DescenderLower => has_desc = true,
            BaseOpticalClass::AscenderOrCap | BaseOpticalClass::CompoundBox => has_tall = true,
        }
    }
    if !saw_char {
        return (
            (em_twip * 52) / 100,
            (em_twip * 12) / 100,
            BaseOpticalClass::LowercaseXHeight,
        );
    }
    if has_tall {
        let desc = if has_desc {
            (em_twip * 22) / 100
        } else {
            (em_twip * 10) / 100
        };
        ((em_twip * 72) / 100, desc, BaseOpticalClass::AscenderOrCap)
    } else if has_desc {
        (
            (em_twip * 52) / 100,
            (em_twip * 22) / 100,
            BaseOpticalClass::DescenderLower,
        )
    } else {
        (
            (em_twip * 52) / 100,
            (em_twip * 8) / 100,
            BaseOpticalClass::LowercaseXHeight,
        )
    }
}

/// Serializes a `MathConstantsProfile` into a spec-compliant OpenType `MathConstants` subtable.
pub fn encode_math_constants_subtable(p: &MathConstantsProfile) -> Vec<u8> {
    let mut out = Vec::with_capacity(214);
    wr_i16(&mut out, p.script_percent_scale_down);
    wr_i16(&mut out, p.script_script_percent_scale_down);
    wr_u16(&mut out, p.delimited_sub_formula_min_height);
    wr_u16(&mut out, p.display_operator_min_height);
    let recs: [i16; 51] = [
        p.math_leading,
        p.axis_height,
        p.accent_base_height,
        p.flattened_accent_base_height,
        p.subscript_shift_down,
        p.subscript_top_max,
        p.subscript_baseline_drop_min,
        p.superscript_shift_up,
        p.superscript_shift_up_cramped,
        p.superscript_bottom_min,
        p.superscript_baseline_drop_max,
        p.sub_superscript_gap_min,
        p.superscript_bottom_max_with_subscript,
        p.space_after_script,
        p.upper_limit_gap_min,
        p.upper_limit_baseline_rise_min,
        p.lower_limit_gap_min,
        p.lower_limit_baseline_drop_min,
        p.stack_top_shift_up,
        p.stack_top_display_style_shift_up,
        p.stack_bottom_shift_down,
        p.stack_bottom_display_style_shift_down,
        p.stack_gap_min,
        p.stack_display_style_gap_min,
        p.stretch_stack_top_shift_up,
        p.stretch_stack_bottom_shift_down,
        p.stretch_stack_gap_above_min,
        p.stretch_stack_gap_below_min,
        p.fraction_numerator_shift_up,
        p.fraction_numerator_display_style_shift_up,
        p.fraction_denominator_shift_down,
        p.fraction_denominator_display_style_shift_down,
        p.fraction_numerator_gap_min,
        p.fraction_num_display_style_gap_min,
        p.fraction_rule_thickness,
        p.fraction_denominator_gap_min,
        p.fraction_denom_display_style_gap_min,
        p.skewed_fraction_horizontal_gap,
        p.skewed_fraction_vertical_gap,
        p.overbar_vertical_gap,
        p.overbar_rule_thickness,
        p.overbar_extra_ascender,
        p.underbar_vertical_gap,
        p.underbar_rule_thickness,
        p.underbar_extra_descender,
        p.radical_vertical_gap,
        p.radical_display_style_vertical_gap,
        p.radical_rule_thickness,
        p.radical_extra_ascender,
        p.radical_kern_before_degree,
        p.radical_kern_after_degree,
    ];
    for v in recs {
        wr_i16(&mut out, v);
        wr_u16(&mut out, 0);
    }
    wr_i16(&mut out, p.radical_degree_bottom_raise_percent);
    out
}

/// Synthesizes a complete minimal OpenType `MATH` binary table with constants and optional italic/accent maps.
pub fn synthesize_math_table_bytes(
    profile: &MathConstantsProfile,
    italics: &[(u16, i16)],
    top_accents: &[(u16, i16)],
) -> Vec<u8> {
    let const_bytes = encode_math_constants_subtable(profile);
    let const_off = 10u16;
    let gi_off = const_off.saturating_add(const_bytes.len() as u16);

    let mut gi = Vec::new();
    let ic_sub = encode_value_map_subtable(italics);
    let ta_sub = encode_value_map_subtable(top_accents);
    let ic_off = 8u16;
    let ta_off = ic_off.saturating_add(ic_sub.len() as u16);
    wr_u16(&mut gi, ic_off);
    wr_u16(&mut gi, ta_off);
    wr_u16(&mut gi, 0);
    wr_u16(&mut gi, 0);
    gi.extend_from_slice(&ic_sub);
    gi.extend_from_slice(&ta_sub);

    let var_off = gi_off.saturating_add(gi.len() as u16);
    let mut vars = Vec::with_capacity(10);
    wr_u16(&mut vars, profile.min_connector_overlap);
    wr_u16(&mut vars, 0);
    wr_u16(&mut vars, 0);
    wr_u16(&mut vars, 0);
    wr_u16(&mut vars, 0);

    let mut out = Vec::with_capacity(10 + const_bytes.len() + gi.len() + vars.len());
    wr_u16(&mut out, 1);
    wr_u16(&mut out, 0);
    wr_u16(&mut out, const_off);
    wr_u16(&mut out, gi_off);
    wr_u16(&mut out, var_off);
    out.extend_from_slice(&const_bytes);
    out.extend_from_slice(&gi);
    out.extend_from_slice(&vars);
    out
}

fn encode_value_map_subtable(entries: &[(u16, i16)]) -> Vec<u8> {
    let mut sorted: Vec<(u16, i16)> = entries.to_vec();
    sorted.sort_by_key(|&(g, _)| g);
    let count = sorted.len() as u16;
    let cov_off = 4u16.saturating_add(count.saturating_mul(4));
    let mut out = Vec::with_capacity((cov_off as usize) + 4 + (count as usize) * 2);
    wr_u16(&mut out, cov_off);
    wr_u16(&mut out, count);
    for &(_, val) in &sorted {
        wr_i16(&mut out, val);
        wr_u16(&mut out, 0);
    }
    wr_u16(&mut out, 1);
    wr_u16(&mut out, count);
    for &(gid, _) in &sorted {
        wr_u16(&mut out, gid);
    }
    out
}

fn parse_math_constants(
    bytes: &[u8],
    off: usize,
    units_per_em: u16,
) -> Option<MathConstantsProfile> {
    if off.checked_add(214)? > bytes.len() {
        return None;
    }
    let mvr = |slot: usize| -> Option<i16> { rd_i16(bytes, off + 8 + slot * 4) };
    Some(MathConstantsProfile {
        design_em: (units_per_em.max(1)) as i32,
        script_percent_scale_down: rd_i16(bytes, off)?,
        script_script_percent_scale_down: rd_i16(bytes, off + 2)?,
        delimited_sub_formula_min_height: rd_u16(bytes, off + 4)?,
        display_operator_min_height: rd_u16(bytes, off + 6)?,
        math_leading: mvr(0)?,
        axis_height: mvr(1)?,
        accent_base_height: mvr(2)?,
        flattened_accent_base_height: mvr(3)?,
        subscript_shift_down: mvr(4)?,
        subscript_top_max: mvr(5)?,
        subscript_baseline_drop_min: mvr(6)?,
        superscript_shift_up: mvr(7)?,
        superscript_shift_up_cramped: mvr(8)?,
        superscript_bottom_min: mvr(9)?,
        superscript_baseline_drop_max: mvr(10)?,
        sub_superscript_gap_min: mvr(11)?,
        superscript_bottom_max_with_subscript: mvr(12)?,
        space_after_script: mvr(13)?,
        upper_limit_gap_min: mvr(14)?,
        upper_limit_baseline_rise_min: mvr(15)?,
        lower_limit_gap_min: mvr(16)?,
        lower_limit_baseline_drop_min: mvr(17)?,
        stack_top_shift_up: mvr(18)?,
        stack_top_display_style_shift_up: mvr(19)?,
        stack_bottom_shift_down: mvr(20)?,
        stack_bottom_display_style_shift_down: mvr(21)?,
        stack_gap_min: mvr(22)?,
        stack_display_style_gap_min: mvr(23)?,
        stretch_stack_top_shift_up: mvr(24)?,
        stretch_stack_bottom_shift_down: mvr(25)?,
        stretch_stack_gap_above_min: mvr(26)?,
        stretch_stack_gap_below_min: mvr(27)?,
        fraction_numerator_shift_up: mvr(28)?,
        fraction_numerator_display_style_shift_up: mvr(29)?,
        fraction_denominator_shift_down: mvr(30)?,
        fraction_denominator_display_style_shift_down: mvr(31)?,
        fraction_numerator_gap_min: mvr(32)?,
        fraction_num_display_style_gap_min: mvr(33)?,
        fraction_rule_thickness: mvr(34)?,
        fraction_denominator_gap_min: mvr(35)?,
        fraction_denom_display_style_gap_min: mvr(36)?,
        skewed_fraction_horizontal_gap: mvr(37)?,
        skewed_fraction_vertical_gap: mvr(38)?,
        overbar_vertical_gap: mvr(39)?,
        overbar_rule_thickness: mvr(40)?,
        overbar_extra_ascender: mvr(41)?,
        underbar_vertical_gap: mvr(42)?,
        underbar_rule_thickness: mvr(43)?,
        underbar_extra_descender: mvr(44)?,
        radical_vertical_gap: mvr(45)?,
        radical_display_style_vertical_gap: mvr(46)?,
        radical_rule_thickness: mvr(47)?,
        radical_extra_ascender: mvr(48)?,
        radical_kern_before_degree: mvr(49)?,
        radical_kern_after_degree: mvr(50)?,
        radical_degree_bottom_raise_percent: rd_i16(bytes, off + 212)?,
        min_connector_overlap: 100,
    })
}

type ParsedGlyphInfo = (
    Vec<(u16, i16)>,
    Vec<(u16, i16)>,
    Vec<u16>,
    Vec<MathGlyphKernRecord>,
);

fn parse_math_glyph_info(bytes: &[u8], off: usize) -> ParsedGlyphInfo {
    let ic_rel = rd_u16(bytes, off).unwrap_or(0) as usize;
    let ta_rel = rd_u16(bytes, off + 2).unwrap_or(0) as usize;
    let ext_rel = rd_u16(bytes, off + 4).unwrap_or(0) as usize;
    let kern_rel = rd_u16(bytes, off + 6).unwrap_or(0) as usize;

    let mut ic = if ic_rel > 0 {
        parse_coverage_value_map(bytes, off + ic_rel).unwrap_or_default()
    } else {
        Vec::new()
    };
    ic.sort_by_key(|&(g, _)| g);

    let mut ta = if ta_rel > 0 {
        parse_coverage_value_map(bytes, off + ta_rel).unwrap_or_default()
    } else {
        Vec::new()
    };
    ta.sort_by_key(|&(g, _)| g);

    let mut ext = if ext_rel > 0 {
        parse_coverage_table(bytes, off + ext_rel).unwrap_or_default()
    } else {
        Vec::new()
    };
    ext.sort_unstable();

    let mut kerns = if kern_rel > 0 {
        parse_math_kern_info(bytes, off + kern_rel).unwrap_or_default()
    } else {
        Vec::new()
    };
    kerns.sort_by_key(|r| r.glyph_id);

    (ic, ta, ext, kerns)
}

fn parse_coverage_value_map(bytes: &[u8], off: usize) -> Option<Vec<(u16, i16)>> {
    let cov_rel = rd_u16(bytes, off)? as usize;
    let count = rd_u16(bytes, off + 2)? as usize;
    if off.checked_add(4)?.checked_add(count.checked_mul(4)?)? > bytes.len() {
        return None;
    }
    let gids = parse_coverage_table(bytes, off.checked_add(cov_rel)?)?;
    let n = count.min(gids.len());
    let mut out = Vec::with_capacity(n);
    for (i, &gid) in gids.iter().take(n).enumerate() {
        let val = rd_i16(bytes, off + 4 + i * 4)?;
        out.push((gid, val));
    }
    Some(out)
}

fn parse_math_kern_info(bytes: &[u8], off: usize) -> Option<Vec<MathGlyphKernRecord>> {
    let cov_rel = rd_u16(bytes, off)? as usize;
    let count = rd_u16(bytes, off + 2)? as usize;
    if off.checked_add(4)?.checked_add(count.checked_mul(8)?)? > bytes.len() {
        return None;
    }
    let gids = parse_coverage_table(bytes, off.checked_add(cov_rel)?)?;
    let n = count.min(gids.len());
    let mut out = Vec::with_capacity(n);
    for (i, &gid) in gids.iter().take(n).enumerate() {
        let rec = off + 4 + i * 8;
        let tr = rd_u16(bytes, rec)? as usize;
        let tl = rd_u16(bytes, rec + 2)? as usize;
        let br = rd_u16(bytes, rec + 4)? as usize;
        let bl = rd_u16(bytes, rec + 6)? as usize;
        out.push(MathGlyphKernRecord {
            glyph_id: gid,
            top_right: if tr > 0 {
                parse_math_kern(bytes, off + tr)
            } else {
                None
            },
            top_left: if tl > 0 {
                parse_math_kern(bytes, off + tl)
            } else {
                None
            },
            bottom_right: if br > 0 {
                parse_math_kern(bytes, off + br)
            } else {
                None
            },
            bottom_left: if bl > 0 {
                parse_math_kern(bytes, off + bl)
            } else {
                None
            },
        });
    }
    Some(out)
}

fn parse_math_kern(bytes: &[u8], off: usize) -> Option<MathKernStaircase> {
    let h_count = rd_u16(bytes, off)? as usize;
    let needed = 2usize
        .checked_add(h_count.checked_mul(4)?)?
        .checked_add((h_count + 1).checked_mul(4)?)?;
    if off.checked_add(needed)? > bytes.len() {
        return None;
    }
    let mut heights = Vec::with_capacity(h_count);
    for i in 0..h_count {
        heights.push(rd_i16(bytes, off + 2 + i * 4)?);
    }
    let val_base = off + 2 + h_count * 4;
    let mut values = Vec::with_capacity(h_count + 1);
    for i in 0..=h_count {
        values.push(rd_i16(bytes, val_base + i * 4)?);
    }
    Some(MathKernStaircase {
        correction_heights: heights,
        kern_values: values,
    })
}

fn parse_math_variants(
    bytes: &[u8],
    off: usize,
) -> (u16, Vec<MathGlyphConstruction>, Vec<MathGlyphConstruction>) {
    let min_overlap = rd_u16(bytes, off).unwrap_or(100);
    let v_cov_rel = rd_u16(bytes, off + 2).unwrap_or(0) as usize;
    let h_cov_rel = rd_u16(bytes, off + 4).unwrap_or(0) as usize;
    let v_count = rd_u16(bytes, off + 6).unwrap_or(0) as usize;
    let h_count = rd_u16(bytes, off + 8).unwrap_or(0) as usize;

    let mut vert = parse_construction_list(bytes, off, v_cov_rel, off + 10, v_count);
    vert.sort_by_key(|c| c.base_glyph);
    let h_list_off = off + 10 + v_count * 2;
    let mut horiz = parse_construction_list(bytes, off, h_cov_rel, h_list_off, h_count);
    horiz.sort_by_key(|c| c.base_glyph);
    (min_overlap, vert, horiz)
}

fn parse_construction_list(
    bytes: &[u8],
    base_off: usize,
    cov_rel: usize,
    off_array: usize,
    count: usize,
) -> Vec<MathGlyphConstruction> {
    if cov_rel == 0 || count == 0 {
        return Vec::new();
    }
    let gids = match parse_coverage_table(bytes, base_off + cov_rel) {
        Some(g) => g,
        None => return Vec::new(),
    };
    let n = count.min(gids.len());
    let mut out = Vec::with_capacity(n);
    for (i, &gid) in gids.iter().take(n).enumerate() {
        let Some(c_rel) = rd_u16(bytes, off_array + i * 2) else {
            break;
        };
        if let Some(c) = parse_glyph_construction(bytes, base_off + (c_rel as usize), gid) {
            out.push(c);
        }
    }
    out
}

fn parse_glyph_construction(
    bytes: &[u8],
    off: usize,
    base_glyph: u16,
) -> Option<MathGlyphConstruction> {
    let asm_rel = rd_u16(bytes, off)? as usize;
    let v_count = rd_u16(bytes, off + 2)? as usize;
    if off.checked_add(4)?.checked_add(v_count.checked_mul(4)?)? > bytes.len() {
        return None;
    }
    let mut variants = Vec::with_capacity(v_count);
    for i in 0..v_count {
        let p = off + 4 + i * 4;
        variants.push(MathVariantRecord {
            variant_glyph: rd_u16(bytes, p)?,
            advance_measurement: rd_u16(bytes, p + 2)?,
        });
    }
    let (italics_correction, assembly_parts) = if asm_rel > 0 {
        parse_glyph_assembly(bytes, off + asm_rel).unwrap_or((0, Vec::new()))
    } else {
        (0, Vec::new())
    };
    Some(MathGlyphConstruction {
        base_glyph,
        italics_correction,
        variants,
        assembly_parts,
    })
}

fn parse_glyph_assembly(bytes: &[u8], off: usize) -> Option<(i16, Vec<MathGlyphPart>)> {
    let ic = rd_i16(bytes, off)?;
    let part_count = rd_u16(bytes, off + 4)? as usize;
    if off
        .checked_add(6)?
        .checked_add(part_count.checked_mul(10)?)?
        > bytes.len()
    {
        return None;
    }
    let mut parts = Vec::with_capacity(part_count);
    for i in 0..part_count {
        let p = off + 6 + i * 10;
        let flags = rd_u16(bytes, p + 8)?;
        parts.push(MathGlyphPart {
            glyph_id: rd_u16(bytes, p)?,
            start_connector_length: rd_u16(bytes, p + 2)?,
            end_connector_length: rd_u16(bytes, p + 4)?,
            full_advance: rd_u16(bytes, p + 6)?,
            is_extender: (flags & 0x0001) != 0,
        });
    }
    Some((ic, parts))
}

fn parse_coverage_table(bytes: &[u8], off: usize) -> Option<Vec<u16>> {
    let format = rd_u16(bytes, off)?;
    match format {
        1 => {
            let count = rd_u16(bytes, off + 2)? as usize;
            if off.checked_add(4)?.checked_add(count.checked_mul(2)?)? > bytes.len() {
                return None;
            }
            let mut out = Vec::with_capacity(count);
            for i in 0..count {
                out.push(rd_u16(bytes, off + 4 + i * 2)?);
            }
            Some(out)
        }
        2 => {
            let range_count = rd_u16(bytes, off + 2)? as usize;
            if off
                .checked_add(4)?
                .checked_add(range_count.checked_mul(6)?)?
                > bytes.len()
            {
                return None;
            }
            let mut out = Vec::new();
            for i in 0..range_count {
                let p = off + 4 + i * 6;
                let start = rd_u16(bytes, p)?;
                let end = rd_u16(bytes, p + 2)?;
                if end >= start && (end - start) <= 4096 {
                    for g in start..=end {
                        out.push(g);
                    }
                }
            }
            Some(out)
        }
        _ => None,
    }
}

#[inline]
fn rd_u16(bytes: &[u8], off: usize) -> Option<u16> {
    let slice = bytes.get(off..off.checked_add(2)?)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

#[inline]
fn rd_i16(bytes: &[u8], off: usize) -> Option<i16> {
    rd_u16(bytes, off).map(|v| v as i16)
}

#[inline]
fn wr_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

#[inline]
fn wr_i16(out: &mut Vec<u8>, v: i16) {
    out.extend_from_slice(&v.to_be_bytes());
}
