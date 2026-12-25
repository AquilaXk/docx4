// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 §22.1.2 display equation line-breaking and multi-line wrapping engine.
//! Implements Knuth-style operator-priority penalty DP over top-level `MathExpr` atoms,
//! binary-operator duplication (`before` / `after` / `repeat`), relation-aligned continuation
//! indents, and full hit-test atom coordinate remapping.

use docx4_units::{AabbTwip, HalfPt, Twip};

use crate::math_constants::MathConstantsProfile;
use crate::{
    layout_math_expr_with_constants, LaidOutMath, MathAtomHitBox, MathExpr, MathMetricsOracle,
    MathNode, MathPrimitive,
};

/// ECMA-376 `<m:brkBin>` placement rule for binary operators at line breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BreakBinaryPlacement {
    #[default]
    Before,
    After,
    Repeat,
}

/// Configuration for automatic multi-line equation wrapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathLineBreakOptions {
    pub max_width: Twip,
    pub break_bin: BreakBinaryPlacement,
    pub continuation_indent: Twip,
    pub align_to_first_relation: bool,
    pub line_gap_twip: Twip,
    pub max_lines: usize,
}

impl Default for MathLineBreakOptions {
    fn default() -> Self {
        Self {
            max_width: Twip(8640),
            break_bin: BreakBinaryPlacement::Before,
            continuation_indent: Twip(720),
            align_to_first_relation: true,
            line_gap_twip: Twip(140),
            max_lines: 32,
        }
    }
}

/// Classification of top-level mathematical break opportunity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakOpportunityKind {
    None,
    Relation,
    BinaryOp,
    Punctuation,
    ExplicitBreak,
}

/// A single measured atom slice at top level of a `MathExpr`.
#[derive(Debug, Clone)]
struct MeasuredTopAtom {
    width: i32,
    break_kind: BreakOpportunityKind,
    base_penalty: i64,
}

/// One wrapped line produced by `layout_math_expr_wrapped`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedMathLine {
    pub line_index: usize,
    pub indent_x: Twip,
    pub baseline_y: Twip,
    pub layout: LaidOutMath,
}

/// Multi-line wrapped equation layout containing per-line boxes and a merged composite `LaidOutMath`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedMathLayout {
    pub lines: Vec<WrappedMathLine>,
    pub merged: LaidOutMath,
    pub did_wrap: bool,
}

/// Classifies the break opportunity offered by a single `MathNode`.
pub(crate) fn classify_node_break_opportunity(node: &MathNode) -> (BreakOpportunityKind, i64) {
    let MathNode::Run(r) = node else {
        return (BreakOpportunityKind::None, 10_000);
    };
    let trimmed = r.text.trim();
    if trimmed.is_empty() {
        return (BreakOpportunityKind::None, 10_000);
    }
    let first = trimmed.chars().next().unwrap_or(' ');
    if is_relation_char(first) {
        (BreakOpportunityKind::Relation, 50)
    } else if is_binary_op_char(first) {
        (BreakOpportunityKind::BinaryOp, 180)
    } else if matches!(first, ',' | ';') {
        (BreakOpportunityKind::Punctuation, 360)
    } else {
        (BreakOpportunityKind::None, 10_000)
    }
}

/// Splits compound runs containing top-level relation/binary operators into atomic breakable nodes.
pub(crate) fn expand_breakable_top_nodes(nodes: &[MathNode]) -> Vec<MathNode> {
    let mut out = Vec::with_capacity(nodes.len() * 2);
    for node in nodes {
        match node {
            MathNode::Run(r) if !r.normal_text && r.text.chars().count() > 1 => {
                split_run_at_operators(r, &mut out);
            }
            other => out.push(other.clone()),
        }
    }
    out
}

fn split_run_at_operators(r: &crate::MathRun, out: &mut Vec<MathNode>) {
    let mut buf = String::new();
    for ch in r.text.chars() {
        if is_relation_char(ch) || is_binary_op_char(ch) || matches!(ch, ',' | ';') {
            if !buf.is_empty() {
                out.push(clone_run_with_text(r, std::mem::take(&mut buf)));
            }
            out.push(clone_run_with_text(r, ch.to_string()));
        } else {
            buf.push(ch);
        }
    }
    if !buf.is_empty() {
        out.push(clone_run_with_text(r, buf));
    }
}

fn clone_run_with_text(r: &crate::MathRun, text: String) -> MathNode {
    MathNode::Run(crate::MathRun {
        text,
        normal_text: r.normal_text,
        style_variant: r.style_variant,
        color_hex: r.color_hex.clone(),
        size_hps: r.size_hps,
    })
}

