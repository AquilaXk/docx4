//! ECMA-376 DrawingML Guide Formula VM (`<a:gd fmla="..."/>`) and parameterized path evaluator.
//!
//! Evaluates all 17 OOXML DrawingML guide operators (`*/`, `+-`, `+/`, `?:`, `abs`, `at2`,
//! `cat2`, `cos`, `max`, `min`, `mod`, `pin`, `sat2`, `sin`, `sqrt`, `tan`, `val`), all built-in
//! shape coordinate variables, and parameterized `<a:path>` commands including `arcTo`.

use std::collections::HashMap;

use docx4_units::{DashPatternBits, PointTwip, Twip};
use docx4_xml::XmlElement;

use crate::{StrokeStyleSpec, TessellatedContour};

/// OOXML full-circle constant in 60,000ths of a degree (360° = 21,600,000).
pub const OOXML_CIRCLE_UNITS: f64 = 21_600_000.0;

/// All 17 ECMA-376 DrawingML `<a:gd>` formula operators (§20.1.9.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideOp {
    MulDiv,
    AddSub,
    AddDiv,
    IfElse,
    Abs,
    ArcTan2,
    CosArcTan2,
    Cos,
    Max,
    Min,
    Mod,
    Pin,
    SinArcTan2,
    Sin,
    Sqrt,
    Tan,
    Val,
}

/// Operand in a parsed DrawingML guide formula: either a numeric literal or a variable reference.
#[derive(Debug, Clone, PartialEq)]
pub enum GuideOperand {
    Literal(f64),
    Ref(String),
}

/// Single `<a:gd name="..." fmla="..."/>` instruction in a guide list.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideDef {
    pub name: String,
    pub op: GuideOp,
    pub args: [GuideOperand; 3],
    pub arg_count: u8,
}

/// Parameterized DrawingML path command supporting formula variable references and `arcTo`.
#[derive(Debug, Clone, PartialEq)]
pub enum FormulaPathCmd {
    MoveTo {
        x: GuideOperand,
        y: GuideOperand,
    },
    LineTo {
        x: GuideOperand,
        y: GuideOperand,
    },
    ArcTo {
        wr: GuideOperand,
        hr: GuideOperand,
        st_ang: GuideOperand,
        sw_ang: GuideOperand,
    },
    QuadBezTo {
        cx: GuideOperand,
        cy: GuideOperand,
        x: GuideOperand,
        y: GuideOperand,
    },
    CubicBezTo {
        c1x: GuideOperand,
        c1y: GuideOperand,
        c2x: GuideOperand,
        c2y: GuideOperand,
        x: GuideOperand,
        y: GuideOperand,
    },
    Close,
}

/// Parsed `<a:path>` block whose coordinates may reference evaluated `<a:gd>` variables.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaSubPath {
    pub coord_w: Option<f64>,
    pub coord_h: Option<f64>,
    pub fill: bool,
    pub stroke: bool,
    pub cmds: Vec<FormulaPathCmd>,
}

/// Evaluation environment holding shape bounds, built-in OOXML constants, and evaluated guides.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaEnv {
    pub w: f64,
    pub h: f64,
    vars: HashMap<String, f64>,
}

impl FormulaEnv {
    /// Creates an environment pre-populated with shape width `w` and height `h`.
    pub fn new(w: f64, h: f64) -> Self {
        Self {
            w: w.max(0.0),
            h: h.max(0.0),
            vars: HashMap::with_capacity(48),
        }
    }

    /// Inserts or overrides a named adjustment or guide value.
    #[cfg(test)]
    pub(crate) fn set_var(&mut self, name: impl Into<String>, val: f64) {
        if val.is_finite() {
            self.vars.insert(name.into(), val);
        }
    }

    /// Resolves a variable name against user guides first, then ECMA-376 built-in variables.
    pub(crate) fn get_var(&self, name: &str) -> Option<f64> {
        if let Some(&v) = self.vars.get(name) {
            return Some(v);
        }
        resolve_builtin_var(name, self.w, self.h)
    }

    /// Resolves a `GuideOperand` (literal or variable reference) to `f64`.
    pub(crate) fn eval_operand(&self, op: &GuideOperand) -> f64 {
        match op {
            GuideOperand::Literal(v) => *v,
            GuideOperand::Ref(name) => self.get_var(name).unwrap_or(0.0),
        }
    }

