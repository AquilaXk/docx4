// SPDX-License-Identifier: MIT OR Apache-2.0
//! OMML layout builders and ECMA-376 property parsers for matrices (`m:m`),
//! equation arrays (`m:eqArr` with `&` column alignment and `#` equation numbering),
//! phantoms (`m:phant`), border boxes (`m:borderBox`), horizontal group characters (`m:groupChr`),
//! and lower/upper limits (`m:limLow` / `m:limUpp`).

use docx4_units::{PointTwip, Twip};
use docx4_xml::XmlElement;

use crate::box_builders::MathBox;
use crate::math_constants::{BaseOpticalClass, MathConstantsProfile};
use crate::stretched_ops::synthesize_horizontal_group_chr;
use crate::{MathNode, MathPrimitive, MathRun};

/// Horizontal alignment for a column in an OMML matrix (`<m:mcJc>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatrixColAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// Vertical baseline alignment for a matrix or equation array (`<m:baseJc>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MathBaseJc {
    Top,
    #[default]
    Center,
    Bottom,
}

/// Spacing rule for matrix rows/columns and equation arrays (`<m:rSpRule>` / `<m:cGpRule>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MathSpacingRule {
    #[default]
    Single,
    OneAndHalf,
    Double,
    Exactly(i32),
    Multiple(i32),
}

/// Matrix column group property (`<m:mc>` inside `<m:mcs>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatrixColumnSpec {
    pub count: u16,
    pub align: MatrixColAlign,
}

/// Full ECMA-376 `<m:mPr>` matrix layout properties.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MatrixProperties {
    pub base_jc: MathBaseJc,
    pub hide_placeholders: bool,
    pub row_spacing_rule: MathSpacingRule,
    pub col_gap_rule: MathSpacingRule,
    pub row_spacing: Option<i32>,
    pub col_spacing: Option<i32>,
    pub col_gap: Option<i32>,
    pub columns: Vec<MatrixColumnSpec>,
}

impl MatrixProperties {
    /// Resolves the horizontal alignment for 0-based column index `col_idx`.
    pub(crate) fn column_align(&self, col_idx: usize) -> MatrixColAlign {
        let mut cursor = 0usize;
        for spec in &self.columns {
            let span = (spec.count as usize).max(1);
            if col_idx < cursor + span {
                return spec.align;
            }
            cursor += span;
        }
        MatrixColAlign::Center
    }

    /// Computes effective row gap in twips from `row_spacing_rule` and `row_spacing`.
    pub(crate) fn effective_row_gap_twip(&self, em: i32) -> i32 {
        let base = (em * 26) / 100;
        match self.row_spacing_rule {
            MathSpacingRule::Single => base,
            MathSpacingRule::OneAndHalf => (base * 3) / 2,
            MathSpacingRule::Double => base * 2,
            MathSpacingRule::Exactly(v) => v.max(0),
            MathSpacingRule::Multiple(n) => (base * n.max(1)) / 2,
        }
    }

    /// Computes effective column gap in twips from `col_gap_rule`, `col_gap`, and `col_spacing`.
    pub(crate) fn effective_col_gap_twip(&self, em: i32) -> i32 {
        if let Some(cs) = self.col_spacing {
            if cs > 0 {
                return cs;
            }
        }
        let base = (em * 52) / 100;
        match self.col_gap_rule {
            MathSpacingRule::Single => base,
            MathSpacingRule::OneAndHalf => (base * 3) / 2,
            MathSpacingRule::Double => base * 2,
            MathSpacingRule::Exactly(v) => v.max(0),
            MathSpacingRule::Multiple(n) => (base * n.max(1)) / 2,
        }
    }
}

/// Full ECMA-376 `<m:eqArrPr>` equation array properties.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EqArrayProperties {
    pub base_jc: MathBaseJc,
    pub max_dist: bool,
    pub obj_dist: bool,
    pub row_spacing_rule: MathSpacingRule,
    pub row_spacing: Option<i32>,
}

