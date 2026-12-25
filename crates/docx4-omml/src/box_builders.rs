// SPDX-License-Identifier: MIT OR Apache-2.0
//! Core TeX / OpenType-`MATH` recursive box algebra, calibrated script attachment
//! (optical x-height vs ascender vs compound height), and builders for fractions,
//! radicals, n-ary operators, delimiters, accents, bars, and pre-scripts.

use docx4_units::{PointTwip, Twip};

use crate::math_constants::{BaseOpticalClass, MathConstantsProfile};
use crate::stretched_ops::{
    synthesize_accent_primitives, synthesize_nary_operator_vec, synthesize_radical_surd,
    synthesize_stretched_delimiter_vec, VectorMathPiece,
};
use crate::{FractionKind, LimitLocation, MathAtomRole, MathPrimitive};

/// Internal hit-test atom record collected during recursive typesetting.
#[derive(Debug, Clone)]
pub(crate) struct RawAtomRecord {
    pub atom_id: u16,
    pub role: MathAtomRole,
    pub depth: u8,
    pub utf8_start: usize,
    pub utf8_end: usize,
    pub text_preview: String,
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
    pub char_x_splits: Vec<(Twip, usize)>,
}

/// Laid-out mathematical box carrying typographical and optical vertical extents.
#[derive(Debug, Clone)]
pub(crate) struct MathBox {
    pub width: i32,
    pub ascent: i32,
    pub descent: i32,
    pub optical_ascent: i32,
    pub optical_descent: i32,
    pub optical_class: BaseOpticalClass,
    pub is_compound: bool,
    pub italic_corr: i32,
    pub prims: Vec<MathPrimitive>,
    pub atoms: Vec<RawAtomRecord>,
}

impl MathBox {
    /// Constructs an empty box calibrated to `em` twips.
    pub fn empty(em: i32) -> Self {
        let asc = (em * 55) / 100;
        let desc = (em * 15) / 100;
        Self {
            width: 0,
            ascent: asc,
            descent: desc,
            optical_ascent: (em * 52) / 100,
            optical_descent: (em * 10) / 100,
            optical_class: BaseOpticalClass::LowercaseXHeight,
            is_compound: false,
            italic_corr: 0,
            prims: Vec::new(),
            atoms: Vec::new(),
        }
    }

    /// Translates all primitives and hit-test atoms inside this box by `(dx, dy)`.
    pub fn translate(&mut self, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        for p in &mut self.prims {
            match p {
                MathPrimitive::Glyph { x, baseline_y, .. } => {
                    x.0 += dx;
                    baseline_y.0 += dy;
                }
                MathPrimitive::RuleRect { x, y, .. } => {
                    x.0 += dx;
                    y.0 += dy;
                }
                MathPrimitive::Polygon { points, .. } | MathPrimitive::Polyline { points, .. } => {
                    for pt in points {
                        pt.x.0 += dx;
                        pt.y.0 += dy;
                    }
                }
            }
        }
        for a in &mut self.atoms {
            a.min_x += dx;
            a.max_x += dx;
            a.min_y += dy;
            a.max_y += dy;
            for (cx, _) in &mut a.char_x_splits {
                cx.0 += dx;
            }
        }
    }

    /// Translates `child` by `(dx, dy)` and merges its geometry, metrics, and atoms into `self`.
    pub(crate) fn absorb(&mut self, mut child: MathBox, dx: i32, dy: i32) {
        child.translate(dx, dy);
        let child_top_ascent = child.ascent - dy;
        let child_bot_descent = child.descent + dy;
        if child_top_ascent > self.ascent {
            self.ascent = child_top_ascent;
        }
        if child_bot_descent > self.descent {
            self.descent = child_bot_descent;
        }
        let child_opt_asc = child.optical_ascent - dy;
        let child_opt_desc = child.optical_descent + dy;
        if child_opt_asc > self.optical_ascent {
            self.optical_ascent = child_opt_asc;
        }
        if child_opt_desc > self.optical_descent {
            self.optical_descent = child_opt_desc;
        }
        if dx + child.width > self.width {
            self.width = dx + child.width;
        }
        self.prims.extend(child.prims);
        self.atoms.extend(child.atoms);
    }