    /// Evaluates a single `GuideDef`, stores its result under `gd.name`, and returns the value.
    pub(crate) fn eval_guide(&mut self, gd: &GuideDef) -> f64 {
        let a = self.eval_operand(&gd.args[0]);
        let b = self.eval_operand(&gd.args[1]);
        let c = self.eval_operand(&gd.args[2]);
        let res = apply_guide_op(gd.op, a, b, c);
        let safe = if res.is_finite() { res } else { 0.0 };
        self.vars.insert(gd.name.clone(), safe);
        safe
    }

    /// Sequentially evaluates an ordered list of `<a:gd>` definitions with a hard cap.
    pub(crate) fn eval_guide_list(&mut self, guides: &[GuideDef]) {
        for gd in guides.iter().take(512) {
            self.eval_guide(gd);
        }
    }
}

/// Evaluates one of the 17 ECMA-376 DrawingML guide formula operators.
pub fn apply_guide_op(op: GuideOp, x: f64, y: f64, z: f64) -> f64 {
    match op {
        GuideOp::MulDiv => safe_div(x * y, z),
        GuideOp::AddSub => x + y - z,
        GuideOp::AddDiv => safe_div(x + y, z),
        GuideOp::IfElse => {
            if x > 0.0 {
                y
            } else {
                z
            }
        }
        GuideOp::Abs => x.abs(),
        GuideOp::ArcTan2 => rad_to_ooxml_ang(y.atan2(x)),
        GuideOp::CosArcTan2 => x * z.atan2(y).cos(),
        GuideOp::Cos => x * ooxml_ang_to_rad(y).cos(),
        GuideOp::Max => x.max(y),
        GuideOp::Min => x.min(y),
        GuideOp::Mod => (x * x + y * y + z * z).sqrt(),
        GuideOp::Pin => y.clamp(x.min(z), x.max(z)),
        GuideOp::SinArcTan2 => x * z.atan2(y).sin(),
        GuideOp::Sin => x * ooxml_ang_to_rad(y).sin(),
        GuideOp::Sqrt => x.max(0.0).sqrt(),
        GuideOp::Tan => x * ooxml_ang_to_rad(y).tan(),
        GuideOp::Val => x,
    }
}

/// Resolves built-in ECMA-376 shape geometry variables (`w`, `h`, `hc`, `vc`, `ss`, `ls`, `wd*`, `hd*`, `cd*`).
pub fn resolve_builtin_var(name: &str, w: f64, h: f64) -> Option<f64> {
    let ss = w.min(h);
    let ls = w.max(h);
    let val = match name {
        "l" | "t" => 0.0,
        "r" | "w" => w,
        "b" | "h" => h,
        "hc" => w * 0.5,
        "vc" => h * 0.5,
        "ss" => ss,
        "ls" => ls,
        "ssd2" => ss / 2.0,
        "ssd4" => ss / 4.0,
        "ssd6" => ss / 6.0,
        "ssd8" => ss / 8.0,
        "ssd16" => ss / 16.0,
        "ssd32" => ss / 32.0,
        "cd2" => OOXML_CIRCLE_UNITS / 2.0,
        "cd4" => OOXML_CIRCLE_UNITS / 4.0,
        "cd8" => OOXML_CIRCLE_UNITS / 8.0,
        "3cd4" => OOXML_CIRCLE_UNITS * 0.75,
        "3cd8" => OOXML_CIRCLE_UNITS * 0.375,
        "5cd8" => OOXML_CIRCLE_UNITS * 0.625,
        "7cd8" => OOXML_CIRCLE_UNITS * 0.875,
        _ => return resolve_scaled_wh_var(name, w, h),
    };
    Some(val)
}

fn resolve_scaled_wh_var(name: &str, w: f64, h: f64) -> Option<f64> {
    match name {
        "wd2" => Some(w / 2.0),
        "wd3" => Some(w / 3.0),
        "wd4" => Some(w / 4.0),
        "wd5" => Some(w / 5.0),
        "wd6" => Some(w / 6.0),
        "wd8" => Some(w / 8.0),
        "wd10" => Some(w / 10.0),
        "wd12" => Some(w / 12.0),
        "wd32" => Some(w / 32.0),
        "hd2" => Some(h / 2.0),
        "hd3" => Some(h / 3.0),
        "hd4" => Some(h / 4.0),
        "hd5" => Some(h / 5.0),
        "hd6" => Some(h / 6.0),
        "hd8" => Some(h / 8.0),
        "hd10" => Some(h / 10.0),
        _ => None,
    }
}