impl EqArrayProperties {
    /// Computes vertical row gap in twips between stacked equations.
    pub(crate) fn effective_row_gap_twip(&self, em: i32) -> i32 {
        let base = (em * 24) / 100;
        match self.row_spacing_rule {
            MathSpacingRule::Single => base,
            MathSpacingRule::OneAndHalf => (base * 3) / 2,
            MathSpacingRule::Double => base * 2,
            MathSpacingRule::Exactly(v) => v.max(0),
            MathSpacingRule::Multiple(n) => (base * n.max(1)) / 2,
        }
    }
}

/// ECMA-376 `<m:phantPr>` phantom visibility and dimension suppression flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhantomProps {
    pub show: bool,
    pub zero_wid: bool,
    pub zero_asc: bool,
    pub zero_desc: bool,
    pub transp: bool,
}

/// ECMA-376 `<m:borderBoxPr>` border and strike-through visibility flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BorderBoxProps {
    pub hide_top: bool,
    pub hide_bot: bool,
    pub hide_left: bool,
    pub hide_right: bool,
    pub strike_h: bool,
    pub strike_v: bool,
    pub strike_bltr: bool,
    pub strike_tlbr: bool,
}

/// ECMA-376 `<m:groupChrPr>` horizontal stretchy grouping character properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupChrProps {
    pub chr: char,
    pub pos_top: bool,
    pub vert_jc_top: bool,
}

impl Default for GroupChrProps {
    fn default() -> Self {
        Self {
            chr: '⏟',
            pos_top: false,
            vert_jc_top: true,
        }
    }
}

/// Parses `<m:mPr>` into `MatrixProperties`.
pub(crate) fn parse_matrix_properties(m_el: &XmlElement) -> MatrixProperties {
    let mut props = MatrixProperties::default();
    let Some(mpr) = m_el.child_elements().find(|c| c.local_name() == "mPr") else {
        return props;
    };
    let mut r_sp_rule_code = 0i32;
    let mut c_gp_rule_code = 0i32;
    for child in mpr.child_elements() {
        match child.local_name() {
            "baseJc" => props.base_jc = parse_base_jc(child.attr_by_local("val")),
            "plcHide" => {
                props.hide_placeholders = parse_omml_bool(child.attr_by_local("val"), true)
            }
            "rSpRule" => r_sp_rule_code = parse_i32_attr(child, 0),
            "cGpRule" => c_gp_rule_code = parse_i32_attr(child, 0),
            "rSp" => props.row_spacing = child.attr_by_local("val").and_then(|v| v.parse().ok()),
            "cSp" => props.col_spacing = child.attr_by_local("val").and_then(|v| v.parse().ok()),
            "cGp" => props.col_gap = child.attr_by_local("val").and_then(|v| v.parse().ok()),
            "mcs" => parse_matrix_columns(child, &mut props.columns),
            _ => {}
        }
    }
    props.row_spacing_rule = decode_spacing_rule(r_sp_rule_code, props.row_spacing.unwrap_or(0));
    props.col_gap_rule = decode_spacing_rule(c_gp_rule_code, props.col_gap.unwrap_or(0));
    props
}

fn parse_matrix_columns(mcs: &XmlElement, out: &mut Vec<MatrixColumnSpec>) {
    for mc in mcs.child_elements().filter(|c| c.local_name() == "mc") {
        let mut count = 1u16;
        let mut align = MatrixColAlign::Center;
        if let Some(mcpr) = mc.child_elements().find(|c| c.local_name() == "mcPr") {
            for c in mcpr.child_elements() {
                match c.local_name() {
                    "count" => {
                        count = c
                            .attr_by_local("val")
                            .and_then(|v| v.parse::<u16>().ok())
                            .unwrap_or(1)
                            .clamp(1, 256);
                    }
                    "mcJc" => {
                        align = match c.attr_by_local("val") {
                            Some("left") => MatrixColAlign::Left,
                            Some("right") => MatrixColAlign::Right,
                            _ => MatrixColAlign::Center,
                        };
                    }
                    _ => {}
                }
            }
        }
        out.push(MatrixColumnSpec { count, align });
    }
}