    /// Converts a `VectorMathPiece` into a `MathBox` marked as a compound vector operator.
    pub(crate) fn from_vector_piece(piece: VectorMathPiece) -> Self {
        Self {
            width: piece.width,
            ascent: piece.ascent,
            descent: piece.descent,
            optical_ascent: piece.ascent,
            optical_descent: piece.descent,
            optical_class: BaseOpticalClass::CompoundBox,
            is_compound: true,
            italic_corr: piece.italic_corr,
            prims: piece.primitives,
            atoms: Vec::new(),
        }
    }
}

/// Computes calibrated vertical shift-up for a superscript attached to `base`.
/// Uses optical height so lowercase x-height bases like `e` (`e^{iπ}+1=0`) receive
/// a compact `0.34..0.38 em` lift rather than floating at full font ascender height.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_superscript_shift_up(
    em: i32,
    base_ascent: i32,
    base_optical_ascent: i32,
    optical_class: BaseOpticalClass,
    is_compound: bool,
    display_style: bool,
    sup_descent: i32,
    profile: &MathConstantsProfile,
) -> i32 {
    let min_bottom = profile.scale_twip(profile.superscript_bottom_min, em);
    let prof_up = profile.scale_twip(profile.superscript_shift_up, em);
    let drop_max = profile.scale_twip(profile.superscript_baseline_drop_max, em);

    let base_shift = if is_compound || optical_class == BaseOpticalClass::CompoundBox {
        let compound_ref = (base_ascent - drop_max).max(prof_up + (em * 8) / 100);
        compound_ref.max((em * 42) / 100)
    } else {
        match optical_class {
            BaseOpticalClass::LowercaseXHeight | BaseOpticalClass::DescenderLower => {
                let target = if display_style {
                    (base_optical_ascent - (em * 14) / 100).clamp((em * 35) / 100, (em * 38) / 100)
                } else {
                    (base_optical_ascent - (em * 16) / 100).clamp((em * 34) / 100, (em * 37) / 100)
                };
                target.min(prof_up + (em * 3) / 100)
            }
            BaseOpticalClass::AscenderOrCap => {
                let target = (base_optical_ascent - (em * 28) / 100).max((em * 41) / 100);
                if display_style {
                    target.max((em * 43) / 100)
                } else {
                    target
                }
            }
            BaseOpticalClass::CompoundBox => (base_ascent - drop_max).max(prof_up),
        }
    };

    base_shift.max(min_bottom + sup_descent)
}

/// Computes calibrated vertical shift-down for a subscript attached to `base`.
pub(crate) fn compute_subscript_shift_down(
    em: i32,
    base_descent: i32,
    base_optical_descent: i32,
    is_compound: bool,
    sub_ascent: i32,
    profile: &MathConstantsProfile,
) -> i32 {
    let prof_dn = profile.scale_twip(profile.subscript_shift_down, em);
    let top_max = profile.scale_twip(profile.subscript_top_max, em);
    let drop_min = profile.scale_twip(profile.subscript_baseline_drop_min, em);

    let mut shift = prof_dn.max(sub_ascent - top_max);
    if is_compound {
        shift = shift.max(base_descent + drop_min);
    } else {
        shift = shift.max(base_optical_descent + (em * 10) / 100);
    }
    shift.max((em * 19) / 100)
}