/// Parses an OOXML formula attribute string (e.g. `"*/ w adj 100000"`) into operator and operands.
pub fn parse_guide_formula(fmla: &str) -> Option<(GuideOp, [GuideOperand; 3], u8)> {
    let mut parts = fmla.split_whitespace();
    let op_str = parts.next()?;
    let op = parse_guide_op_token(op_str)?;
    let mut args = [
        GuideOperand::Literal(0.0),
        GuideOperand::Literal(0.0),
        GuideOperand::Literal(0.0),
    ];
    let mut count = 0u8;
    for tok in parts.take(3) {
        args[count as usize] = parse_guide_operand(tok);
        count += 1;
    }
    Some((op, args, count))
}

/// Parses a single formula operand token into either a `Literal` or variable `Ref`.
pub fn parse_guide_operand(tok: &str) -> GuideOperand {
    let trimmed = tok.trim();
    if let Ok(v) = trimmed.parse::<f64>() {
        if v.is_finite() {
            return GuideOperand::Literal(v);
        }
    }
    GuideOperand::Ref(trimmed.to_string())
}

fn parse_guide_op_token(tok: &str) -> Option<GuideOp> {
    let op = match tok {
        "*/" => GuideOp::MulDiv,
        "+-" => GuideOp::AddSub,
        "+/" => GuideOp::AddDiv,
        "?:" => GuideOp::IfElse,
        "abs" => GuideOp::Abs,
        "at2" => GuideOp::ArcTan2,
        "cat2" => GuideOp::CosArcTan2,
        "cos" => GuideOp::Cos,
        "max" => GuideOp::Max,
        "min" => GuideOp::Min,
        "mod" => GuideOp::Mod,
        "pin" => GuideOp::Pin,
        "sat2" => GuideOp::SinArcTan2,
        "sin" => GuideOp::Sin,
        "sqrt" => GuideOp::Sqrt,
        "tan" => GuideOp::Tan,
        "val" => GuideOp::Val,
        _ => return None,
    };
    Some(op)
}

/// Parses `<a:avLst>` or `<a:gdLst>` XML elements into ordered `GuideDef` instructions.
pub fn parse_guide_list_xml(list_el: &XmlElement) -> Vec<GuideDef> {
    let mut out = Vec::new();
    for c in list_el.child_elements() {
        if c.local_name() != "gd" {
            continue;
        }
        let Some(name) = c.attr("name") else {
            continue;
        };
        let Some(fmla) = c.attr("fmla") else {
            continue;
        };
        if let Some((op, args, arg_count)) = parse_guide_formula(fmla) {
            out.push(GuideDef {
                name: name.to_string(),
                op,
                args,
                arg_count,
            });
        }
    }
    out
}

/// Parses `<a:custGeom>` into evaluated `TessellatedContour`s using the full Guide Formula VM.
pub fn evaluate_cust_geom_with_vm(
    cust_el: &XmlElement,
    w_twip: Twip,
    h_twip: Twip,
    fill_hex: &Option<String>,
    stroke_opt: &Option<StrokeStyleSpec>,
) -> Vec<TessellatedContour> {
    let w_emu = (w_twip.0.max(1) as f64) * 635.0;
    let h_emu = (h_twip.0.max(1) as f64) * 635.0;
    let mut env = FormulaEnv::new(w_emu, h_emu);
    if let Some(av) = cust_el.child_elements().find(|c| c.local_name() == "avLst") {
        env.eval_guide_list(&parse_guide_list_xml(av));
    }
    if let Some(gd) = cust_el.child_elements().find(|c| c.local_name() == "gdLst") {
        env.eval_guide_list(&parse_guide_list_xml(gd));
    }
    let Some(path_lst) = cust_el
        .child_elements()
        .find(|c| c.local_name() == "pathLst")
    else {
        return Vec::new();
    };
    let subpaths = parse_formula_paths_xml(path_lst);
    let stroke_tuple = stroke_opt
        .as_ref()
        .map(|s| (s.color_hex.clone(), s.width_twip, s.dash));
    let mut out = Vec::new();
    for sp in &subpaths {
        tessellate_formula_subpath(sp, &env, w_twip, h_twip, fill_hex, &stroke_tuple, &mut out);
    }
    out
}