/// Parses `<m:eqArrPr>` into `EqArrayProperties`.
pub(crate) fn parse_eqarr_properties(eq_el: &XmlElement) -> EqArrayProperties {
    let mut props = EqArrayProperties::default();
    let Some(pr) = eq_el.child_elements().find(|c| c.local_name() == "eqArrPr") else {
        return props;
    };
    let mut rule_code = 0i32;
    for child in pr.child_elements() {
        match child.local_name() {
            "baseJc" => props.base_jc = parse_base_jc(child.attr_by_local("val")),
            "maxDist" => props.max_dist = parse_omml_bool(child.attr_by_local("val"), true),
            "objDist" => props.obj_dist = parse_omml_bool(child.attr_by_local("val"), true),
            "rSpRule" => rule_code = parse_i32_attr(child, 0),
            "rSp" => props.row_spacing = child.attr_by_local("val").and_then(|v| v.parse().ok()),
            _ => {}
        }
    }
    props.row_spacing_rule = decode_spacing_rule(rule_code, props.row_spacing.unwrap_or(0));
    props
}

/// Parses `<m:phantPr>` into `PhantomProps`.
pub(crate) fn parse_phantom_properties(el: &XmlElement) -> PhantomProps {
    let mut props = PhantomProps::default();
    let Some(pr) = el.child_elements().find(|c| c.local_name() == "phantPr") else {
        return props;
    };
    for child in pr.child_elements() {
        match child.local_name() {
            "show" => props.show = parse_omml_bool(child.attr_by_local("val"), true),
            "zeroWid" => props.zero_wid = parse_omml_bool(child.attr_by_local("val"), true),
            "zeroAsc" => props.zero_asc = parse_omml_bool(child.attr_by_local("val"), true),
            "zeroDesc" => props.zero_desc = parse_omml_bool(child.attr_by_local("val"), true),
            "transp" => props.transp = parse_omml_bool(child.attr_by_local("val"), true),
            _ => {}
        }
    }
    props
}

/// Parses `<m:borderBoxPr>` into `BorderBoxProps`.
pub(crate) fn parse_border_box_properties(el: &XmlElement) -> BorderBoxProps {
    let mut props = BorderBoxProps::default();
    let Some(pr) = el
        .child_elements()
        .find(|c| c.local_name() == "borderBoxPr")
    else {
        return props;
    };
    for child in pr.child_elements() {
        match child.local_name() {
            "hideTop" => props.hide_top = parse_omml_bool(child.attr_by_local("val"), true),
            "hideBot" => props.hide_bot = parse_omml_bool(child.attr_by_local("val"), true),
            "hideLeft" => props.hide_left = parse_omml_bool(child.attr_by_local("val"), true),
            "hideRight" => props.hide_right = parse_omml_bool(child.attr_by_local("val"), true),
            "strikeH" => props.strike_h = parse_omml_bool(child.attr_by_local("val"), true),
            "strikeV" => props.strike_v = parse_omml_bool(child.attr_by_local("val"), true),
            "strikeBLTR" => props.strike_bltr = parse_omml_bool(child.attr_by_local("val"), true),
            "strikeTLBR" => props.strike_tlbr = parse_omml_bool(child.attr_by_local("val"), true),
            _ => {}
        }
    }
    props
}

/// Parses `<m:groupChrPr>` into `GroupChrProps`.
pub(crate) fn parse_group_chr_properties(el: &XmlElement) -> GroupChrProps {
    let mut props = GroupChrProps::default();
    let Some(pr) = el.child_elements().find(|c| c.local_name() == "groupChrPr") else {
        return props;
    };
    for child in pr.child_elements() {
        match child.local_name() {
            "chr" => {
                if let Some(ch) = child.attr_by_local("val").and_then(|s| s.chars().next()) {
                    props.chr = ch;
                }
            }
            "pos" => props.pos_top = child.attr_by_local("val") == Some("top"),
            "vertJc" => props.vert_jc_top = child.attr_by_local("val") != Some("bot"),
            _ => {}
        }
    }
    props
}