fn is_relation_char(ch: char) -> bool {
    matches!(
        ch,
        '=' | '≠'
            | '<'
            | '>'
            | '≤'
            | '≥'
            | '≈'
            | '≡'
            | '∼'
            | '∈'
            | '∉'
            | '⊂'
            | '⊆'
            | '→'
            | '⇒'
            | '⇔'
    )
}

fn is_binary_op_char(ch: char) -> bool {
    matches!(
        ch,
        '+' | '−' | '-' | '±' | '∓' | '×' | '÷' | '·' | '⋅' | '∪' | '∩' | '⊕' | '⊗'
    )
}

/// Typesets `expr` with automatic multi-line wrapping whenever its natural width exceeds `opts.max_width`.
#[allow(clippy::too_many_arguments)]
pub fn layout_math_expr_wrapped(
    expr: &MathExpr,
    display_mode: bool,
    base_size_hps: HalfPt,
    base_font: &str,
    east_asia_font: &str,
    default_color: &str,
    oracle: &dyn MathMetricsOracle,
    profile: &MathConstantsProfile,
    opts: &MathLineBreakOptions,
) -> WrappedMathLayout {
    let single = layout_math_expr_with_constants(
        expr,
        display_mode,
        base_size_hps,
        base_font,
        east_asia_font,
        default_color,
        oracle,
        profile,
    );
    if single.width.0 <= opts.max_width.0 || opts.max_width.0 <= 0 {
        let line = WrappedMathLine {
            line_index: 0,
            indent_x: Twip::ZERO,
            baseline_y: Twip::ZERO,
            layout: single.clone(),
        };
        return WrappedMathLayout {
            lines: vec![line],
            merged: single,
            did_wrap: false,
        };
    }

    let expanded = expand_breakable_top_nodes(&expr.nodes);
    let measured = measure_top_atoms(
        &expanded,
        display_mode,
        base_size_hps,
        base_font,
        east_asia_font,
        default_color,
        oracle,
        profile,
    );
    let cont_indent = compute_continuation_indent(&measured, opts);
    let break_indices =
        solve_optimal_line_breaks(&measured, opts.max_width.0, cont_indent, opts.max_lines);
    let line_node_groups =
        slice_nodes_with_break_bin(&expanded, &measured, &break_indices, opts.break_bin);

    assemble_wrapped_lines(
        &line_node_groups,
        cont_indent,
        display_mode,
        base_size_hps,
        base_font,
        east_asia_font,
        default_color,
        oracle,
        profile,
        opts.line_gap_twip.0,
    )
}

#[allow(clippy::too_many_arguments)]
fn measure_top_atoms(
    nodes: &[MathNode],
    display_mode: bool,
    base_size_hps: HalfPt,
    base_font: &str,
    east_asia_font: &str,
    default_color: &str,
    oracle: &dyn MathMetricsOracle,
    profile: &MathConstantsProfile,
) -> Vec<MeasuredTopAtom> {
    let mut out = Vec::with_capacity(nodes.len());
    for node in nodes {
        let single_expr = MathExpr {
            nodes: vec![node.clone()],
        };
        let laid = layout_math_expr_with_constants(
            &single_expr,
            display_mode,
            base_size_hps,
            base_font,
            east_asia_font,
            default_color,
            oracle,
            profile,
        );
        let (break_kind, base_penalty) = classify_node_break_opportunity(node);
        out.push(MeasuredTopAtom {
            width: laid.width.0,
            break_kind,
            base_penalty,
        });
    }
    out
}

fn compute_continuation_indent(atoms: &[MeasuredTopAtom], opts: &MathLineBreakOptions) -> i32 {
    if !opts.align_to_first_relation {
        return opts.continuation_indent.0.clamp(0, opts.max_width.0 / 2);
    }
    let mut x = 0i32;
    for atom in atoms {
        if atom.break_kind == BreakOpportunityKind::Relation {
            let max_indent = (opts.max_width.0 * 45) / 100;
            return x.clamp(0, max_indent);
        }
        x += atom.width;
    }
    opts.continuation_indent.0.clamp(0, opts.max_width.0 / 2)
}

/// Dynamic-programming optimal line-break solver minimizing quadratic raggedness + operator penalty.
fn solve_optimal_line_breaks(
    atoms: &[MeasuredTopAtom],
    max_width: i32,
    cont_indent: i32,
    max_lines: usize,
) -> Vec<usize> {
    let n = atoms.len();
    if n <= 1 {
        return Vec::new();
    }
    let mut prefix_w = vec![0i64; n + 1];
    for (i, a) in atoms.iter().enumerate() {
        prefix_w[i + 1] = prefix_w[i] + (a.width as i64);
    }

    let inf = i64::MAX / 4;
    let mut dp = vec![inf; n + 1];
    let mut prev = vec![0usize; n + 1];
    let mut line_cnt = vec![0usize; n + 1];
    dp[0] = 0;

    for i in 0..n {
        if dp[i] >= inf {
            continue;
        }
        if line_cnt[i] >= max_lines.max(1) {
            continue;
        }
        let avail = if i == 0 {
            max_width as i64
        } else {
            (max_width - cont_indent).max(max_width / 3) as i64
        };
        relax_line_endings(
            i,
            n,
            avail,
            atoms,
            &prefix_w,
            &mut dp,
            &mut prev,
            &mut line_cnt,
        );
    }

    reconstruct_breaks(n, &prev)
}

