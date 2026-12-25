// SPDX-License-Identifier: MIT OR Apache-2.0
//! Recursive TeX / OpenType-Math box typesetter and vector math glyph synthesizer.

use crate::box_builders::{
    attach_scripts_calibrated, build_accent_box, build_bar_box, build_delimiter_box,
    build_fraction_box, build_function_apply_box, build_nary_box, build_pre_scripts_box,
    build_radical_box, MathBox, RawAtomRecord,
};
use crate::math_constants::run_optical_vertical_extents;
use crate::matrix_eqarr::{
    layout_border_box, layout_eqarr_rows, layout_group_chr_box, layout_limit_stack_box,
    layout_matrix_grid, layout_phantom_box, split_eqarr_row_columns,
};
use crate::*;
use docx4_units::{sin_cos_ooxml_60k_q16, AabbTwip, HalfPt, PointTwip, Twip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TeXAtomClass {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
}

struct TypesetCtx<'a> {
    oracle: &'a dyn MathMetricsOracle,
    profile: &'a MathConstantsProfile,
    base_font: &'a str,
    east_asia_font: &'a str,
    default_color: &'a str,
    base_size_hps: HalfPt,
    next_atom_id: u16,
    utf8_cursor: usize,
}

impl<'a> TypesetCtx<'a> {
    fn alloc_atom_id(&mut self) -> u16 {
        let id = self.next_atom_id;
        self.next_atom_id = (self.next_atom_id + 1).min(4095);
        id
    }

    fn size_at_depth(&self, script_depth: u8) -> HalfPt {
        self.profile
            .script_size_hps(self.base_size_hps, script_depth)
    }
}

/// Typesets a single `MathExpr` using TeX / OpenType-Math recursive box metrics and records
/// every structural & leaf sub-atom into an 8x8 `u64` bitboard spatial hit-test table.
pub fn layout_math_expr(
    expr: &MathExpr,
    display_mode: bool,
    base_size_hps: HalfPt,
    base_font: &str,
    east_asia_font: &str,
    default_color: &str,
    oracle: &dyn MathMetricsOracle,
) -> LaidOutMath {
    let profile = MathConstantsProfile::for_font_family(base_font);
    layout_math_expr_with_constants(
        expr,
        display_mode,
        base_size_hps,
        base_font,
        east_asia_font,
        default_color,
        oracle,
        &profile,
    )
}

/// Typesets a single `MathExpr` using an explicit OpenType `MathConstantsProfile`.
#[allow(clippy::too_many_arguments)]
pub fn layout_math_expr_with_constants(
    expr: &MathExpr,
    display_mode: bool,
    base_size_hps: HalfPt,
    base_font: &str,
    east_asia_font: &str,
    default_color: &str,
    oracle: &dyn MathMetricsOracle,
    profile: &MathConstantsProfile,
) -> LaidOutMath {
    let mut ctx = TypesetCtx {
        oracle,
        profile,
        base_font,
        east_asia_font,
        default_color,
        base_size_hps,
        next_atom_id: 0,
        utf8_cursor: 0,
    };

    let root_box = typeset_node_sequence(
        &mut ctx,
        &expr.nodes,
        0,
        display_mode,
        MathAtomRole::RootExpr,
        0,
    );

    let ascent = Twip(root_box.ascent.max(120));
    let descent = Twip(root_box.descent.max(40));
    let width = Twip(root_box.width.max(60));
    let domain_bounds =
        AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, width, Twip(ascent.0 + descent.0));
    let hit_atoms = build_sorted_hit_atoms(root_box.atoms, ascent, domain_bounds);

    LaidOutMath {
        display_mode,
        width,
        ascent,
        descent,
        domain_bounds,
        primitives: root_box.prims,
        hit_atoms,
    }
}

fn build_sorted_hit_atoms(
    raw_atoms: Vec<RawAtomRecord>,
    ascent: Twip,
    domain_bounds: AabbTwip,
) -> Vec<MathAtomHitBox> {
    let mut indexed_atoms: Vec<(usize, MathAtomHitBox)> = raw_atoms
        .into_iter()
        .enumerate()
        .map(|(orig_idx, raw)| {
            let bounds = AabbTwip {
                min_x: Twip(raw.min_x.max(0)),
                min_y: Twip((raw.min_y + ascent.0).max(0)),
                max_x: Twip(raw.max_x.max(raw.min_x + 20)),
                max_y: Twip((raw.max_y + ascent.0).max(raw.min_y + ascent.0 + 20)),
            };
            let grid_mask64 = bounds.inflate(Twip(24)).occupancy_mask_8x8(domain_bounds);
            (
                orig_idx,
                MathAtomHitBox {
                    atom_id: raw.atom_id,
                    role: raw.role,
                    depth: raw.depth,
                    utf8_start: raw.utf8_start,
                    utf8_end: raw.utf8_end,
                    text_preview: raw.text_preview,
                    bounds,
                    char_x_splits: raw.char_x_splits,
                    grid_mask64,
                },
            )
        })
        .collect();
    indexed_atoms.sort_by(|(idx_a, a), (idx_b, b)| {
        let ka = (a.depth, -a.bounds.area_i64(), *idx_a);
        let kb = (b.depth, -b.bounds.area_i64(), *idx_b);
        kb.cmp(&ka)
    });
    indexed_atoms.into_iter().map(|(_, hb)| hb).collect()
}