/// Attaches optional subscript and superscript boxes to `base` with optical height calibration,
/// refined italic-correction kerning, sub/sup collision separation, and clean `space_after_script`.
pub(crate) fn attach_scripts_calibrated(
    em: i32,
    display_style: bool,
    profile: &MathConstantsProfile,
    mut base: MathBox,
    sub: Option<MathBox>,
    sup: Option<MathBox>,
) -> MathBox {
    let base_w = base.width;
    let ic = base.italic_corr;
    let sup_desc = sup.as_ref().map(|s| s.descent).unwrap_or(0);
    let sub_asc = sub.as_ref().map(|s| s.ascent).unwrap_or(0);

    let mut sup_shift_up = compute_superscript_shift_up(
        em,
        base.ascent,
        base.optical_ascent,
        base.optical_class,
        base.is_compound,
        display_style,
        sup_desc,
        profile,
    );
    let mut sub_shift_dn = compute_subscript_shift_down(
        em,
        base.descent,
        base.optical_descent,
        base.is_compound,
        sub_asc,
        profile,
    );

    if let (Some(sb), Some(sp)) = (&sub, &sup) {
        let min_gap = profile
            .scale_twip(profile.sub_superscript_gap_min, em)
            .max(profile.rule_thickness_twip(em) * 3);
        let sup_bottom_y = -sup_shift_up + sp.descent;
        let sub_top_y = sub_shift_dn - sb.ascent;
        let actual_gap = sub_top_y - sup_bottom_y;
        if actual_gap < min_gap {
            let deficit = min_gap - actual_gap;
            let max_sup_bot = profile.scale_twip(profile.superscript_bottom_max_with_subscript, em);
            let push_up = (max_sup_bot - (sup_shift_up - sp.descent)).clamp(0, deficit);
            sup_shift_up += push_up;
            sub_shift_dn += deficit - push_up;
        }
    }

    let pad_after = profile
        .scale_twip(profile.space_after_script, em)
        .max((em * 8) / 100);
    let sup_kern = if base.is_compound {
        ic
    } else {
        (ic * 60) / 100
    };
    let sub_kern = if base.is_compound {
        -(ic / 3)
    } else {
        -(ic * 25) / 100
    };

    let mut max_right = base_w;
    if let Some(sp) = sup {
        let sx = (base_w + sup_kern).max(base_w);
        max_right = max_right.max(sx + sp.width + pad_after);
        base.absorb(sp, sx, -sup_shift_up);
    }
    if let Some(sb) = sub {
        let sx = (base_w + sub_kern).max(base_w.saturating_sub((em * 6) / 100));
        max_right = max_right.max(sx + sb.width + pad_after);
        base.absorb(sb, sx, sub_shift_dn);
    }
    base.width = max_right;
    base.is_compound = true;
    base.optical_class = BaseOpticalClass::CompoundBox;
    base.italic_corr = 0;
    base
}