#[allow(clippy::too_many_arguments)]
fn relax_line_endings(
    start: usize,
    n: usize,
    avail: i64,
    atoms: &[MeasuredTopAtom],
    prefix_w: &[i64],
    dp: &mut [i64],
    prev: &mut [usize],
    line_cnt: &mut [usize],
) {
    for end in (start + 1)..=n {
        let line_w = prefix_w[end] - prefix_w[start];
        if line_w > avail && end > start + 1 {
            break;
        }
        let overflow_cost = if line_w > avail {
            (line_w - avail) * (line_w - avail)
        } else {
            0
        };
        let is_last = end == n;
        let slack = if is_last { 0 } else { (avail - line_w).max(0) };
        let badness = (slack / 60).saturating_mul(slack / 60);
        let op_penalty = if is_last {
            0
        } else {
            break_edge_penalty(atoms, end)
        };
        let cand = dp[start]
            .saturating_add(badness)
            .saturating_add(op_penalty)
            .saturating_add(overflow_cost);
        if cand < dp[end] {
            dp[end] = cand;
            prev[end] = start;
            line_cnt[end] = line_cnt[start] + 1;
        }
    }
}

fn break_edge_penalty(atoms: &[MeasuredTopAtom], break_pos: usize) -> i64 {
    let next_pen = atoms
        .get(break_pos)
        .map(|a| a.base_penalty)
        .unwrap_or(10_000);
    let prev_pen = break_pos
        .checked_sub(1)
        .and_then(|idx| atoms.get(idx))
        .map(|a| a.base_penalty + 40)
        .unwrap_or(10_000);
    next_pen.min(prev_pen)
}

fn reconstruct_breaks(n: usize, prev: &[usize]) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut cur = n;
    let mut guard = 0usize;
    while cur > 0 && guard <= n {
        let p = prev[cur];
        if p > 0 {
            breaks.push(p);
        }
        if p >= cur {
            break;
        }
        cur = p;
        guard += 1;
    }
    breaks.reverse();
    breaks
}

fn slice_nodes_with_break_bin(
    nodes: &[MathNode],
    atoms: &[MeasuredTopAtom],
    breaks: &[usize],
    break_bin: BreakBinaryPlacement,
) -> Vec<Vec<MathNode>> {
    let mut boundaries = Vec::with_capacity(breaks.len() + 2);
    boundaries.push(0usize);
    boundaries.extend_from_slice(breaks);
    boundaries.push(nodes.len());

    let mut groups: Vec<Vec<MathNode>> = Vec::with_capacity(boundaries.len() - 1);
    for pair in boundaries.windows(2) {
        let s = pair[0];
        let e = pair[1];
        if s < e {
            groups.push(nodes[s..e].to_vec());
        }
    }
    if groups.len() <= 1 {
        return groups;
    }

    for idx in 0..(groups.len() - 1) {
        let b_pos = breaks.get(idx).copied().unwrap_or(0);
        let is_op_at_next = atoms
            .get(b_pos)
            .map(|a| {
                matches!(
                    a.break_kind,
                    BreakOpportunityKind::BinaryOp | BreakOpportunityKind::Relation
                )
            })
            .unwrap_or(false);
        if !is_op_at_next {
            continue;
        }
        match break_bin {
            BreakBinaryPlacement::Before => {}
            BreakBinaryPlacement::After => {
                if !groups[idx + 1].is_empty() {
                    let op = groups[idx + 1].remove(0);
                    groups[idx].push(op);
                }
            }
            BreakBinaryPlacement::Repeat => {
                if let Some(op) = groups[idx + 1].first().cloned() {
                    groups[idx].push(op);
                }
            }
        }
    }
    groups.retain(|g| !g.is_empty());
    groups
}

