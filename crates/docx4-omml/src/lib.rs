// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust ECMA-376 Part 1 §22.1 Office Math (`m:oMath` / `m:oMathPara`) AST parser,
//! TeX & OpenType-Math recursive box typesetter, resolution-independent vector surd/delimiter/n-ary
//! synthesizer, and 8x8 `u64` bitboard-accelerated 2D sub-atom hit-tester.

#![forbid(unsafe_code)]

use docx4_units::{AabbTwip, HalfPt, PointTwip, Twip};

pub mod box_builders;
pub mod latex_math;
pub mod line_break;
pub mod math_constants;
pub mod mathml_bridge;
pub mod matrix_eqarr;
pub mod omml_xml_writer;
pub mod stretched_ops;
pub mod symbols;
pub mod unicodemath;

pub use latex_math::{format_omml_to_latex, parse_latex_math_to_omml};
pub use line_break::{
    layout_math_expr_wrapped, BreakBinaryPlacement, BreakOpportunityKind, MathLineBreakOptions,
    WrappedMathLayout, WrappedMathLine,
};
pub use math_constants::{
    BaseOpticalClass, MathConstantsProfile, MathGlyphConstruction, MathGlyphKernRecord,
    MathGlyphPart, MathKernCorner, MathKernStaircase, MathVariantRecord, OpenTypeMathTable,
};
pub use mathml_bridge::{
    format_omml_to_mathml, parse_mathml_element, parse_mathml_to_omml, MathMlError,
};
pub use matrix_eqarr::{
    BorderBoxProps, EqArrayProperties, GroupChrProps, MathBaseJc, MathSpacingRule, MatrixColAlign,
    MatrixColumnSpec, MatrixProperties, PhantomProps,
};
pub use omml_xml_writer::{
    serialize_math_node_xml, serialize_omath_expr_xml, serialize_omath_expr_xml_string,
    serialize_omath_para_xml,
};
pub use unicodemath::{format_omml_to_unicodemath, parse_unicodemath_to_omml};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MathJustification {
    #[default]
    Center,
    Left,
    Right,
    CenterGroup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FractionKind {
    #[default]
    Bar,
    Skewed,
    Linear,
    NoBar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LimitLocation {
    #[default]
    UnderOver,
    SubSup,
}

/// 4-bit (`0..=15`) structural role tag packed into `HitContainerTag::omath_atom` bits `[3..0]`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MathAtomRole {
    #[default]
    RootExpr = 0,
    Base = 1,
    Numerator = 2,
    Denominator = 3,
    Radicand = 4,
    Degree = 5,
    Superscript = 6,
    Subscript = 7,
    LimitUpper = 8,
    LimitLower = 9,
    NaryBody = 10,
    MatrixCell = 11,
    DelimiterBody = 12,
    AccentBase = 13,
    FunctionName = 14,
    Operator = 15,
}

impl MathAtomRole {
    #[inline]
    pub const fn from_u4(bits: u8) -> Self {
        match bits & 0x0F {
            1 => Self::Base,
            2 => Self::Numerator,
            3 => Self::Denominator,
            4 => Self::Radicand,
            5 => Self::Degree,
            6 => Self::Superscript,
            7 => Self::Subscript,
            8 => Self::LimitUpper,
            9 => Self::LimitLower,
            10 => Self::NaryBody,
            11 => Self::MatrixCell,
            12 => Self::DelimiterBody,
            13 => Self::AccentBase,
            14 => Self::FunctionName,
            15 => Self::Operator,
            _ => Self::RootExpr,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::RootExpr => "root",
            Self::Base => "base",
            Self::Numerator => "numerator",
            Self::Denominator => "denominator",
            Self::Radicand => "radicand",
            Self::Degree => "degree",
            Self::Superscript => "superscript",
            Self::Subscript => "subscript",
            Self::LimitUpper => "upper_limit",
            Self::LimitLower => "lower_limit",
            Self::NaryBody => "nary_body",
            Self::MatrixCell => "matrix_cell",
            Self::DelimiterBody => "delimiter_arg",
            Self::AccentBase => "accent_base",
            Self::FunctionName => "func_name",
            Self::Operator => "operator",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MathStyleVariant {
    #[default]
    AutoMathItalic,
    Plain,
    Bold,
    Italic,
    BoldItalic,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathRun {
    pub text: String,
    pub normal_text: bool,
    pub style_variant: MathStyleVariant,
    pub color_hex: Option<String>,
    pub size_hps: Option<HalfPt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathNode {
    Run(MathRun),
    Fraction {
        kind: FractionKind,
        num: Vec<MathNode>,
        den: Vec<MathNode>,
    },
    Radical {
        hide_degree: bool,
        degree: Vec<MathNode>,
        radicand: Vec<MathNode>,
    },
    Superscript {
        base: Vec<MathNode>,
        sup: Vec<MathNode>,
    },
    Subscript {
        base: Vec<MathNode>,
        sub: Vec<MathNode>,
    },
    SubSuperscript {
        base: Vec<MathNode>,
        sub: Vec<MathNode>,
        sup: Vec<MathNode>,
    },
    PreSubSuperscript {
        sub: Vec<MathNode>,
        sup: Vec<MathNode>,
        base: Vec<MathNode>,
    },
    Nary {
        chr: char,
        lim_loc: LimitLocation,
        hide_sub: bool,
        hide_sup: bool,
        sub: Vec<MathNode>,
        sup: Vec<MathNode>,
        body: Vec<MathNode>,
    },
    Delimiter {
        beg_chr: Option<char>,
        end_chr: Option<char>,
        sep_chr: char,
        elements: Vec<Vec<MathNode>>,
    },
    Matrix {
        rows: Vec<Vec<Vec<MathNode>>>,
    },
    Accent {
        chr: char,
        base: Vec<MathNode>,
    },
    Bar {
        pos_top: bool,
        base: Vec<MathNode>,
    },
    FunctionApply {
        func_name: Vec<MathNode>,
        arg: Vec<MathNode>,
    },
    EqArray {
        rows: Vec<Vec<MathNode>>,
    },
    GroupBox {
        body: Vec<MathNode>,
    },
    Phantom {
        props: PhantomProps,
        body: Vec<MathNode>,
    },
    BorderBox {
        props: BorderBoxProps,
        body: Vec<MathNode>,
    },
    GroupChr {
        props: GroupChrProps,
        base: Vec<MathNode>,
    },
    LimitLower {
        base: Vec<MathNode>,
        lim: Vec<MathNode>,
    },
    LimitUpper {
        base: Vec<MathNode>,
        lim: Vec<MathNode>,
    },
    MatrixStyled {
        props: MatrixProperties,
        rows: Vec<Vec<Vec<MathNode>>>,
    },
    EqArrayStyled {
        props: EqArrayProperties,
        rows: Vec<Vec<MathNode>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathExpr {
    pub nodes: Vec<MathNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathPara {
    pub justification: MathJustification,
    pub expressions: Vec<MathExpr>,
}

/// Font measurement abstraction decoupling `docx4-omml` from `docx4-layout`.
pub trait MathMetricsOracle {
    fn glyph_advance_twip(&self, font_family: &str, bold: bool, ch: char, size_hps: HalfPt)
        -> Twip;
    fn vertical_ascent_descent_twip(
        &self,
        font_family: &str,
        bold: bool,
        size_hps: HalfPt,
    ) -> (Twip, Twip);
    fn has_glyph(&self, font_family: &str, bold: bool, ch: char) -> bool;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultMathOracle;

impl MathMetricsOracle for DefaultMathOracle {
    fn glyph_advance_twip(
        &self,
        _font_family: &str,
        _bold: bool,
        ch: char,
        size_hps: HalfPt,
    ) -> Twip {
        let em = size_hps.to_twip().0;
        if ch == ' ' {
            Twip((em * 25) / 100)
        } else if ('\u{AC00}'..='\u{D7AF}').contains(&ch) || ('\u{4E00}'..='\u{9FFF}').contains(&ch)
        {
            Twip(em)
        } else if matches!(
            ch,
            '+' | '=' | '−' | '-' | '×' | '÷' | '±' | '≤' | '≥' | '≠' | '≈'
        ) {
            Twip((em * 62) / 100)
        } else {
            Twip((em * 52) / 100)
        }
    }

    fn vertical_ascent_descent_twip(
        &self,
        _font_family: &str,
        _bold: bool,
        size_hps: HalfPt,
    ) -> (Twip, Twip) {
        let em = size_hps.to_twip().0;
        (Twip((em * 82) / 100), Twip((em * 24) / 100))
    }

    fn has_glyph(&self, _font_family: &str, _bold: bool, ch: char) -> bool {
        (ch as u32) <= 0x03FF || matches!(ch, '−' | '×' | '÷' | '±' | '∞' | '∂' | '∇')
    }
}

/// Resolution-independent drawing primitive emitted by the OMML typesetter in equation-local Twips
/// (origin `(0, 0)` at left edge on the main equation baseline; `y < 0` above baseline, `y > 0` below).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathPrimitive {
    Glyph {
        ch: char,
        font_family: String,
        size_hps: HalfPt,
        bold: bool,
        italic: bool,
        color_hex: String,
        x: Twip,
        baseline_y: Twip,
        advance: Twip,
    },
    RuleRect {
        x: Twip,
        y: Twip,
        w: Twip,
        h: Twip,
        color_hex: String,
    },
    Polygon {
        points: Vec<PointTwip>,
        fill_hex: String,
    },
    Polyline {
        points: Vec<PointTwip>,
        stroke_twip: Twip,
        color_hex: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathAtomHitBox {
    pub atom_id: u16,
    pub role: MathAtomRole,
    pub depth: u8,
    pub utf8_start: usize,
    pub utf8_end: usize,
    pub text_preview: String,
    pub bounds: AabbTwip, // relative to equation top-left `(0, 0)`..`(width, ascent + descent)`
    pub char_x_splits: Vec<(Twip, usize)>,
    pub grid_mask64: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathSubAtomHit {
    pub atom_id: u16,
    pub role: MathAtomRole,
    pub depth: u8,
    pub utf8_offset: usize,
    pub caret_local_x: Twip,
    pub atom_bounds: AabbTwip,
    pub text_preview: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MathSubAtomFastHit {
    pub atom_id: u16,
    pub role: MathAtomRole,
    pub depth: u8,
    pub utf8_offset: usize,
    pub caret_local_x: Twip,
    pub atom_bounds: AabbTwip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaidOutMath {
    pub display_mode: bool,
    pub width: Twip,
    pub ascent: Twip,
    pub descent: Twip,
    pub domain_bounds: AabbTwip,
    pub primitives: Vec<MathPrimitive>,
    pub hit_atoms: Vec<MathAtomHitBox>,
}

impl LaidOutMath {
    #[inline]
    pub const fn total_height(&self) -> Twip {
        Twip(self.ascent.0 + self.descent.0)
    }

    /// Zero-allocation 8x8 `u64` bitboard + specificity-ordered early-exit sub-atom lookup.
    #[inline]
    pub fn hit_test_local_fast(&self, local_pt: PointTwip) -> Option<MathSubAtomFastHit> {
        let (_, fast) = self.hit_test_atom_ref(local_pt)?;
        Some(fast)
    }

    /// Resolves `(local_x, local_y)` (measured from top-left `(0, 0)` of the laid-out math box)
    /// to the most specific (deepest / smallest-area) `m:oMath` sub-atom.
    pub fn hit_test_local(&self, local_pt: PointTwip) -> Option<MathSubAtomHit> {
        let (chosen, fast) = self.hit_test_atom_ref(local_pt)?;
        Some(MathSubAtomHit {
            atom_id: fast.atom_id,
            role: fast.role,
            depth: fast.depth,
            utf8_offset: fast.utf8_offset,
            caret_local_x: fast.caret_local_x,
            atom_bounds: fast.atom_bounds,
            text_preview: chosen.text_preview.clone(),
        })
    }

    #[inline]
    fn hit_test_atom_ref(
        &self,
        local_pt: PointTwip,
    ) -> Option<(&MathAtomHitBox, MathSubAtomFastHit)> {
        let pt_bit = AabbTwip::point_bit_8x8(local_pt, self.domain_bounds);
        let mut chosen_opt: Option<&MathAtomHitBox> = None;
        for hb in &self.hit_atoms {
            if pt_bit != 0 && (hb.grid_mask64 & pt_bit) == 0 {
                continue;
            }
            if hb.bounds.inflate(Twip(24)).contains(local_pt) {
                chosen_opt = Some(hb);
                break;
            }
        }
        let chosen = chosen_opt?;
        let (utf8_offset, caret_local_x) = if chosen.char_x_splits.is_empty() {
            let mid = chosen.bounds.min_x.0 + chosen.bounds.width().0 / 2;
            if local_pt.x.0 <= mid {
                (chosen.utf8_start, chosen.bounds.min_x)
            } else {
                (chosen.utf8_end, chosen.bounds.max_x)
            }
        } else {
            let mut picked_off = chosen.utf8_end;
            let mut picked_x = chosen.bounds.max_x;
            let mut prev_x = chosen.bounds.min_x;
            let mut prev_off = chosen.utf8_start;
            for &(right_x, end_off) in &chosen.char_x_splits {
                let mid = (prev_x.0 + right_x.0) / 2;
                if local_pt.x.0 < mid {
                    picked_off = prev_off;
                    picked_x = prev_x;
                    break;
                }
                prev_x = right_x;
                prev_off = end_off;
            }
            (picked_off, picked_x)
        };
        Some((
            chosen,
            MathSubAtomFastHit {
                atom_id: chosen.atom_id,
                role: chosen.role,
                depth: chosen.depth,
                utf8_offset,
                caret_local_x,
                atom_bounds: chosen.bounds,
            },
        ))
    }
}

pub mod layout;
pub mod parser;
pub use layout::{
    convert_unicodemath_roundtrip, layout_math_expr, layout_math_expr_with_constants,
};
pub use parser::{extract_omml_plain_tokens, parse_omath_expr, parse_omath_para, MAX_OMML_DEPTH};

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_xml::{parse_xml_str, XmlLimits};

    #[test]
    fn typesets_quadratic_formula_nary_integral_and_matrix_with_exact_subatom_hit_testing() {
        let xml = r#"<m:oMathPara xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
          <m:oMathParaPr><m:jc m:val="center"/></m:oMathParaPr>
          <m:oMath>
            <m:r><m:t>x=</m:t></m:r>
            <m:f>
              <m:num>
                <m:r><m:t>-b±</m:t></m:r>
                <m:rad>
                  <m:radPr><m:degHide m:val="0"/></m:radPr>
                  <m:deg><m:r><m:t>2</m:t></m:r></m:deg>
                  <m:e>
                    <m:sSup><m:e><m:r><m:t>b</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup>
                    <m:r><m:t>-4ac</m:t></m:r>
                  </m:e>
                </m:rad>
              </m:num>
              <m:den><m:r><m:t>2a</m:t></m:r></m:den>
            </m:f>
            <m:r><m:t>+</m:t></m:r>
            <m:nary>
              <m:naryPr><m:chr m:val="∑"/><m:limLoc m:val="undOvr"/></m:naryPr>
              <m:sub><m:r><m:t>k=1</m:t></m:r></m:sub>
              <m:sup><m:r><m:t>N</m:t></m:r></m:sup>
              <m:e>
                <m:d>
                  <m:dPr><m:begChr m:val="["/><m:endChr m:val="]"/></m:dPr>
                  <m:e>
                    <m:m>
                      <m:mr><m:e><m:r><m:t>α</m:t></m:r></m:e><m:e><m:r><m:t>0</m:t></m:r></m:e></m:mr>
                      <m:mr><m:e><m:r><m:t>0</m:t></m:r></m:e><m:e><m:r><m:t>β</m:t></m:r></m:e></m:mr>
                    </m:m>
                  </m:e>
                </m:d>
              </m:e>
            </m:nary>
          </m:oMath>
        </m:oMathPara>"#;

        let parsed = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let mp = parse_omath_para(&parsed.root).expect("parse oMathPara");
        assert_eq!(mp.justification, MathJustification::Center);
        assert_eq!(mp.expressions.len(), 1);

        let laid = layout_math_expr(
            &mp.expressions[0],
            true,
            HalfPt(22),
            "Carlito",
            "Noto Sans CJK KR",
            "1E293B",
            &DefaultMathOracle,
        );
        assert!(laid.width.0 > 2000);
        assert!(laid.ascent.0 > 400);
        assert!(laid.descent.0 > 250);

        for expected_role in [
            MathAtomRole::Numerator,
            MathAtomRole::Denominator,
            MathAtomRole::Radicand,
            MathAtomRole::Degree,
            MathAtomRole::Superscript,
            MathAtomRole::LimitUpper,
            MathAtomRole::LimitLower,
            MathAtomRole::MatrixCell,
        ] {
            let target_box = laid
                .hit_atoms
                .iter()
                .find(|a| a.role == expected_role)
                .unwrap_or_else(|| panic!("missing hit atom for {:?}", expected_role));
            let center = PointTwip::new(
                target_box.bounds.min_x.0 + target_box.bounds.width().0 / 2,
                target_box.bounds.min_y.0 + target_box.bounds.height().0 / 2,
            );
            let hit = laid.hit_test_local(center).expect("hit sub-atom");
            assert!(
                hit.depth >= target_box.depth,
                "expected hit depth >= {:?} for {:?}",
                target_box.depth,
                expected_role
            );
        }
    }
}