/// Splits an equation-array row into `&`-separated alignment columns and an optional `#`-prefixed equation number.
pub(crate) fn split_eqarr_row_columns(
    nodes: &[MathNode],
) -> (Vec<Vec<MathNode>>, Option<Vec<MathNode>>) {
    let mut cols: Vec<Vec<MathNode>> = vec![Vec::new()];
    let mut eq_num: Option<Vec<MathNode>> = None;

    for node in nodes {
        if let MathNode::Run(r) = node {
            if r.text.contains('&') || r.text.contains('#') {
                split_run_markers(r, &mut cols, &mut eq_num);
                continue;
            }
        }
        if let Some(ref mut num_nodes) = eq_num {
            num_nodes.push(node.clone());
        } else if let Some(last) = cols.last_mut() {
            last.push(node.clone());
        }
    }
    (cols, eq_num)
}

fn split_run_markers(
    r: &MathRun,
    cols: &mut Vec<Vec<MathNode>>,
    eq_num: &mut Option<Vec<MathNode>>,
) {
    let mut buf = String::new();
    for ch in r.text.chars() {
        if ch == '#' && eq_num.is_none() {
            flush_run_buf(r, &mut buf, cols, eq_num);
            *eq_num = Some(Vec::new());
        } else if ch == '&' && eq_num.is_none() {
            flush_run_buf(r, &mut buf, cols, eq_num);
            cols.push(Vec::new());
        } else {
            buf.push(ch);
        }
    }
    flush_run_buf(r, &mut buf, cols, eq_num);
}

fn flush_run_buf(
    r: &MathRun,
    buf: &mut String,
    cols: &mut [Vec<MathNode>],
    eq_num: &mut Option<Vec<MathNode>>,
) {
    if buf.is_empty() {
        return;
    }
    let piece = MathNode::Run(MathRun {
        text: std::mem::take(buf),
        normal_text: r.normal_text,
        style_variant: r.style_variant,
        color_hex: r.color_hex.clone(),
        size_hps: r.size_hps,
    });
    if let Some(ref mut num_nodes) = eq_num {
        num_nodes.push(piece);
    } else if let Some(last) = cols.last_mut() {
        last.push(piece);
    }
}

/// Lays out a matrix grid using `MatrixProperties` column alignments, spacing rules, and base justification.
pub(crate) fn layout_matrix_grid(
    em: i32,
    axis_h: i32,
    props: &MatrixProperties,
    grid: Vec<Vec<MathBox>>,
) -> MathBox {
    if grid.is_empty() {
        return MathBox::empty(em);
    }
    let num_rows = grid.len();
    let num_cols = grid.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
    let mut col_widths = vec![(em * 45) / 100; num_cols];
    let mut row_ascents = vec![(em * 60) / 100; num_rows];
    let mut row_descents = vec![(em * 20) / 100; num_rows];

    for (ri, row) in grid.iter().enumerate() {
        for (ci, cb) in row.iter().enumerate() {
            col_widths[ci] = col_widths[ci].max(cb.width);
            row_ascents[ri] = row_ascents[ri].max(cb.ascent);
            row_descents[ri] = row_descents[ri].max(cb.descent);
        }
    }

    let col_gap = props.effective_col_gap_twip(em);
    let row_gap = props.effective_row_gap_twip(em);
    let total_w: i32 = col_widths.iter().sum::<i32>() + col_gap * ((num_cols as i32) - 1).max(0);
    let total_h: i32 = (0..num_rows)
        .map(|i| row_ascents[i] + row_descents[i])
        .sum::<i32>()
        + row_gap * ((num_rows as i32) - 1).max(0);

    let top_y = match props.base_jc {
        MathBaseJc::Top => -row_ascents[0],
        MathBaseJc::Bottom => -(total_h - row_descents[num_rows - 1]),
        MathBaseJc::Center => -axis_h - total_h / 2,
    };

    let mut out = MathBox::empty(em);
    out.width = total_w;
    out.ascent = (-top_y).max(em / 2);
    out.descent = (top_y + total_h).max(em / 4);
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;

    let mut cur_top = top_y;
    for (ri, row_boxes) in grid.into_iter().enumerate() {
        let row_base_y = cur_top + row_ascents[ri];
        let mut col_x = 0i32;
        for (ci, cb) in row_boxes.into_iter().enumerate() {
            let align = props.column_align(ci);
            let cx = match align {
                MatrixColAlign::Left => col_x,
                MatrixColAlign::Center => col_x + (col_widths[ci] - cb.width) / 2,
                MatrixColAlign::Right => col_x + (col_widths[ci] - cb.width),
            };
            out.absorb(cb, cx, row_base_y);
            col_x += col_widths[ci] + col_gap;
        }
        cur_top += row_ascents[ri] + row_descents[ri] + row_gap;
    }
    out
}