/// Builds a fraction box supporting `Bar`, `NoBar` (stack), `Skewed`, and `Linear` kinds.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_fraction_box(
    kind: FractionKind,
    em: i32,
    display_style: bool,
    profile: &MathConstantsProfile,
    color_hex: &str,
    mut num_box: MathBox,
    mut den_box: MathBox,
) -> MathBox {
    let axis_h = profile.axis_height_twip(em);
    let rule_t = profile.rule_thickness_twip(em);
    num_box.italic_corr = 0;
    den_box.italic_corr = 0;

    match kind {
        FractionKind::Bar => build_bar_or_stack_fraction(
            true,
            em,
            axis_h,
            rule_t,
            display_style,
            profile,
            color_hex,
            num_box,
            den_box,
        ),
        FractionKind::NoBar => build_bar_or_stack_fraction(
            false,
            em,
            axis_h,
            rule_t,
            display_style,
            profile,
            color_hex,
            num_box,
            den_box,
        ),
        FractionKind::Skewed => {
            build_skewed_fraction(em, axis_h, rule_t, profile, color_hex, num_box, den_box)
        }
        FractionKind::Linear => build_linear_fraction(em, rule_t, color_hex, num_box, den_box),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_bar_or_stack_fraction(
    draw_bar: bool,
    em: i32,
    axis_h: i32,
    rule_t: i32,
    display_style: bool,
    profile: &MathConstantsProfile,
    color_hex: &str,
    num_box: MathBox,
    den_box: MathBox,
) -> MathBox {
    let pad = (em * 12) / 100;
    let inner_w = num_box.width.max(den_box.width);
    let total_w = inner_w + pad * 2;
    let num_x = (total_w - num_box.width) / 2;
    let den_x = (total_w - den_box.width) / 2;

    let (num_min_up, den_min_dn, num_gap, den_gap) = if draw_bar {
        if display_style {
            (
                profile.scale_twip(profile.fraction_numerator_display_style_shift_up, em),
                profile.scale_twip(profile.fraction_denominator_display_style_shift_down, em),
                profile.scale_twip(profile.fraction_num_display_style_gap_min, em),
                profile.scale_twip(profile.fraction_denom_display_style_gap_min, em),
            )
        } else {
            (
                profile.scale_twip(profile.fraction_numerator_shift_up, em),
                profile.scale_twip(profile.fraction_denominator_shift_down, em),
                profile.scale_twip(profile.fraction_numerator_gap_min, em),
                profile.scale_twip(profile.fraction_denominator_gap_min, em),
            )
        }
    } else if display_style {
        (
            profile.scale_twip(profile.stack_top_display_style_shift_up, em),
            profile.scale_twip(profile.stack_bottom_display_style_shift_down, em),
            profile.scale_twip(profile.stack_display_style_gap_min, em) / 2,
            profile.scale_twip(profile.stack_display_style_gap_min, em) / 2,
        )
    } else {
        (
            profile.scale_twip(profile.stack_top_shift_up, em),
            profile.scale_twip(profile.stack_bottom_shift_down, em),
            profile.scale_twip(profile.stack_gap_min, em) / 2,
            profile.scale_twip(profile.stack_gap_min, em) / 2,
        )
    };

    let half_bar = if draw_bar { rule_t / 2 } else { 0 };
    let num_shift_up = (axis_h + half_bar + num_gap + num_box.descent).max(num_min_up);
    let den_shift_dn = (-axis_h + half_bar + den_gap + den_box.ascent).max(den_min_dn);

    let mut out = MathBox::empty(em);
    out.width = total_w;
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;
    if draw_bar {
        out.prims.push(MathPrimitive::RuleRect {
            x: Twip(pad / 2),
            y: Twip(-axis_h - rule_t / 2),
            w: Twip((total_w - pad).max(40)),
            h: Twip(rule_t),
            color_hex: color_hex.to_string(),
        });
    }
    out.absorb(num_box, num_x, -num_shift_up);
    out.absorb(den_box, den_x, den_shift_dn);
    out
}

fn build_skewed_fraction(
    em: i32,
    axis_h: i32,
    rule_t: i32,
    profile: &MathConstantsProfile,
    color_hex: &str,
    num_box: MathBox,
    den_box: MathBox,
) -> MathBox {
    let h_gap = profile
        .scale_twip(profile.skewed_fraction_horizontal_gap, em)
        .max((em * 18) / 100);
    let v_gap = profile
        .scale_twip(profile.skewed_fraction_vertical_gap, em)
        .max((em * 10) / 100);

    let mut out = MathBox::empty(em);
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;

    let num_y = -(v_gap + (em * 16) / 100);
    let den_y = v_gap + (em * 12) / 100;
    let num_w = num_box.width;
    out.absorb(num_box, 0, num_y);

    let slash_w = (em * 34) / 100;
    let slash_x0 = num_w + h_gap / 3;
    let slash_top_y = -axis_h - (em * 56) / 100;
    let slash_bot_y = -axis_h + (em * 46) / 100;
    out.prims.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(slash_x0 + slash_w, slash_top_y),
            PointTwip::new(slash_x0, slash_bot_y),
        ],
        stroke_twip: Twip(rule_t),
        color_hex: color_hex.to_string(),
    });
    let den_x = slash_x0 + (slash_w * 2) / 3 + h_gap / 3;
    out.absorb(den_box, den_x, den_y);
    out
}

fn build_linear_fraction(
    em: i32,
    rule_t: i32,
    color_hex: &str,
    num_box: MathBox,
    den_box: MathBox,
) -> MathBox {
    let mut out = MathBox::empty(em);
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;
    out.absorb(num_box, 0, 0);
    let slash_x = out.width + (em / 14);
    let slash_w = (em * 30) / 100;
    out.prims.push(MathPrimitive::Polyline {
        points: vec![
            PointTwip::new(slash_x + slash_w, -(em * 74) / 100),
            PointTwip::new(slash_x, (em * 22) / 100),
        ],
        stroke_twip: Twip(rule_t),
        color_hex: color_hex.to_string(),
    });
    let den_x = slash_x + slash_w + (em / 14);
    out.absorb(den_box, den_x, 0);
    out
}