/// Parses `<a:pathLst>` into parameterized `FormulaSubPath`s supporting `arcTo` and variable refs.
pub fn parse_formula_paths_xml(path_lst: &XmlElement) -> Vec<FormulaSubPath> {
    let mut out = Vec::new();
    for p_el in path_lst.child_elements() {
        if p_el.local_name() != "path" {
            continue;
        }
        let coord_w = p_el
            .attr("w")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|&v| v > 0.0 && v.is_finite());
        let coord_h = p_el
            .attr("h")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|&v| v > 0.0 && v.is_finite());
        let stroke = p_el.attr("stroke") != Some("0") && p_el.attr("stroke") != Some("false");
        let fill = p_el.attr("fill") != Some("none");
        let mut cmds = Vec::new();
        for cmd_el in p_el.child_elements() {
            if let Some(cmd) = parse_formula_path_cmd(cmd_el) {
                cmds.push(cmd);
            }
        }
        if !cmds.is_empty() {
            out.push(FormulaSubPath {
                coord_w,
                coord_h,
                fill,
                stroke,
                cmds,
            });
        }
    }
    out
}

/// Evaluated custom text bounding rectangle from `<a:rect l="..." t="..." r="..." b="..."/>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormulaTextRect {
    pub left: Twip,
    pub top: Twip,
    pub right: Twip,
    pub bottom: Twip,
}

/// Evaluated custom connection site from `<a:cxnLst><a:cxn ang="..."><a:pos x="..." y="..."/></a:cxn></a:cxnLst>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormulaConnectionSite {
    pub point: PointTwip,
    pub angle_deg: f64,
}

/// Evaluated `<a:ahXY>` or `<a:ahPolar>` adjustment handle constraints.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaAdjustHandle {
    pub is_polar: bool,
    pub gd_ref_1: Option<String>,
    pub gd_ref_2: Option<String>,
    pub min_1: f64,
    pub max_1: f64,
    pub min_2: f64,
    pub max_2: f64,
    pub pos: PointTwip,
}

/// Evaluates an optional `<a:rect>` child of `<a:custGeom>` into Twip textbox bounds.
pub fn eval_text_rect_from_xml(
    cust_el: &XmlElement,
    env: &FormulaEnv,
    w_twip: Twip,
    h_twip: Twip,
) -> Option<FormulaTextRect> {
    let rect_el = cust_el
        .child_elements()
        .find(|c| c.local_name() == "rect")?;
    let sx = (w_twip.0.max(1) as f64) / env.w.max(1.0);
    let sy = (h_twip.0.max(1) as f64) / env.h.max(1.0);
    let l = env.eval_operand(&parse_guide_operand(rect_el.attr("l").unwrap_or("l")));
    let t = env.eval_operand(&parse_guide_operand(rect_el.attr("t").unwrap_or("t")));
    let r = env.eval_operand(&parse_guide_operand(rect_el.attr("r").unwrap_or("r")));
    let b = env.eval_operand(&parse_guide_operand(rect_el.attr("b").unwrap_or("b")));
    Some(FormulaTextRect {
        left: Twip((l * sx).round() as i32),
        top: Twip((t * sy).round() as i32),
        right: Twip((r * sx).round() as i32),
        bottom: Twip((b * sy).round() as i32),
    })
}

/// Evaluates `<a:cxnLst>` custom connection sites into Twip coordinates and outward angles.
pub fn eval_connection_sites_from_xml(
    cust_el: &XmlElement,
    env: &FormulaEnv,
    w_twip: Twip,
    h_twip: Twip,
) -> Vec<FormulaConnectionSite> {
    let Some(cxn_lst) = cust_el
        .child_elements()
        .find(|c| c.local_name() == "cxnLst")
    else {
        return Vec::new();
    };
    let sx = (w_twip.0.max(1) as f64) / env.w.max(1.0);
    let sy = (h_twip.0.max(1) as f64) / env.h.max(1.0);
    let mut out = Vec::new();
    for cxn in cxn_lst.child_elements() {
        if cxn.local_name() != "cxn" {
            continue;
        }
        let ang_60k = env.eval_operand(&parse_guide_operand(cxn.attr("ang").unwrap_or("0")));
        if let Some(pos_el) = cxn.child_elements().find(|c| c.local_name() == "pos") {
            let rx = env.eval_operand(&parse_guide_operand(pos_el.attr("x").unwrap_or("0")));
            let ry = env.eval_operand(&parse_guide_operand(pos_el.attr("y").unwrap_or("0")));
            out.push(FormulaConnectionSite {
                point: scale_pt(rx, ry, sx, sy),
                angle_deg: ang_60k / 60_000.0,
            });
        }
    }
    out
}