/// Lays out an aligned equation array (`m:eqArr`) with alternating right/left `&` columns
/// and optional right-flushed `#` equation numbers.
pub(crate) fn layout_eqarr_rows(
    em: i32,
    axis_h: i32,
    props: &EqArrayProperties,
    rows: Vec<(Vec<MathBox>, Option<MathBox>)>,
) -> MathBox {
    if rows.is_empty() {
        return MathBox::empty(em);
    }
    let num_rows = rows.len();
    let max_cols = rows.iter().map(|(c, _)| c.len()).max().unwrap_or(1).max(1);
    let mut col_widths = vec![0i32; max_cols];
    let mut row_asc = vec![(em * 55) / 100; num_rows];
    let mut row_desc = vec![(em * 18) / 100; num_rows];
    let mut max_eq_num_w = 0i32;

    for (ri, (cols, num_opt)) in rows.iter().enumerate() {
        for (ci, cb) in cols.iter().enumerate() {
            col_widths[ci] = col_widths[ci].max(cb.width);
            row_asc[ri] = row_asc[ri].max(cb.ascent);
            row_desc[ri] = row_desc[ri].max(cb.descent);
        }
        if let Some(nb) = num_opt {
            max_eq_num_w = max_eq_num_w.max(nb.width);
            row_asc[ri] = row_asc[ri].max(nb.ascent);
            row_desc[ri] = row_desc[ri].max(nb.descent);
        }
    }

    let col_pair_gap = if props.max_dist {
        (em * 45) / 100
    } else {
        (em * 12) / 100
    };
    let eq_num_gap = if max_eq_num_w > 0 { (em * 90) / 100 } else { 0 };
    let row_gap = props.effective_row_gap_twip(em);

    let body_w = compute_eqarr_body_width(&col_widths, col_pair_gap);
    let total_w = body_w + eq_num_gap + max_eq_num_w;
    let total_h: i32 = (0..num_rows).map(|i| row_asc[i] + row_desc[i]).sum::<i32>()
        + row_gap * ((num_rows as i32) - 1).max(0);

    let top_y = match props.base_jc {
        MathBaseJc::Top => -row_asc[0],
        MathBaseJc::Bottom => -(total_h - row_desc[num_rows - 1]),
        MathBaseJc::Center => -axis_h - total_h / 2,
    };

    let mut out = MathBox::empty(em);
    out.width = total_w;
    out.ascent = (-top_y).max(em / 2);
    out.descent = (top_y + total_h).max(em / 4);
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;

    let mut cur_top = top_y;
    for (ri, (cols, num_opt)) in rows.into_iter().enumerate() {
        let base_y = cur_top + row_asc[ri];
        place_eqarr_row_boxes(&mut out, cols, &col_widths, col_pair_gap, max_cols, base_y);
        if let Some(nb) = num_opt {
            let nx = total_w - nb.width;
            out.absorb(nb, nx, base_y);
        }
        cur_top += row_asc[ri] + row_desc[ri] + row_gap;
    }
    out
}

fn compute_eqarr_body_width(col_widths: &[i32], pair_gap: i32) -> i32 {
    let mut w = 0i32;
    for (ci, &cw) in col_widths.iter().enumerate() {
        if ci > 0 && ci % 2 == 0 {
            w += pair_gap;
        }
        w += cw;
    }
    w
}

fn place_eqarr_row_boxes(
    out: &mut MathBox,
    cols: Vec<MathBox>,
    col_widths: &[i32],
    pair_gap: i32,
    max_cols: usize,
    base_y: i32,
) {
    let mut col_x = 0i32;
    for (ci, cb) in cols.into_iter().enumerate() {
        if ci > 0 && ci % 2 == 0 {
            col_x += pair_gap;
        }
        let cx = if max_cols > 1 && ci % 2 == 0 {
            col_x + (col_widths[ci] - cb.width)
        } else {
            col_x
        };
        out.absorb(cb, cx, base_y);
        col_x += col_widths[ci];
    }
}