#[allow(clippy::too_many_arguments)]
fn assemble_wrapped_lines(
    groups: &[Vec<MathNode>],
    cont_indent: i32,
    display_mode: bool,
    base_size_hps: HalfPt,
    base_font: &str,
    east_asia_font: &str,
    default_color: &str,
    oracle: &dyn MathMetricsOracle,
    profile: &MathConstantsProfile,
    line_gap: i32,
) -> WrappedMathLayout {
    let mut wrapped_lines = Vec::with_capacity(groups.len());
    let mut merged_prims = Vec::new();
    let mut merged_atoms: Vec<MathAtomHitBox> = Vec::new();
    let mut cur_y_top = 0i32;
    let mut max_w = 0i32;
    let mut first_ascent = 120i32;
    let mut next_atom_id = 0u16;

    for (line_idx, group) in groups.iter().enumerate() {
        let line_expr = MathExpr {
            nodes: group.clone(),
        };
        let laid = layout_math_expr_with_constants(
            &line_expr,
            display_mode,
            base_size_hps,
            base_font,
            east_asia_font,
            default_color,
            oracle,
            profile,
        );
        let indent = if line_idx == 0 { 0 } else { cont_indent };
        if line_idx == 0 {
            first_ascent = laid.ascent.0;
        }
        let baseline_y = cur_y_top + laid.ascent.0 - first_ascent;
        let top_offset_y = cur_y_top;

        translate_and_append_prims(&laid.primitives, indent, baseline_y, &mut merged_prims);
        translate_and_append_atoms(
            &laid.hit_atoms,
            indent,
            top_offset_y,
            &mut next_atom_id,
            &mut merged_atoms,
        );

        max_w = max_w.max(indent + laid.width.0);
        cur_y_top += laid.total_height().0 + line_gap;

        wrapped_lines.push(WrappedMathLine {
            line_index: line_idx,
            indent_x: Twip(indent),
            baseline_y: Twip(baseline_y),
            layout: laid,
        });
    }

    let total_h = (cur_y_top - line_gap).max(first_ascent + 40);
    let descent = Twip((total_h - first_ascent).max(40));
    let ascent = Twip(first_ascent);
    let width = Twip(max_w.max(60));
    let domain_bounds =
        AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, width, Twip(ascent.0 + descent.0));
    for atom in &mut merged_atoms {
        atom.grid_mask64 = atom
            .bounds
            .inflate(Twip(24))
            .occupancy_mask_8x8(domain_bounds);
    }

    let merged = LaidOutMath {
        display_mode,
        width,
        ascent,
        descent,
        domain_bounds,
        primitives: merged_prims,
        hit_atoms: merged_atoms,
    };
    let did_wrap = wrapped_lines.len() > 1;
    WrappedMathLayout {
        lines: wrapped_lines,
        merged,
        did_wrap,
    }
}

fn translate_and_append_prims(
    prims: &[MathPrimitive],
    dx: i32,
    dy: i32,
    out: &mut Vec<MathPrimitive>,
) {
    for p in prims {
        match p {
            MathPrimitive::Glyph {
                ch,
                font_family,
                size_hps,
                bold,
                italic,
                color_hex,
                x,
                baseline_y,
                advance,
            } => out.push(MathPrimitive::Glyph {
                ch: *ch,
                font_family: font_family.clone(),
                size_hps: *size_hps,
                bold: *bold,
                italic: *italic,
                color_hex: color_hex.clone(),
                x: Twip(x.0 + dx),
                baseline_y: Twip(baseline_y.0 + dy),
                advance: *advance,
            }),
            MathPrimitive::RuleRect {
                x,
                y,
                w,
                h,
                color_hex,
            } => out.push(MathPrimitive::RuleRect {
                x: Twip(x.0 + dx),
                y: Twip(y.0 + dy),
                w: *w,
                h: *h,
                color_hex: color_hex.clone(),
            }),
            MathPrimitive::Polygon { points, fill_hex } => out.push(MathPrimitive::Polygon {
                points: points
                    .iter()
                    .map(|pt| docx4_units::PointTwip::new(pt.x.0 + dx, pt.y.0 + dy))
                    .collect(),
                fill_hex: fill_hex.clone(),
            }),
            MathPrimitive::Polyline {
                points,
                stroke_twip,
                color_hex,
            } => out.push(MathPrimitive::Polyline {
                points: points
                    .iter()
                    .map(|pt| docx4_units::PointTwip::new(pt.x.0 + dx, pt.y.0 + dy))
                    .collect(),
                stroke_twip: *stroke_twip,
                color_hex: color_hex.clone(),
            }),
        }
    }
}

fn translate_and_append_atoms(
    atoms: &[MathAtomHitBox],
    dx: i32,
    dy: i32,
    next_id: &mut u16,
    out: &mut Vec<MathAtomHitBox>,
) {
    for a in atoms {
        let mut cloned = a.clone();
        cloned.atom_id = *next_id;
        *next_id = next_id.saturating_add(1).min(4095);
        cloned.bounds = AabbTwip {
            min_x: Twip(a.bounds.min_x.0 + dx),
            min_y: Twip(a.bounds.min_y.0 + dy),
            max_x: Twip(a.bounds.max_x.0 + dx),
            max_y: Twip(a.bounds.max_y.0 + dy),
        };
        for (cx, _) in &mut cloned.char_x_splits {
            cx.0 += dx;
        }
        out.push(cloned);
    }
}