/// Evaluates `<a:ahLst>` adjustment handle constraints (`ahXY` and `ahPolar`).
pub fn eval_adjust_handles_from_xml(
    cust_el: &XmlElement,
    env: &FormulaEnv,
    w_twip: Twip,
    h_twip: Twip,
) -> Vec<FormulaAdjustHandle> {
    let Some(ah_lst) = cust_el.child_elements().find(|c| c.local_name() == "ahLst") else {
        return Vec::new();
    };
    let sx = (w_twip.0.max(1) as f64) / env.w.max(1.0);
    let sy = (h_twip.0.max(1) as f64) / env.h.max(1.0);
    ah_lst
        .child_elements()
        .filter_map(|ah| parse_single_adjust_handle(ah, env, sx, sy))
        .collect()
}

fn parse_single_adjust_handle(
    ah: &XmlElement,
    env: &FormulaEnv,
    sx: f64,
    sy: f64,
) -> Option<FormulaAdjustHandle> {
    let is_polar = match ah.local_name() {
        "ahPolar" => true,
        "ahXY" => false,
        _ => return None,
    };
    let pos = ah
        .child_elements()
        .find(|c| c.local_name() == "pos")
        .map(|p| {
            let rx = env.eval_operand(&parse_guide_operand(p.attr("x").unwrap_or("0")));
            let ry = env.eval_operand(&parse_guide_operand(p.attr("y").unwrap_or("0")));
            scale_pt(rx, ry, sx, sy)
        })
        .unwrap_or(PointTwip::new(0, 0));
    let (r1, r2, lo1, hi1, lo2, hi2) = if is_polar {
        ("gdRefR", "gdRefAng", "minR", "maxR", "minAng", "maxAng")
    } else {
        ("gdRefX", "gdRefY", "minX", "maxX", "minY", "maxY")
    };
    Some(FormulaAdjustHandle {
        is_polar,
        gd_ref_1: ah.attr(r1).map(str::to_string),
        gd_ref_2: ah.attr(r2).map(str::to_string),
        min_1: env.eval_operand(&parse_guide_operand(ah.attr(lo1).unwrap_or("0"))),
        max_1: env.eval_operand(&parse_guide_operand(ah.attr(hi1).unwrap_or("100000"))),
        min_2: env.eval_operand(&parse_guide_operand(ah.attr(lo2).unwrap_or("0"))),
        max_2: env.eval_operand(&parse_guide_operand(ah.attr(hi2).unwrap_or("100000"))),
        pos,
    })
}

fn parse_formula_path_cmd(el: &XmlElement) -> Option<FormulaPathCmd> {
    match el.local_name() {
        "moveTo" => parse_first_formula_pt(el).map(|(x, y)| FormulaPathCmd::MoveTo { x, y }),
        "lnTo" => parse_first_formula_pt(el).map(|(x, y)| FormulaPathCmd::LineTo { x, y }),
        "arcTo" => Some(FormulaPathCmd::ArcTo {
            wr: parse_guide_operand(el.attr("wR").unwrap_or("0")),
            hr: parse_guide_operand(el.attr("hR").unwrap_or("0")),
            st_ang: parse_guide_operand(el.attr("stAng").unwrap_or("0")),
            sw_ang: parse_guide_operand(el.attr("swAng").unwrap_or("0")),
        }),
        "quadBezTo" => parse_quad_cmd(el),
        "cubicBezTo" => parse_cubic_cmd(el),
        "close" => Some(FormulaPathCmd::Close),
        _ => None,
    }
}

fn parse_quad_cmd(el: &XmlElement) -> Option<FormulaPathCmd> {
    let pts = parse_all_formula_pts(el);
    (pts.len() >= 2).then(|| FormulaPathCmd::QuadBezTo {
        cx: pts[0].0.clone(),
        cy: pts[0].1.clone(),
        x: pts[1].0.clone(),
        y: pts[1].1.clone(),
    })
}