/// Applies ECMA-376 `<m:phant>` visibility and zero-dimension rules to `inner`.
pub(crate) fn layout_phantom_box(props: PhantomProps, mut inner: MathBox) -> MathBox {
    if !props.show {
        inner.prims.clear();
    }
    if props.zero_wid {
        inner.width = 0;
    }
    if props.zero_asc {
        inner.ascent = 0;
        inner.optical_ascent = 0;
    }
    if props.zero_desc {
        inner.descent = 0;
        inner.optical_descent = 0;
    }
    inner
}

/// Wraps `inner` with an ECMA-376 `<m:borderBox>` frame and optional strike-through rules.
pub(crate) fn layout_border_box(
    em: i32,
    profile: &MathConstantsProfile,
    color_hex: &str,
    props: BorderBoxProps,
    inner: MathBox,
) -> MathBox {
    let rule_t = profile.rule_thickness_twip(em);
    let pad_x = (em * 18) / 100;
    let pad_y = (em * 14) / 100;
    let total_w = inner.width + pad_x * 2;
    let top_y = -(inner.ascent + pad_y);
    let bot_y = inner.descent + pad_y;
    let total_h = (bot_y - top_y).max(rule_t * 2);

    let mut out = MathBox::empty(em);
    out.width = total_w;
    out.ascent = (-top_y).max(em / 2);
    out.descent = bot_y.max(em / 5);
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;
    out.absorb(inner, pad_x, 0);

    push_border_box_edges(
        &mut out.prims,
        props,
        total_w,
        top_y,
        bot_y,
        total_h,
        rule_t,
        color_hex,
    );
    push_border_box_strikes(
        &mut out.prims,
        props,
        total_w,
        top_y,
        bot_y,
        rule_t,
        color_hex,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn push_border_box_edges(
    prims: &mut Vec<MathPrimitive>,
    props: BorderBoxProps,
    total_w: i32,
    top_y: i32,
    bot_y: i32,
    total_h: i32,
    rule_t: i32,
    color_hex: &str,
) {
    if !props.hide_top {
        prims.push(MathPrimitive::RuleRect {
            x: Twip::ZERO,
            y: Twip(top_y),
            w: Twip(total_w),
            h: Twip(rule_t),
            color_hex: color_hex.to_string(),
        });
    }
    if !props.hide_bot {
        prims.push(MathPrimitive::RuleRect {
            x: Twip::ZERO,
            y: Twip(bot_y - rule_t),
            w: Twip(total_w),
            h: Twip(rule_t),
            color_hex: color_hex.to_string(),
        });
    }
    if !props.hide_left {
        prims.push(MathPrimitive::RuleRect {
            x: Twip::ZERO,
            y: Twip(top_y),
            w: Twip(rule_t),
            h: Twip(total_h),
            color_hex: color_hex.to_string(),
        });
    }
    if !props.hide_right {
        prims.push(MathPrimitive::RuleRect {
            x: Twip(total_w - rule_t),
            y: Twip(top_y),
            w: Twip(rule_t),
            h: Twip(total_h),
            color_hex: color_hex.to_string(),
        });
    }
}

fn push_border_box_strikes(
    prims: &mut Vec<MathPrimitive>,
    props: BorderBoxProps,
    total_w: i32,
    top_y: i32,
    bot_y: i32,
    rule_t: i32,
    color_hex: &str,
) {
    let mid_y = (top_y + bot_y) / 2;
    let mid_x = total_w / 2;
    if props.strike_h {
        prims.push(MathPrimitive::RuleRect {
            x: Twip::ZERO,
            y: Twip(mid_y - rule_t / 2),
            w: Twip(total_w),
            h: Twip(rule_t),
            color_hex: color_hex.to_string(),
        });
    }
    if props.strike_v {
        prims.push(MathPrimitive::RuleRect {
            x: Twip(mid_x - rule_t / 2),
            y: Twip(top_y),
            w: Twip(rule_t),
            h: Twip((bot_y - top_y).max(rule_t)),
            color_hex: color_hex.to_string(),
        });
    }
    if props.strike_bltr {
        prims.push(MathPrimitive::Polyline {
            points: vec![PointTwip::new(0, bot_y), PointTwip::new(total_w, top_y)],
            stroke_twip: Twip(rule_t),
            color_hex: color_hex.to_string(),
        });
    }
    if props.strike_tlbr {
        prims.push(MathPrimitive::Polyline {
            points: vec![PointTwip::new(0, top_y), PointTwip::new(total_w, bot_y)],
            stroke_twip: Twip(rule_t),
            color_hex: color_hex.to_string(),
        });
    }
}

/// Builds an ECMA-376 `<m:groupChr>` horizontal stretchy brace/bracket/arrow over or under `base_box`.
pub(crate) fn layout_group_chr_box(
    em: i32,
    profile: &MathConstantsProfile,
    color_hex: &str,
    props: GroupChrProps,
    mut base_box: MathBox,
) -> MathBox {
    let rule_t = profile.rule_thickness_twip(em);
    let gap = (em * 10) / 100;
    let w = base_box.width.max(em / 2);
    let anchor_y = if props.pos_top {
        -(base_box.ascent + gap)
    } else {
        base_box.descent + gap
    };
    let (chr_prims, chr_h) = synthesize_horizontal_group_chr(
        props.chr,
        0,
        w,
        anchor_y,
        props.pos_top,
        em,
        rule_t,
        color_hex,
    );
    base_box.prims.extend(chr_prims);
    if props.pos_top {
        base_box.ascent = base_box.ascent.max(base_box.ascent + gap + chr_h + rule_t);
    } else {
        base_box.descent = base_box
            .descent
            .max(base_box.descent + gap + chr_h + rule_t);
    }
    base_box.is_compound = true;
    base_box.optical_class = BaseOpticalClass::CompoundBox;
    base_box
}

/// Builds a lower-limit (`m:limLow`) or upper-limit (`m:limUpp`) stacked box.
pub(crate) fn layout_limit_stack_box(
    is_upper: bool,
    em: i32,
    profile: &MathConstantsProfile,
    base_box: MathBox,
    lim_box: MathBox,
) -> MathBox {
    let max_w = base_box.width.max(lim_box.width);
    let base_x = (max_w - base_box.width) / 2;
    let lim_x = (max_w - lim_box.width) / 2;
    let base_asc = base_box.ascent;
    let base_desc = base_box.descent;

    let mut out = MathBox::empty(em);
    out.width = max_w;
    out.is_compound = true;
    out.optical_class = BaseOpticalClass::CompoundBox;
    out.absorb(base_box, base_x, 0);

    if is_upper {
        let gap = profile
            .scale_twip(profile.upper_limit_gap_min, em)
            .max((em * 10) / 100);
        let lim_y = -(base_asc + gap + lim_box.descent);
        out.absorb(lim_box, lim_x, lim_y);
    } else {
        let gap = profile
            .scale_twip(profile.lower_limit_gap_min, em)
            .max((em * 10) / 100);
        let lim_y = base_desc + gap + lim_box.ascent;
        out.absorb(lim_box, lim_x, lim_y);
    }
    out
}

fn parse_base_jc(val: Option<&str>) -> MathBaseJc {
    match val {
        Some("top") => MathBaseJc::Top,
        Some("bot") => MathBaseJc::Bottom,
        _ => MathBaseJc::Center,
    }
}

fn parse_omml_bool(val: Option<&str>, default_when_present: bool) -> bool {
    match val {
        None => default_when_present,
        Some("0") | Some("off") | Some("false") => false,
        _ => true,
    }
}

fn parse_i32_attr(el: &XmlElement, default: i32) -> i32 {
    el.attr_by_local("val")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(default)
}

fn decode_spacing_rule(code: i32, raw_val: i32) -> MathSpacingRule {
    match code {
        1 => MathSpacingRule::OneAndHalf,
        2 => MathSpacingRule::Double,
        3 => MathSpacingRule::Exactly(raw_val),
        4 => MathSpacingRule::Multiple(raw_val.max(1)),
        _ => MathSpacingRule::Single,
    }
}