/// Builds a stretched radical box (`m:rad`) with OpenType-`MATH` degree kerning and vinculum bar.
pub(crate) fn build_radical_box(
    em: i32,
    display_style: bool,
    profile: &MathConstantsProfile,
    color_hex: &str,
    rad_box: MathBox,
    deg_opt: Option<MathBox>,
) -> MathBox {
    let deg_w = deg_opt.as_ref().map(|d| d.width);
    let deg_desc = deg_opt.as_ref().map(|d| d.descent).unwrap_or(0);
    let surd = synthesize_radical_surd(
        rad_box.width,
        rad_box.ascent,
        rad_box.descent,
        deg_w,
        deg_desc,
        em,
        display_style,
        profile,
        color_hex,
    );
    let extra_asc = profile
        .scale_twip(profile.radical_extra_ascender, em)
        .max(12);
    let rule_t = profile
        .scale_twip(profile.radical_rule_thickness, em)
        .max(12);

    let mut out = MathBox::empty(em);
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;
    if let Some(deg_box) = deg_opt {
        out.absorb(deg_box, surd.degree_x, surd.degree_y);
    }
    out.prims.extend(surd.primitives);
    out.ascent = out.ascent.max(-surd.bar_top_y + extra_asc);
    out.descent = out.descent.max(surd.valley_y + rule_t);
    out.absorb(rad_box, surd.radicand_x, 0);
    out.width += (em * 10) / 100;
    out
}

/// Builds an n-ary operator (`m:nary`) with `UnderOver` or `SubSup` limits and body expression.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_nary_box(
    chr: char,
    lim_loc: LimitLocation,
    em: i32,
    display_style: bool,
    profile: &MathConstantsProfile,
    color_hex: &str,
    sub_opt: Option<MathBox>,
    sup_opt: Option<MathBox>,
    body_box: MathBox,
) -> MathBox {
    let piece = synthesize_nary_operator_vec(chr, em, display_style, profile, color_hex);
    let op_box = MathBox::from_vector_piece(piece);
    let use_under_over = lim_loc == LimitLocation::UnderOver && display_style;

    let mut op_with_limits = if use_under_over {
        attach_under_over_limits(em, profile, op_box, sub_opt, sup_opt)
    } else {
        attach_scripts_calibrated(em, display_style, profile, op_box, sub_opt, sup_opt)
    };

    let gap = (em * 16) / 100;
    let body_x = op_with_limits.width + gap;
    op_with_limits.absorb(body_box, body_x, 0);
    op_with_limits.is_compound = true;
    op_with_limits.optical_class = BaseOpticalClass::CompoundBox;
    op_with_limits
}

fn attach_under_over_limits(
    em: i32,
    profile: &MathConstantsProfile,
    op_box: MathBox,
    sub_opt: Option<MathBox>,
    sup_opt: Option<MathBox>,
) -> MathBox {
    let ic = op_box.italic_corr;
    let op_w = op_box.width;
    let op_top = -op_box.ascent;
    let op_bot = op_box.descent;
    let mut max_w = op_w;
    if let Some(sb) = &sub_opt {
        max_w = max_w.max(sb.width);
    }
    if let Some(sp) = &sup_opt {
        max_w = max_w.max(sp.width);
    }

    let mut out = MathBox::empty(em);
    out.width = max_w;
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;
    let op_x = (max_w - op_w) / 2;
    out.absorb(op_box, op_x, 0);

    let up_gap = profile
        .scale_twip(profile.upper_limit_gap_min, em)
        .max((em * 10) / 100);
    let up_rise = profile.scale_twip(profile.upper_limit_baseline_rise_min, em);
    let lo_gap = profile
        .scale_twip(profile.lower_limit_gap_min, em)
        .max((em * 12) / 100);
    let lo_drop = profile.scale_twip(profile.lower_limit_baseline_drop_min, em);

    if let Some(sp) = sup_opt {
        let sp_x = ((max_w - sp.width) / 2 + ic / 2).max(0);
        let sp_y = (op_top - up_gap - sp.descent).min(op_top - up_rise);
        out.absorb(sp, sp_x, sp_y);
    }
    if let Some(sb) = sub_opt {
        let sb_x = ((max_w - sb.width) / 2 - ic / 2).max(0);
        let sb_y = (op_bot + lo_gap + sb.ascent).max(op_bot + lo_drop - (em * 20) / 100);
        out.absorb(sb, sb_x, sb_y);
    }
    out
}