fn parse_cubic_cmd(el: &XmlElement) -> Option<FormulaPathCmd> {
    let pts = parse_all_formula_pts(el);
    (pts.len() >= 3).then(|| FormulaPathCmd::CubicBezTo {
        c1x: pts[0].0.clone(),
        c1y: pts[0].1.clone(),
        c2x: pts[1].0.clone(),
        c2y: pts[1].1.clone(),
        x: pts[2].0.clone(),
        y: pts[2].1.clone(),
    })
}

/// Tessellates a single parameterized `FormulaSubPath` into Twip contours.
pub fn tessellate_formula_subpath(
    sp: &FormulaSubPath,
    env: &FormulaEnv,
    w_twip: Twip,
    h_twip: Twip,
    fill_hex: &Option<String>,
    stroke_tuple: &Option<(String, Twip, DashPatternBits)>,
    out: &mut Vec<TessellatedContour>,
) {
    let sx = (w_twip.0.max(1) as f64) / sp.coord_w.unwrap_or(env.w.max(1.0));
    let sy = (h_twip.0.max(1) as f64) / sp.coord_h.unwrap_or(env.h.max(1.0));
    let mut cur_pts: Vec<PointTwip> = Vec::new();
    let mut cur_raw = (0.0f64, 0.0f64);
    let mut closed = false;
    for cmd in &sp.cmds {
        apply_formula_cmd(
            cmd,
            env,
            (sx, sy),
            sp,
            fill_hex,
            stroke_tuple,
            &mut cur_raw,
            &mut cur_pts,
            &mut closed,
            out,
        );
    }
    flush_contour(cur_pts, closed, sp, fill_hex, stroke_tuple, out);
}

#[allow(clippy::too_many_arguments)]
fn apply_formula_cmd(
    cmd: &FormulaPathCmd,
    env: &FormulaEnv,
    scale: (f64, f64),
    sp: &FormulaSubPath,
    fill_hex: &Option<String>,
    stroke_tuple: &Option<(String, Twip, DashPatternBits)>,
    cur_raw: &mut (f64, f64),
    cur_pts: &mut Vec<PointTwip>,
    closed: &mut bool,
    out: &mut Vec<TessellatedContour>,
) {
    let (sx, sy) = scale;
    match cmd {
        FormulaPathCmd::MoveTo { x, y } => {
            if cur_pts.len() >= 2 {
                flush_contour(
                    std::mem::take(cur_pts),
                    *closed,
                    sp,
                    fill_hex,
                    stroke_tuple,
                    out,
                );
                *closed = false;
            }
            cur_pts.clear();
            *cur_raw = (env.eval_operand(x), env.eval_operand(y));
            cur_pts.push(scale_pt(cur_raw.0, cur_raw.1, sx, sy));
        }
        FormulaPathCmd::LineTo { x, y } => {
            *cur_raw = (env.eval_operand(x), env.eval_operand(y));
            cur_pts.push(scale_pt(cur_raw.0, cur_raw.1, sx, sy));
        }
        FormulaPathCmd::ArcTo {
            wr,
            hr,
            st_ang,
            sw_ang,
        } => {
            *cur_raw = append_ooxml_arc(
                *cur_raw,
                env.eval_operand(wr).abs(),
                env.eval_operand(hr).abs(),
                env.eval_operand(st_ang),
                env.eval_operand(sw_ang),
                sx,
                sy,
                cur_pts,
            );
        }
        FormulaPathCmd::QuadBezTo { cx, cy, x, y } => {
            let end = (env.eval_operand(x), env.eval_operand(y));
            append_quad_bezier(
                *cur_raw,
                (env.eval_operand(cx), env.eval_operand(cy)),
                end,
                sx,
                sy,
                cur_pts,
            );
            *cur_raw = end;
        }
        FormulaPathCmd::CubicBezTo {
            c1x,
            c1y,
            c2x,
            c2y,
            x,
            y,
        } => {
            let end = (env.eval_operand(x), env.eval_operand(y));
            append_cubic_bezier(
                *cur_raw,
                (env.eval_operand(c1x), env.eval_operand(c1y)),
                (env.eval_operand(c2x), env.eval_operand(c2y)),
                end,
                sx,
                sy,
                cur_pts,
            );
            *cur_raw = end;
        }
        FormulaPathCmd::Close => *closed = true,
    }
}