fn merge_optical_class(cur: BaseOpticalClass, next: BaseOpticalClass) -> BaseOpticalClass {
    match (cur, next) {
        (BaseOpticalClass::CompoundBox, _) | (_, BaseOpticalClass::CompoundBox) => {
            BaseOpticalClass::CompoundBox
        }
        (BaseOpticalClass::AscenderOrCap, _) | (_, BaseOpticalClass::AscenderOrCap) => {
            BaseOpticalClass::AscenderOrCap
        }
        (BaseOpticalClass::DescenderLower, _) | (_, BaseOpticalClass::DescenderLower) => {
            BaseOpticalClass::DescenderLower
        }
        _ => BaseOpticalClass::LowercaseXHeight,
    }
}

fn typeset_node_sequence(
    ctx: &mut TypesetCtx<'_>,
    nodes: &[MathNode],
    script_depth: u8,
    display_style: bool,
    container_role: MathAtomRole,
    tree_depth: u8,
) -> MathBox {
    let size_hps = ctx.size_at_depth(script_depth);
    let em = size_hps.to_twip().0;
    let slot_atom_id = ctx.alloc_atom_id();
    let utf8_start = ctx.utf8_cursor;

    if nodes.is_empty() {
        return build_empty_slot_box(em, slot_atom_id, container_role, tree_depth, utf8_start);
    }

    let mut out = MathBox::empty(em);
    out.optical_ascent = 0;
    out.optical_descent = 0;
    let mut prev_cls: Option<TeXAtomClass> = None;
    let mut preview_acc = String::new();

    if tree_depth >= MAX_OMML_DEPTH {
        return out;
    }
    for node in nodes {
        let (child_box, cur_cls, piece_txt) = typeset_single_node(
            ctx,
            node,
            script_depth,
            display_style,
            container_role,
            tree_depth.saturating_add(1),
        );
        if !piece_txt.is_empty() && preview_acc.len() < 48 {
            preview_acc.push_str(&piece_txt);
        }
        let effective_cls = resolve_binary_atom_class(prev_cls, cur_cls);
        let gap = prev_cls
            .map(|p| tex_inter_atom_space_twip(p, effective_cls, em, script_depth))
            .unwrap_or(0);
        let x_pos = out.width + gap;
        out.italic_corr = child_box.italic_corr;
        out.optical_class = merge_optical_class(out.optical_class, child_box.optical_class);
        out.is_compound |= child_box.is_compound;
        out.absorb(child_box, x_pos, 0);
        prev_cls = Some(effective_cls);
    }

    out.atoms.push(RawAtomRecord {
        atom_id: slot_atom_id,
        role: container_role,
        depth: tree_depth,
        utf8_start,
        utf8_end: ctx.utf8_cursor,
        text_preview: if preview_acc.is_empty() {
            container_role.label().to_string()
        } else {
            preview_acc
        },
        min_x: 0,
        min_y: -out.ascent,
        max_x: out.width.max(20),
        max_y: out.descent,
        char_x_splits: Vec::new(),
    });
    out
}

fn build_empty_slot_box(
    em: i32,
    atom_id: u16,
    role: MathAtomRole,
    depth: u8,
    utf8_start: usize,
) -> MathBox {
    let mut ph = MathBox::empty(em);
    ph.width = (em * 45) / 100;
    ph.atoms.push(RawAtomRecord {
        atom_id,
        role,
        depth,
        utf8_start,
        utf8_end: utf8_start,
        text_preview: format!("<{}>", role.label()),
        min_x: 0,
        min_y: -ph.ascent,
        max_x: ph.width,
        max_y: ph.descent,
        char_x_splits: Vec::new(),
    });
    ph
}

fn resolve_binary_atom_class(
    prev_cls: Option<TeXAtomClass>,
    cur_cls: TeXAtomClass,
) -> TeXAtomClass {
    if cur_cls != TeXAtomClass::Bin {
        return cur_cls;
    }
    match prev_cls {
        None
        | Some(
            TeXAtomClass::Bin
            | TeXAtomClass::Op
            | TeXAtomClass::Rel
            | TeXAtomClass::Open
            | TeXAtomClass::Punct,
        ) => TeXAtomClass::Ord,
        _ => TeXAtomClass::Bin,
    }
}