/// Builds a stretched delimiter container (`m:d`) centered symmetrically around the math axis.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_delimiter_box(
    beg_chr: Option<char>,
    end_chr: Option<char>,
    sep_chr: char,
    em: i32,
    profile: &MathConstantsProfile,
    color_hex: &str,
    elem_boxes: Vec<MathBox>,
) -> MathBox {
    let axis_h = profile.axis_height_twip(em);
    let rule_t = profile.rule_thickness_twip(em);
    let mut max_asc = (em * 62) / 100;
    let mut max_desc = (em * 18) / 100;
    for eb in &elem_boxes {
        max_asc = max_asc.max(eb.ascent);
        max_desc = max_desc.max(eb.descent);
    }

    let half_span = ((max_asc - axis_h).max(max_desc + axis_h) + (em * 8) / 100).max(em / 2);
    let top_y = -(axis_h + half_span);
    let bot_y = -axis_h + half_span;

    let mut out = MathBox::empty(em);
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;
    let mut cursor_x = 0i32;

    if let Some(bc) = beg_chr {
        let db = MathBox::from_vector_piece(synthesize_stretched_delimiter_vec(
            bc, top_y, bot_y, em, rule_t, color_hex,
        ));
        let dw = db.width;
        out.absorb(db, cursor_x, 0);
        cursor_x += dw + (em * 6) / 100;
    }

    for (i, eb) in elem_boxes.into_iter().enumerate() {
        if i > 0 {
            cursor_x += (em * 10) / 100;
            let sb = MathBox::from_vector_piece(synthesize_stretched_delimiter_vec(
                sep_chr, top_y, bot_y, em, rule_t, color_hex,
            ));
            let sw = sb.width;
            out.absorb(sb, cursor_x, 0);
            cursor_x += sw + (em * 10) / 100;
        }
        let ew = eb.width;
        out.absorb(eb, cursor_x, 0);
        cursor_x += ew;
    }

    if let Some(ec) = end_chr {
        cursor_x += (em * 6) / 100;
        let db = MathBox::from_vector_piece(synthesize_stretched_delimiter_vec(
            ec, top_y, bot_y, em, rule_t, color_hex,
        ));
        let dw = db.width;
        out.absorb(db, cursor_x, 0);
        cursor_x += dw;
    }
    out.width = cursor_x;
    out
}

/// Builds a wide or narrow math accent (`m:acc`) aligned to the optical top of `base_box`.
pub(crate) fn build_accent_box(
    chr: char,
    em: i32,
    profile: &MathConstantsProfile,
    color_hex: &str,
    mut base_box: MathBox,
) -> MathBox {
    let rule_t = profile.rule_thickness_twip(em);
    let w = base_box.width.max(em / 2);
    let accent_h = if base_box.is_compound {
        base_box.ascent
    } else {
        let base_lim = profile.scale_twip(profile.accent_base_height, em);
        base_box.optical_ascent.max(base_lim)
    };
    let skew = (base_box.italic_corr * 55) / 100;
    let x_l = ((w * 10) / 100 + skew).max(0);
    let x_r = ((w * 90) / 100 + skew).max(x_l + em / 3);
    let (acc_prims, extra_asc) =
        synthesize_accent_primitives(chr, x_l, x_r, -accent_h, em, rule_t, color_hex);
    base_box.prims.extend(acc_prims);
    base_box.ascent = base_box.ascent.max(accent_h + extra_asc);
    base_box.optical_ascent = base_box.ascent;
    base_box.width = base_box.width.max(x_r + (em * 4) / 100);
    base_box
}