/// Evaluates an OOXML elliptical `arcTo` starting at `cur` with radii `(wr, hr)` and 60k-degree angles.
#[allow(clippy::too_many_arguments)]
pub fn append_ooxml_arc(
    cur: (f64, f64),
    wr: f64,
    hr: f64,
    st_ang_60k: f64,
    sw_ang_60k: f64,
    sx: f64,
    sy: f64,
    out_pts: &mut Vec<PointTwip>,
) -> (f64, f64) {
    if wr < 1e-6 || hr < 1e-6 || sw_ang_60k.abs() < 1e-3 {
        return cur;
    }
    let st = ooxml_ang_to_rad(st_ang_60k);
    let sw = ooxml_ang_to_rad(sw_ang_60k);
    let cx = cur.0 - wr * st.cos();
    let cy = cur.1 - hr * st.sin();
    let steps = ((sw.abs() / (std::f64::consts::PI / 16.0)).ceil() as usize).clamp(4, 64);
    let mut last = cur;
    for s in 1..=steps {
        let ang = st + sw * (s as f64) / (steps as f64);
        let rx = cx + wr * ang.cos();
        let ry = cy + hr * ang.sin();
        out_pts.push(scale_pt(rx, ry, sx, sy));
        last = (rx, ry);
    }
    last
}

fn append_quad_bezier(
    p0: (f64, f64),
    pc: (f64, f64),
    p1: (f64, f64),
    sx: f64,
    sy: f64,
    out: &mut Vec<PointTwip>,
) {
    for step in 1..=10 {
        let t = (step as f64) / 10.0;
        let inv = 1.0 - t;
        let rx = inv * inv * p0.0 + 2.0 * inv * t * pc.0 + t * t * p1.0;
        let ry = inv * inv * p0.1 + 2.0 * inv * t * pc.1 + t * t * p1.1;
        out.push(scale_pt(rx, ry, sx, sy));
    }
}

fn append_cubic_bezier(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    sx: f64,
    sy: f64,
    out: &mut Vec<PointTwip>,
) {
    for step in 1..=12 {
        let t = (step as f64) / 12.0;
        let inv = 1.0 - t;
        let inv2 = inv * inv;
        let t2 = t * t;
        let rx = inv2 * inv * p0.0 + 3.0 * inv2 * t * p1.0 + 3.0 * inv * t2 * p2.0 + t2 * t * p3.0;
        let ry = inv2 * inv * p0.1 + 3.0 * inv2 * t * p1.1 + 3.0 * inv * t2 * p2.1 + t2 * t * p3.1;
        out.push(scale_pt(rx, ry, sx, sy));
    }
}

fn flush_contour(
    pts: Vec<PointTwip>,
    closed: bool,
    sp: &FormulaSubPath,
    fill_hex: &Option<String>,
    stroke_tuple: &Option<(String, Twip, DashPatternBits)>,
    out: &mut Vec<TessellatedContour>,
) {
    if pts.len() < 2 {
        return;
    }
    out.push(TessellatedContour {
        points: pts,
        closed,
        fill_hex: if closed && sp.fill {
            fill_hex.clone()
        } else {
            None
        },
        stroke: if sp.stroke {
            stroke_tuple.clone()
        } else {
            None
        },
    });
}

fn parse_first_formula_pt(el: &XmlElement) -> Option<(GuideOperand, GuideOperand)> {
    parse_all_formula_pts(el).into_iter().next()
}

fn parse_all_formula_pts(el: &XmlElement) -> Vec<(GuideOperand, GuideOperand)> {
    let mut out = Vec::new();
    for c in el.child_elements() {
        if c.local_name() == "pt" {
            let x = parse_guide_operand(c.attr("x").unwrap_or("0"));
            let y = parse_guide_operand(c.attr("y").unwrap_or("0"));
            out.push((x, y));
        }
    }
    out
}

fn scale_pt(rx: f64, ry: f64, sx: f64, sy: f64) -> PointTwip {
    PointTwip::new((rx * sx).round() as i32, (ry * sy).round() as i32)
}

fn safe_div(num: f64, den: f64) -> f64 {
    if den.abs() < 1e-12 {
        0.0
    } else {
        num / den
    }
}

fn ooxml_ang_to_rad(ang_60k: f64) -> f64 {
    (ang_60k / 60_000.0).to_radians()
}

fn rad_to_ooxml_ang(rad: f64) -> f64 {
    rad.to_degrees() * 60_000.0
}