fn tex_inter_atom_space_twip(
    left: TeXAtomClass,
    right: TeXAtomClass,
    em: i32,
    script_depth: u8,
) -> i32 {
    let thin = (em * 3) / 18;
    let med = (em * 4) / 18;
    let thick = (em * 5) / 18;

    if script_depth > 0 {
        return match (left, right) {
            (TeXAtomClass::Op, TeXAtomClass::Ord) | (TeXAtomClass::Ord, TeXAtomClass::Op) => {
                thin / 2
            }
            _ => 0,
        };
    }

    match (left, right) {
        (_, TeXAtomClass::Rel) | (TeXAtomClass::Rel, _) => {
            if left == TeXAtomClass::Open || right == TeXAtomClass::Close {
                0
            } else {
                thick
            }
        }
        (_, TeXAtomClass::Bin) | (TeXAtomClass::Bin, _) => med,
        (TeXAtomClass::Punct, _) => thin,
        (TeXAtomClass::Op, TeXAtomClass::Ord | TeXAtomClass::Op) => thin,
        (TeXAtomClass::Ord | TeXAtomClass::Close, TeXAtomClass::Op) => thin,
        _ => 0,
    }
}

fn typeset_single_node(
    ctx: &mut TypesetCtx<'_>,
    node: &MathNode,
    script_depth: u8,
    display_style: bool,
    inherited_role: MathAtomRole,
    tree_depth: u8,
) -> (MathBox, TeXAtomClass, String) {
    let size_hps = ctx.size_at_depth(script_depth);
    let em = size_hps.to_twip().0;
    let axis_h = ctx.profile.axis_height_twip(em);

    match node {
        MathNode::Run(r) => typeset_math_run(ctx, r, size_hps, inherited_role, tree_depth),
        MathNode::Fraction { kind, num, den } => {
            let next_depth = if display_style {
                script_depth
            } else {
                (script_depth + 1).min(2)
            };
            let nb = typeset_node_sequence(
                ctx,
                num,
                next_depth,
                false,
                MathAtomRole::Numerator,
                tree_depth,
            );
            let db = typeset_node_sequence(
                ctx,
                den,
                next_depth,
                false,
                MathAtomRole::Denominator,
                tree_depth,
            );
            let bx = build_fraction_box(
                *kind,
                em,
                display_style,
                ctx.profile,
                ctx.default_color,
                nb,
                db,
            );
            (bx, TeXAtomClass::Ord, "frac".to_string())
        }
        MathNode::Radical {
            hide_degree,
            degree,
            radicand,
        } => {
            let rb = typeset_node_sequence(
                ctx,
                radicand,
                script_depth,
                display_style,
                MathAtomRole::Radicand,
                tree_depth,
            );
            let deg = if !*hide_degree && !degree.is_empty() {
                Some(typeset_node_sequence(
                    ctx,
                    degree,
                    2,
                    false,
                    MathAtomRole::Degree,
                    tree_depth,
                ))
            } else {
                None
            };
            let bx = build_radical_box(em, display_style, ctx.profile, ctx.default_color, rb, deg);
            (bx, TeXAtomClass::Ord, "√".to_string())
        }
        MathNode::Superscript { base, sup } => {
            let bb = typeset_node_sequence(
                ctx,
                base,
                script_depth,
                display_style,
                MathAtomRole::Base,
                tree_depth,
            );
            let sb = typeset_node_sequence(
                ctx,
                sup,
                (script_depth + 1).min(2),
                false,
                MathAtomRole::Superscript,
                tree_depth,
            );
            (
                attach_scripts_calibrated(em, display_style, ctx.profile, bb, None, Some(sb)),
                TeXAtomClass::Ord,
                "^".to_string(),
            )
        }
        MathNode::Subscript { base, sub } => {
            let bb = typeset_node_sequence(
                ctx,
                base,
                script_depth,
                display_style,
                MathAtomRole::Base,
                tree_depth,
            );
            let sb = typeset_node_sequence(
                ctx,
                sub,
                (script_depth + 1).min(2),
                false,
                MathAtomRole::Subscript,
                tree_depth,
            );
            (
                attach_scripts_calibrated(em, display_style, ctx.profile, bb, Some(sb), None),
                TeXAtomClass::Ord,
                "_".to_string(),
            )
        }
        MathNode::SubSuperscript { base, sub, sup } => {
            let bb = typeset_node_sequence(
                ctx,
                base,
                script_depth,
                display_style,
                MathAtomRole::Base,
                tree_depth,
            );
            let sub_b = typeset_node_sequence(
                ctx,
                sub,
                (script_depth + 1).min(2),
                false,
                MathAtomRole::Subscript,
                tree_depth,
            );
            let sup_b = typeset_node_sequence(
                ctx,
                sup,
                (script_depth + 1).min(2),
                false,
                MathAtomRole::Superscript,
                tree_depth,
            );
            (
                attach_scripts_calibrated(
                    em,
                    display_style,
                    ctx.profile,
                    bb,
                    Some(sub_b),
                    Some(sup_b),
                ),
                TeXAtomClass::Ord,
                "_^".to_string(),
            )
        }
        MathNode::PreSubSuperscript { sub, sup, base } => typeset_prescripts_node(
            ctx,
            sub,
            sup,
            base,
            script_depth,
            display_style,
            tree_depth,
            em,
        ),
        MathNode::Nary {
            chr,
            lim_loc,
            hide_sub,
            hide_sup,
            sub,
            sup,
            body,
        } => typeset_nary_node(
            ctx,
            *chr,
            *lim_loc,
            *hide_sub,
            *hide_sup,
            sub,
            sup,
            body,
            script_depth,
            display_style,
            tree_depth,
            em,
        ),
        MathNode::Delimiter {
            beg_chr,
            end_chr,
            sep_chr,
            elements,
        } => typeset_delimiter_node(
            ctx,
            *beg_chr,
            *end_chr,
            *sep_chr,
            elements,
            script_depth,
            display_style,
            tree_depth,
            em,
        ),
        MathNode::Matrix { rows } => typeset_matrix_node(
            ctx,
            &MatrixProperties::default(),
            rows,
            script_depth,
            display_style,
            tree_depth,
            em,
            axis_h,
        ),
        MathNode::MatrixStyled { props, rows } => typeset_matrix_node(
            ctx,
            props,
            rows,
            script_depth,
            display_style,
            tree_depth,
            em,
            axis_h,
        ),
        MathNode::Accent { chr, base } => {
            let bb = typeset_node_sequence(
                ctx,
                base,
                script_depth,
                display_style,
                MathAtomRole::AccentBase,
                tree_depth,
            );
            (
                build_accent_box(*chr, em, ctx.profile, ctx.default_color, bb),
                TeXAtomClass::Ord,
                chr.to_string(),
            )
        }
        MathNode::Bar { pos_top, base } => {
            let bb = typeset_node_sequence(
                ctx,
                base,
                script_depth,
                display_style,
                MathAtomRole::AccentBase,
                tree_depth,
            );
            (
                build_bar_box(*pos_top, em, ctx.profile, ctx.default_color, bb),
                TeXAtomClass::Ord,
                "bar".to_string(),
            )
        }
        MathNode::FunctionApply { func_name, arg } => {
            let fb = typeset_node_sequence(
                ctx,
                func_name,
                script_depth,
                display_style,
                MathAtomRole::FunctionName,
                tree_depth,
            );
            let ab = typeset_node_sequence(
                ctx,
                arg,
                script_depth,
                display_style,
                MathAtomRole::Base,
                tree_depth,
            );
            (
                build_function_apply_box(em, fb, ab),
                TeXAtomClass::Ord,
                "fn".to_string(),
            )
        }
        MathNode::EqArray { rows } => typeset_eqarr_node(
            ctx,
            &EqArrayProperties::default(),
            rows,
            script_depth,
            display_style,
            tree_depth,
            em,
            axis_h,
        ),
        MathNode::EqArrayStyled { props, rows } => typeset_eqarr_node(
            ctx,
            props,
            rows,
            script_depth,
            display_style,
            tree_depth,
            em,
            axis_h,
        ),
        MathNode::Phantom { props, body } => {
            let inner = typeset_node_sequence(
                ctx,
                body,
                script_depth,
                display_style,
                inherited_role,
                tree_depth,
            );
            (
                layout_phantom_box(*props, inner),
                TeXAtomClass::Ord,
                String::new(),
            )
        }
        MathNode::BorderBox { props, body } => {
            let inner = typeset_node_sequence(
                ctx,
                body,
                script_depth,
                display_style,
                inherited_role,
                tree_depth,
            );
            (
                layout_border_box(em, ctx.profile, ctx.default_color, *props, inner),
                TeXAtomClass::Ord,
                "box".to_string(),
            )
        }
        MathNode::GroupChr { props, base } => {
            let bb = typeset_node_sequence(
                ctx,
                base,
                script_depth,
                display_style,
                MathAtomRole::AccentBase,
                tree_depth,
            );
            (
                layout_group_chr_box(em, ctx.profile, ctx.default_color, *props, bb),
                TeXAtomClass::Ord,
                props.chr.to_string(),
            )
        }
        MathNode::LimitLower { base, lim } => {
            let bb = typeset_node_sequence(
                ctx,
                base,
                script_depth,
                display_style,
                MathAtomRole::Base,
                tree_depth,
            );
            let lb = typeset_node_sequence(
                ctx,
                lim,
                (script_depth + 1).min(2),
                false,
                MathAtomRole::LimitLower,
                tree_depth,
            );
            (
                layout_limit_stack_box(false, em, ctx.profile, bb, lb),
                TeXAtomClass::Op,
                "lim".to_string(),
            )
        }
        MathNode::LimitUpper { base, lim } => {
            let bb = typeset_node_sequence(
                ctx,
                base,
                script_depth,
                display_style,
                MathAtomRole::Base,
                tree_depth,
            );
            let lb = typeset_node_sequence(
                ctx,
                lim,
                (script_depth + 1).min(2),
                false,
                MathAtomRole::LimitUpper,
                tree_depth,
            );
            (
                layout_limit_stack_box(true, em, ctx.profile, bb, lb),
                TeXAtomClass::Op,
                "lim".to_string(),
            )
        }
        MathNode::GroupBox { body } => (
            typeset_node_sequence(
                ctx,
                body,
                script_depth,
                display_style,
                inherited_role,
                tree_depth,
            ),
            TeXAtomClass::Ord,
            String::new(),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn typeset_prescripts_node(
    ctx: &mut TypesetCtx<'_>,
    sub: &[MathNode],
    sup: &[MathNode],
    base: &[MathNode],
    script_depth: u8,
    display_style: bool,
    tree_depth: u8,
    em: i32,
) -> (MathBox, TeXAtomClass, String) {
    let sub_opt = if sub.is_empty() {
        None
    } else {
        Some(typeset_node_sequence(
            ctx,
            sub,
            (script_depth + 1).min(2),
            false,
            MathAtomRole::Subscript,
            tree_depth,
        ))
    };
    let sup_opt = if sup.is_empty() {
        None
    } else {
        Some(typeset_node_sequence(
            ctx,
            sup,
            (script_depth + 1).min(2),
            false,
            MathAtomRole::Superscript,
            tree_depth,
        ))
    };
    let base_box = typeset_node_sequence(
        ctx,
        base,
        script_depth,
        display_style,
        MathAtomRole::Base,
        tree_depth,
    );
    let bx = build_pre_scripts_box(em, display_style, ctx.profile, sub_opt, sup_opt, base_box);
    (bx, TeXAtomClass::Ord, "pre".to_string())
}

#[allow(clippy::too_many_arguments)]
fn typeset_nary_node(
    ctx: &mut TypesetCtx<'_>,
    chr: char,
    lim_loc: LimitLocation,
    hide_sub: bool,
    hide_sup: bool,
    sub: &[MathNode],
    sup: &[MathNode],
    body: &[MathNode],
    script_depth: u8,
    display_style: bool,
    tree_depth: u8,
    em: i32,
) -> (MathBox, TeXAtomClass, String) {
    let sub_opt = if !hide_sub && !sub.is_empty() {
        Some(typeset_node_sequence(
            ctx,
            sub,
            (script_depth + 1).min(2),
            false,
            MathAtomRole::LimitLower,
            tree_depth,
        ))
    } else {
        None
    };
    let sup_opt = if !hide_sup && !sup.is_empty() {
        Some(typeset_node_sequence(
            ctx,
            sup,
            (script_depth + 1).min(2),
            false,
            MathAtomRole::LimitUpper,
            tree_depth,
        ))
    } else {
        None
    };
    let body_box = typeset_node_sequence(
        ctx,
        body,
        script_depth,
        display_style,
        MathAtomRole::NaryBody,
        tree_depth,
    );
    let bx = build_nary_box(
        chr,
        lim_loc,
        em,
        display_style,
        ctx.profile,
        ctx.default_color,
        sub_opt,
        sup_opt,
        body_box,
    );
    (bx, TeXAtomClass::Op, chr.to_string())
}

#[allow(clippy::too_many_arguments)]
fn typeset_delimiter_node(
    ctx: &mut TypesetCtx<'_>,
    beg_chr: Option<char>,
    end_chr: Option<char>,
    sep_chr: char,
    elements: &[Vec<MathNode>],
    script_depth: u8,
    display_style: bool,
    tree_depth: u8,
    em: i32,
) -> (MathBox, TeXAtomClass, String) {
    let elem_boxes: Vec<MathBox> = if elements.is_empty() {
        vec![typeset_node_sequence(
            ctx,
            &[],
            script_depth,
            display_style,
            MathAtomRole::DelimiterBody,
            tree_depth,
        )]
    } else {
        elements
            .iter()
            .map(|el| {
                typeset_node_sequence(
                    ctx,
                    el,
                    script_depth,
                    display_style,
                    MathAtomRole::DelimiterBody,
                    tree_depth,
                )
            })
            .collect()
    };
    let bx = build_delimiter_box(
        beg_chr,
        end_chr,
        sep_chr,
        em,
        ctx.profile,
        ctx.default_color,
        elem_boxes,
    );
    (bx, TeXAtomClass::Ord, "()".to_string())
}

#[allow(clippy::too_many_arguments)]
fn typeset_matrix_node(
    ctx: &mut TypesetCtx<'_>,
    props: &MatrixProperties,
    rows: &[Vec<Vec<MathNode>>],
    script_depth: u8,
    display_style: bool,
    tree_depth: u8,
    em: i32,
    axis_h: i32,
) -> (MathBox, TeXAtomClass, String) {
    if rows.is_empty() {
        return (MathBox::empty(em), TeXAtomClass::Ord, "matrix".to_string());
    }
    let num_cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
    let cell_depth = if display_style {
        script_depth
    } else {
        (script_depth + 1).min(2)
    };
    let mut grid = Vec::with_capacity(rows.len());
    for row in rows {
        let mut rboxes = Vec::with_capacity(num_cols);
        for ci in 0..num_cols {
            let cell = row.get(ci).map(|v| v.as_slice()).unwrap_or(&[]);
            rboxes.push(typeset_node_sequence(
                ctx,
                cell,
                cell_depth,
                false,
                MathAtomRole::MatrixCell,
                tree_depth,
            ));
        }
        grid.push(rboxes);
    }
    (
        layout_matrix_grid(em, axis_h, props, grid),
        TeXAtomClass::Ord,
        "matrix".to_string(),
    )
}

#[allow(clippy::too_many_arguments)]
fn typeset_eqarr_node(
    ctx: &mut TypesetCtx<'_>,
    props: &EqArrayProperties,
    rows: &[Vec<MathNode>],
    script_depth: u8,
    display_style: bool,
    tree_depth: u8,
    em: i32,
    axis_h: i32,
) -> (MathBox, TeXAtomClass, String) {
    if rows.is_empty() {
        return (MathBox::empty(em), TeXAtomClass::Ord, "eqArr".to_string());
    }
    let mut laid_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let (cols, eq_num) = split_eqarr_row_columns(row);
        let col_boxes: Vec<MathBox> = cols
            .iter()
            .map(|c| {
                typeset_node_sequence(
                    ctx,
                    c,
                    script_depth,
                    display_style,
                    MathAtomRole::Base,
                    tree_depth,
                )
            })
            .collect();
        let num_box = eq_num.map(|n| {
            typeset_node_sequence(ctx, &n, script_depth, false, MathAtomRole::Base, tree_depth)
        });
        laid_rows.push((col_boxes, num_box));
    }
    (
        layout_eqarr_rows(em, axis_h, props, laid_rows),
        TeXAtomClass::Ord,
        "eqArr".to_string(),
    )
}

fn typeset_math_run(
    ctx: &mut TypesetCtx<'_>,
    r: &MathRun,
    default_hps: HalfPt,
    inherited_role: MathAtomRole,
    tree_depth: u8,
) -> (MathBox, TeXAtomClass, String) {
    let eff_hps = r.size_hps.unwrap_or(default_hps);
    let em = eff_hps.to_twip().0;
    let color = r
        .color_hex
        .clone()
        .unwrap_or_else(|| ctx.default_color.to_string());

    let trimmed = r.text.trim();
    let is_known_upright_fn = matches!(
        trimmed,
        "sin"
            | "cos"
            | "tan"
            | "cot"
            | "sec"
            | "csc"
            | "sinh"
            | "cosh"
            | "tanh"
            | "log"
            | "ln"
            | "lg"
            | "exp"
            | "lim"
            | "sup"
            | "inf"
            | "max"
            | "min"
            | "arg"
            | "det"
            | "dim"
            | "gcd"
            | "ker"
            | "mod"
            | "Pr"
    );

    let (asc, desc) = ctx
        .oracle
        .vertical_ascent_descent_twip(ctx.base_font, false, eff_hps);
    let (opt_asc, opt_desc, opt_cls) = run_optical_vertical_extents(&r.text, em);
    let mut b = MathBox {
        width: 0,
        ascent: asc.0.max((em * 65) / 100),
        descent: desc.0.max((em * 18) / 100),
        optical_ascent: opt_asc,
        optical_descent: opt_desc,
        optical_class: opt_cls,
        is_compound: false,
        italic_corr: 0,
        prims: Vec::new(),
        atoms: Vec::new(),
    };

    let atom_id = ctx.alloc_atom_id();
    let utf8_start = ctx.utf8_cursor;
    let mut char_splits = Vec::new();
    let mut last_cls = if is_known_upright_fn {
        TeXAtomClass::Op
    } else {
        TeXAtomClass::Ord
    };
    let mut last_italic = false;

    for ch in r.text.chars() {
        let norm_ch = if !r.normal_text && ch == '-' {
            '−'
        } else {
            ch
        };
        let cls = classify_math_char(norm_ch, is_known_upright_fn);
        last_cls = cls;

        let (bold, italic) = match r.style_variant {
            MathStyleVariant::Plain => (false, false),
            MathStyleVariant::Bold => (true, false),
            MathStyleVariant::Italic => (false, true),
            MathStyleVariant::BoldItalic => (true, true),
            MathStyleVariant::AutoMathItalic => {
                if r.normal_text
                    || is_known_upright_fn
                    || inherited_role == MathAtomRole::FunctionName
                {
                    (false, false)
                } else {
                    (false, should_auto_italicize_math_char(norm_ch))
                }
            }
        };
        last_italic = italic;

        let is_cjk = ('\u{AC00}'..='\u{D7AF}').contains(&norm_ch)
            || ('\u{3130}'..='\u{318F}').contains(&norm_ch)
            || ('\u{4E00}'..='\u{9FFF}').contains(&norm_ch);
        let ff = if is_cjk {
            ctx.east_asia_font
        } else {
            ctx.base_font
        };

        let c_len = ch.len_utf8();
        ctx.utf8_cursor += c_len;

        if !ctx.oracle.has_glyph(ff, bold, norm_ch)
            && synthesize_vector_math_symbol(&mut b, norm_ch, em, &color)
        {
            char_splits.push((Twip(b.width), ctx.utf8_cursor));
            continue;
        }

        let adv = ctx.oracle.glyph_advance_twip(ff, bold, norm_ch, eff_hps);
        b.prims.push(MathPrimitive::Glyph {
            ch: norm_ch,
            font_family: ff.to_string(),
            size_hps: eff_hps,
            bold,
            italic,
            color_hex: color.clone(),
            x: Twip(b.width),
            baseline_y: Twip::ZERO,
            advance: adv,
        });
        b.width += adv.0;
        char_splits.push((Twip(b.width), ctx.utf8_cursor));
    }

    if last_italic {
        b.italic_corr = (em * 9) / 100;
    }

    let leaf_role = if matches!(
        last_cls,
        TeXAtomClass::Bin | TeXAtomClass::Rel | TeXAtomClass::Op
    ) && r.text.chars().count() == 1
    {
        MathAtomRole::Operator
    } else if is_known_upright_fn {
        MathAtomRole::FunctionName
    } else {
        inherited_role
    };

    b.atoms.push(RawAtomRecord {
        atom_id,
        role: leaf_role,
        depth: tree_depth.saturating_add(1),
        utf8_start,
        utf8_end: ctx.utf8_cursor,
        text_preview: r.text.clone(),
        min_x: 0,
        min_y: -b.ascent,
        max_x: b.width.max(20),
        max_y: b.descent,
        char_x_splits: char_splits,
    });

    (b, last_cls, r.text.clone())
}

fn should_auto_italicize_math_char(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ('\u{03B1}'..='\u{03C9}').contains(&ch) || ch == '∂'
}

fn classify_math_char(ch: char, is_upright_fn: bool) -> TeXAtomClass {
    if is_upright_fn {
        return TeXAtomClass::Op;
    }
    match ch {
        '+' | '−' | '-' | '×' | '÷' | '±' | '∓' | '·' | '⋅' | '∪' | '∩' | '⊕' | '⊗' => {
            TeXAtomClass::Bin
        }
        '=' | '≠' | '<' | '>' | '≤' | '≥' | '≈' | '≡' | '∼' | '∈' | '∉' | '⊂' | '⊆' | '→' | '←'
        | '↔' | '⇒' | '⇔' | '∝' => TeXAtomClass::Rel,
        '(' | '[' | '{' | '⟨' => TeXAtomClass::Open,
        ')' | ']' | '}' | '⟩' => TeXAtomClass::Close,
        ',' | ';' | ':' => TeXAtomClass::Punct,
        '∑' | '∏' | '∫' | '∬' | '∮' => TeXAtomClass::Op,
        _ => TeXAtomClass::Ord,
    }
}

/// Vector fallback for mathematical operators (`≤`, `≥`, `≠`, `≈`, `→`, `⇒`, `∞`, `±`, `−`, `×`) when a basic Latin TTF lacks extended math codepoints.
fn synthesize_vector_math_symbol(b: &mut MathBox, ch: char, em: i32, color: &str) -> bool {
    let sw = ((em * 6) / 100).max(13);
    let w = (em * 60) / 100;
    let axis = (em * 26) / 100;
    let x0 = b.width + (em * 7) / 100;
    let x1 = b.width + w - (em * 7) / 100;
    let xm = (x0 + x1) / 2;

    match ch {
        '−' => {
            b.prims.push(MathPrimitive::RuleRect {
                x: Twip(x0),
                y: Twip(-axis - sw / 2),
                w: Twip((x1 - x0).max(30)),
                h: Twip(sw),
                color_hex: color.to_string(),
            });
            b.width += w;
            true
        }
        '±' => {
            let half = (x1 - x0) / 2;
            b.prims.push(MathPrimitive::RuleRect {
                x: Twip(x0),
                y: Twip(-axis - half / 2 - sw / 2),
                w: Twip(x1 - x0),
                h: Twip(sw),
                color_hex: color.to_string(),
            });
            b.prims.push(MathPrimitive::RuleRect {
                x: Twip(xm - sw / 2),
                y: Twip(-axis - half - sw / 2),
                w: Twip(sw),
                h: Twip(half * 2 - sw),
                color_hex: color.to_string(),
            });
            b.prims.push(MathPrimitive::RuleRect {
                x: Twip(x0),
                y: Twip(-axis + half / 2 + sw),
                w: Twip(x1 - x0),
                h: Twip(sw),
                color_hex: color.to_string(),
            });
            b.width += w;
            true
        }
        '≠' => {
            let d = (em * 10) / 100;
            for dy in [-d, d] {
                b.prims.push(MathPrimitive::RuleRect {
                    x: Twip(x0),
                    y: Twip(-axis + dy - sw / 2),
                    w: Twip(x1 - x0),
                    h: Twip(sw),
                    color_hex: color.to_string(),
                });
            }
            b.prims.push(MathPrimitive::Polyline {
                points: vec![
                    PointTwip::new(x1 - (em * 8) / 100, -axis - d * 2 - sw),
                    PointTwip::new(x0 + (em * 8) / 100, -axis + d * 2 + sw),
                ],
                stroke_twip: Twip(sw),
                color_hex: color.to_string(),
            });
            b.width += w;
            true
        }
        '≤' | '≥' => {
            let h = (em * 18) / 100;
            let pts = if ch == '≤' {
                vec![
                    PointTwip::new(x1, -axis - h - sw),
                    PointTwip::new(x0, -axis - sw),
                    PointTwip::new(x1, -axis + h - sw),
                ]
            } else {
                vec![
                    PointTwip::new(x0, -axis - h - sw),
                    PointTwip::new(x1, -axis - sw),
                    PointTwip::new(x0, -axis + h - sw),
                ]
            };
            b.prims.push(MathPrimitive::Polyline {
                points: pts,
                stroke_twip: Twip(sw),
                color_hex: color.to_string(),
            });
            b.prims.push(MathPrimitive::RuleRect {
                x: Twip(x0),
                y: Twip(-axis + h + sw),
                w: Twip(x1 - x0),
                h: Twip(sw),
                color_hex: color.to_string(),
            });
            b.width += w;
            true
        }
        '→' => {
            let ah = (em * 15) / 100;
            b.prims.push(MathPrimitive::Polyline {
                points: vec![PointTwip::new(x0, -axis), PointTwip::new(x1, -axis)],
                stroke_twip: Twip(sw),
                color_hex: color.to_string(),
            });
            b.prims.push(MathPrimitive::Polyline {
                points: vec![
                    PointTwip::new(x1 - ah, -axis - ah),
                    PointTwip::new(x1, -axis),
                    PointTwip::new(x1 - ah, -axis + ah),
                ],
                stroke_twip: Twip(sw),
                color_hex: color.to_string(),
            });
            b.width += w;
            true
        }
        '∞' => {
            let r = (em * 14) / 100;
            let mut left_loop = Vec::with_capacity(17);
            let mut right_loop = Vec::with_capacity(17);
            for k in 0..=16 {
                let (s, c) = sin_cos_ooxml_60k_q16((k as i64) * 360 * 60_000 / 16);
                let dx = ((r as i64 * c) >> 16) as i32;
                let dy = ((r as i64 * s * 85 / 100) >> 16) as i32;
                left_loop.push(PointTwip::new(xm - r + dx, -axis + dy));
                right_loop.push(PointTwip::new(xm + r + dx, -axis + dy));
            }
            b.prims.push(MathPrimitive::Polyline {
                points: left_loop,
                stroke_twip: Twip(sw),
                color_hex: color.to_string(),
            });
            b.prims.push(MathPrimitive::Polyline {
                points: right_loop,
                stroke_twip: Twip(sw),
                color_hex: color.to_string(),
            });
            b.width += w + r;
            true
        }
        _ => false,
    }
}

pub fn convert_unicodemath_roundtrip(linear: &str) -> String {
    let expr = crate::unicodemath::parse_unicodemath_to_omml(linear);
    crate::unicodemath::format_omml_to_unicodemath(&expr)
}