/// Builds an overbar or underbar (`m:bar`) using OpenType-`MATH` bar gaps and rule thickness.
pub(crate) fn build_bar_box(
    pos_top: bool,
    em: i32,
    profile: &MathConstantsProfile,
    color_hex: &str,
    mut base_box: MathBox,
) -> MathBox {
    let w = base_box.width.max(40);
    if pos_top {
        let gap = profile.scale_twip(profile.overbar_vertical_gap, em).max(20);
        let rt = profile
            .scale_twip(profile.overbar_rule_thickness, em)
            .max(12);
        let extra = profile
            .scale_twip(profile.overbar_extra_ascender, em)
            .max(12);
        let top_ref = if base_box.is_compound {
            base_box.ascent
        } else {
            base_box.optical_ascent.max((em * 58) / 100)
        };
        let y = -top_ref - gap - rt;
        base_box.prims.push(MathPrimitive::RuleRect {
            x: Twip::ZERO,
            y: Twip(y),
            w: Twip(w),
            h: Twip(rt),
            color_hex: color_hex.to_string(),
        });
        base_box.ascent = base_box.ascent.max(-y + extra);
    } else {
        let gap = profile
            .scale_twip(profile.underbar_vertical_gap, em)
            .max(20);
        let rt = profile
            .scale_twip(profile.underbar_rule_thickness, em)
            .max(12);
        let extra = profile
            .scale_twip(profile.underbar_extra_descender, em)
            .max(12);
        let y = base_box.descent + gap;
        base_box.prims.push(MathPrimitive::RuleRect {
            x: Twip::ZERO,
            y: Twip(y),
            w: Twip(w),
            h: Twip(rt),
            color_hex: color_hex.to_string(),
        });
        base_box.descent = base_box.descent.max(y + rt + extra);
    }
    base_box.is_compound = true;
    base_box.optical_class = BaseOpticalClass::CompoundBox;
    base_box
}

/// Builds a pre-subscript / pre-superscript attachment (`m:sPre`) right-aligned before `base_box`.
pub(crate) fn build_pre_scripts_box(
    em: i32,
    display_style: bool,
    profile: &MathConstantsProfile,
    sub_opt: Option<MathBox>,
    sup_opt: Option<MathBox>,
    base_box: MathBox,
) -> MathBox {
    let pre_w = sub_opt
        .as_ref()
        .map(|s| s.width)
        .unwrap_or(0)
        .max(sup_opt.as_ref().map(|s| s.width).unwrap_or(0));
    let sup_desc = sup_opt.as_ref().map(|s| s.descent).unwrap_or(0);
    let sub_asc = sub_opt.as_ref().map(|s| s.ascent).unwrap_or(0);

    let sup_up = compute_superscript_shift_up(
        em,
        base_box.ascent,
        base_box.optical_ascent,
        base_box.optical_class,
        base_box.is_compound,
        display_style,
        sup_desc,
        profile,
    );
    let sub_dn = compute_subscript_shift_down(
        em,
        base_box.descent,
        base_box.optical_descent,
        base_box.is_compound,
        sub_asc,
        profile,
    );

    let mut out = MathBox::empty(em);
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;
    if let Some(sp) = sup_opt {
        let sx = (pre_w - sp.width).max(0);
        out.absorb(sp, sx, -sup_up);
    }
    if let Some(sb) = sub_opt {
        let sx = (pre_w - sb.width).max(0);
        out.absorb(sb, sx, sub_dn);
    }
    let gap = (em * 5) / 100;
    out.absorb(base_box, pre_w + gap, 0);
    out
}

/// Builds a function application (`m:func`) with TeX thin space (`3mu`) between function name and argument.
pub(crate) fn build_function_apply_box(em: i32, mut fn_box: MathBox, arg_box: MathBox) -> MathBox {
    let x_arg = fn_box.width + (em * 3) / 18;
    fn_box.absorb(arg_box, x_arg, 0);
    fn_box
}
