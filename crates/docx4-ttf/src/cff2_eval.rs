//! Full CFF / CFF2 Type 2 CharString evaluator with stem-hint/mask tracking, arithmetic and
//! transient storage operators, CFF2 `vsindex`/`blend` variable interpolation, adaptive cubic
//! flattening, and cubic-to-quadratic Bezier approximation.

use crate::cff_outline::{subr_bias, CffEvaluatedOutline, CffOutlineError, CffPathSegment};
use crate::var_engine::ItemVariationStore;
use crate::{GlyphOutline, LineSegmentF32};

const MAX_CFF2_STACK: usize = 513;
const MAX_CFF2_DEPTH: usize = 16;
const TRANSIENT_SLOTS: usize = 32;

/// Recorded stem hint band from `hstem`/`vstem`/`hstemhm`/`vstemhm`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StemHint {
    pub is_vertical: bool,
    pub edge_start: f32,
    pub edge_end: f32,
}

/// Active hint/counter mask snapshot captured on `hintmask` / `cntrmask`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintMaskEvent {
    pub is_counter_mask: bool,
    pub mask_bytes: Vec<u8>,
}

/// Complete CFF/CFF2 evaluation output including path, hints, and width delta.
#[derive(Debug, Clone, PartialEq)]
pub struct Cff2EvaluatedGlyph {
    pub outline: CffEvaluatedOutline,
    pub stems: Vec<StemHint>,
    pub hint_masks: Vec<HintMaskEvent>,
}

/// Variation context for CFF2 `vsindex` (op 15) and `blend` (op 16) operators.
#[derive(Debug, Clone)]
pub struct Cff2BlendContext<'a> {
    pub store: &'a ItemVariationStore,
    pub normalized_coords: &'a [f32],
    pub default_vsindex: u16,
}

/// Evaluates a CFF1 or CFF2 Type 2 CharString with optional variable-font blending.
pub fn evaluate_cff2_charstring(
    program: &[u8],
    local_subrs: &[&[u8]],
    global_subrs: &[&[u8]],
    blend_ctx: Option<&Cff2BlendContext<'_>>,
) -> Result<Cff2EvaluatedGlyph, CffOutlineError> {
    let mut vm = Cff2Vm {
        stack: Vec::with_capacity(64),
        transient: [0.0f32; TRANSIENT_SLOTS],
        segments: Vec::new(),
        stems: Vec::new(),
        hint_masks: Vec::new(),
        cur_x: 0.0,
        cur_y: 0.0,
        last_hstem: 0.0,
        last_vstem: 0.0,
        open_contour: false,
        is_cff2: blend_ctx.is_some(),
        seen_width: blend_ctx.is_some(),
        width_delta: None,
        vsindex: blend_ctx.map(|c| c.default_vsindex).unwrap_or(0),
        local_subrs,
        global_subrs,
        blend_ctx,
    };
    vm.exec(program, 0)?;
    if vm.open_contour {
        vm.segments.push(CffPathSegment::Close);
    }
    let bbox = compute_path_bbox(&vm.segments);
    Ok(Cff2EvaluatedGlyph {
        outline: CffEvaluatedOutline {
            width_delta: vm.width_delta,
            segments: vm.segments,
            bbox,
        },
        stems: vm.stems,
        hint_masks: vm.hint_masks,
    })
}

/// Converts a `CffEvaluatedOutline` into a flattened `GlyphOutline` with adaptive cubic tolerance.
pub fn flatten_cff_outline_adaptive(
    outline: &CffEvaluatedOutline,
    flatness_units: f32,
) -> GlyphOutline {
    let tol = flatness_units.max(0.25);
    let mut lines = Vec::new();
    let mut cur = (0.0f32, 0.0f32);
    let mut start = (0.0f32, 0.0f32);
    let mut has_start = false;
    for seg in &outline.segments {
        match *seg {
            CffPathSegment::MoveTo { x, y } => {
                cur = (x, y);
                start = (x, y);
                has_start = true;
            }
            CffPathSegment::LineTo { x, y } => {
                push_non_degenerate(&mut lines, cur.0, cur.1, x, y);
                cur = (x, y);
            }
            CffPathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                flatten_cubic_adaptive(cur, (x1, y1), (x2, y2), (x, y), tol, 0, &mut lines);
                cur = (x, y);
            }
            CffPathSegment::Close => {
                if has_start {
                    push_non_degenerate(&mut lines, cur.0, cur.1, start.0, start.1);
                    cur = start;
                }
            }
        }
    }
    build_glyph_outline_from_lines(lines)
}

/// Approximates a cubic Bezier curve as 2 quadratic Bezier segments `(ctrl, end)`.
pub fn cubic_to_quadratics(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
) -> [((f32, f32), (f32, f32)); 2] {
    let q0 = lerp_pt(p0, p1, 0.75);
    let q1 = lerp_pt(p3, p2, 0.75);
    let mid = lerp_pt(q0, q1, 0.5);
    [(q0, mid), (q1, p3)]
}

/// Adaptively flattens a cubic Bezier curve via de Casteljau subdivision until within `tol`.
pub fn flatten_cubic_adaptive(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    tol: f32,
    depth: u8,
    out: &mut Vec<LineSegmentF32>,
) {
    if depth >= 7 || cubic_flatness_sq(p0, p1, p2, p3) <= tol * tol {
        push_non_degenerate(out, p0.0, p0.1, p3.0, p3.1);
        return;
    }
    let m01 = lerp_pt(p0, p1, 0.5);
    let m12 = lerp_pt(p1, p2, 0.5);
    let m23 = lerp_pt(p2, p3, 0.5);
    let m012 = lerp_pt(m01, m12, 0.5);
    let m123 = lerp_pt(m12, m23, 0.5);
    let mid = lerp_pt(m012, m123, 0.5);
    flatten_cubic_adaptive(p0, m01, m012, mid, tol, depth + 1, out);
    flatten_cubic_adaptive(mid, m123, m23, p3, tol, depth + 1, out);
}

fn cubic_flatness_sq(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)) -> f32 {
    let ux = 3.0 * p1.0 - 2.0 * p0.0 - p3.0;
    let uy = 3.0 * p1.1 - 2.0 * p0.1 - p3.1;
    let vx = 3.0 * p2.0 - 2.0 * p3.0 - p0.0;
    let vy = 3.0 * p2.1 - 2.0 * p3.1 - p0.1;
    let max_x = ux.abs().max(vx.abs());
    let max_y = uy.abs().max(vy.abs());
    (max_x * max_x + max_y * max_y) / 16.0
}

#[inline]
fn lerp_pt(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

#[inline]
fn push_non_degenerate(out: &mut Vec<LineSegmentF32>, x0: f32, y0: f32, x1: f32, y1: f32) {
    if (x1 - x0).abs() > 1e-4 || (y1 - y0).abs() > 1e-4 {
        out.push(LineSegmentF32 { x0, y0, x1, y1 });
    }
}

fn build_glyph_outline_from_lines(segments: Vec<LineSegmentF32>) -> GlyphOutline {
    if segments.is_empty() {
        return GlyphOutline::default();
    }
    let mut xmin = f32::INFINITY;
    let mut ymin = f32::INFINITY;
    let mut xmax = f32::NEG_INFINITY;
    let mut ymax = f32::NEG_INFINITY;
    for s in &segments {
        xmin = xmin.min(s.x0).min(s.x1);
        ymin = ymin.min(s.y0).min(s.y1);
        xmax = xmax.max(s.x0).max(s.x1);
        ymax = ymax.max(s.y0).max(s.y1);
    }
    GlyphOutline {
        xmin: xmin.floor() as i16,
        ymin: ymin.floor() as i16,
        xmax: xmax.ceil() as i16,
        ymax: ymax.ceil() as i16,
        segments,
    }
}

fn compute_path_bbox(segs: &[CffPathSegment]) -> Option<(f32, f32, f32, f32)> {
    let mut b = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    let mut any = false;
    let mut mark = |x: f32, y: f32| {
        any = true;
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    };
    for seg in segs {
        match *seg {
            CffPathSegment::MoveTo { x, y } | CffPathSegment::LineTo { x, y } => mark(x, y),
            CffPathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                mark(x1, y1);
                mark(x2, y2);
                mark(x, y);
            }
            CffPathSegment::Close => {}
        }
    }
    any.then_some(b)
}

struct Cff2Vm<'a> {
    stack: Vec<f32>,
    transient: [f32; TRANSIENT_SLOTS],
    segments: Vec<CffPathSegment>,
    stems: Vec<StemHint>,
    hint_masks: Vec<HintMaskEvent>,
    cur_x: f32,
    cur_y: f32,
    last_hstem: f32,
    last_vstem: f32,
    open_contour: bool,
    is_cff2: bool,
    seen_width: bool,
    width_delta: Option<f32>,
    vsindex: u16,
    local_subrs: &'a [&'a [u8]],
    global_subrs: &'a [&'a [u8]],
    blend_ctx: Option<&'a Cff2BlendContext<'a>>,
}

impl<'a> Cff2Vm<'a> {
    fn push(&mut self, v: f32) -> Result<(), CffOutlineError> {
        if self.stack.len() >= MAX_CFF2_STACK {
            return Err(CffOutlineError::StackOverflow);
        }
        self.stack.push(v);
        Ok(())
    }

    fn pop(&mut self) -> Result<f32, CffOutlineError> {
        self.stack.pop().ok_or(CffOutlineError::StackUnderflow)
    }

    fn check_width(&mut self, mod_n: usize, exact: Option<usize>) {
        if self.seen_width || self.is_cff2 {
            return;
        }
        self.seen_width = true;
        let has_w = match exact {
            Some(ex) => self.stack.len() > ex,
            None => mod_n > 0 && (self.stack.len() % mod_n == 1),
        };
        if has_w && !self.stack.is_empty() {
            self.width_delta = Some(self.stack.remove(0));
        }
    }

    fn move_rel(&mut self, dx: f32, dy: f32) {
        if self.open_contour {
            self.segments.push(CffPathSegment::Close);
        }
        self.cur_x += dx;
        self.cur_y += dy;
        self.segments.push(CffPathSegment::MoveTo {
            x: self.cur_x,
            y: self.cur_y,
        });
        self.open_contour = true;
    }

    fn line_rel(&mut self, dx: f32, dy: f32) {
        self.cur_x += dx;
        self.cur_y += dy;
        self.segments.push(CffPathSegment::LineTo {
            x: self.cur_x,
            y: self.cur_y,
        });
    }

    fn curve_rel(&mut self, dx1: f32, dy1: f32, dx2: f32, dy2: f32, dx3: f32, dy3: f32) {
        let x1 = self.cur_x + dx1;
        let y1 = self.cur_y + dy1;
        let x2 = x1 + dx2;
        let y2 = y1 + dy2;
        let x = x2 + dx3;
        let y = y2 + dy3;
        self.cur_x = x;
        self.cur_y = y;
        self.segments.push(CffPathSegment::CurveTo {
            x1,
            y1,
            x2,
            y2,
            x,
            y,
        });
    }

    fn record_stems(&mut self, is_vertical: bool) {
        self.check_width(2, None);
        let args: Vec<f32> = std::mem::take(&mut self.stack);
        let cursor = if is_vertical {
            &mut self.last_vstem
        } else {
            &mut self.last_hstem
        };
        let mut i = 0;
        while i + 1 < args.len() {
            let start = *cursor + args[i];
            let end = start + args[i + 1];
            *cursor = end;
            self.stems.push(StemHint {
                is_vertical,
                edge_start: start,
                edge_end: end,
            });
            i += 2;
        }
    }

    fn exec(&mut self, code: &[u8], depth: usize) -> Result<bool, CffOutlineError> {
        if depth > MAX_CFF2_DEPTH {
            return Err(CffOutlineError::SubrDepthExceeded);
        }
        let mut pc = 0usize;
        while pc < code.len() {
            let b0 = code[pc];
            pc += 1;
            if b0 >= 32 {
                pc = self.decode_number(code, b0, pc)?;
                continue;
            }
            if b0 == 28 {
                if pc + 2 > code.len() {
                    return Err(CffOutlineError::TruncatedCharString);
                }
                let v = i16::from_be_bytes([code[pc], code[pc + 1]]) as f32;
                pc += 2;
                self.push(v)?;
                continue;
            }
            if self.exec_operator(code, b0, &mut pc, depth)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn decode_number(
        &mut self,
        code: &[u8],
        b0: u8,
        mut pc: usize,
    ) -> Result<usize, CffOutlineError> {
        match b0 {
            32..=246 => self.push(((b0 as i32) - 139) as f32)?,
            247..=250 => {
                let b1 = *code.get(pc).ok_or(CffOutlineError::TruncatedCharString)? as i32;
                pc += 1;
                self.push((((b0 as i32) - 247) * 256 + b1 + 108) as f32)?;
            }
            251..=254 => {
                let b1 = *code.get(pc).ok_or(CffOutlineError::TruncatedCharString)? as i32;
                pc += 1;
                self.push((-((b0 as i32) - 251) * 256 - b1 - 108) as f32)?;
            }
            255 => {
                if pc + 4 > code.len() {
                    return Err(CffOutlineError::TruncatedCharString);
                }
                let raw = i32::from_be_bytes([code[pc], code[pc + 1], code[pc + 2], code[pc + 3]]);
                pc += 4;
                self.push((raw as f32) / 65536.0)?;
            }
            _ => {}
        }
        Ok(pc)
    }

    fn exec_operator(
        &mut self,
        code: &[u8],
        op: u8,
        pc: &mut usize,
        depth: usize,
    ) -> Result<bool, CffOutlineError> {
        match op {
            1 | 18 => self.record_stems(false),
            3 | 23 => self.record_stems(true),
            19 | 20 => self.exec_hint_mask(code, op == 20, pc)?,
            10 => return self.call_subr(true, depth),
            29 => return self.call_subr(false, depth),
            11 => return Ok(false),
            14 => {
                self.check_width(0, Some(0));
                self.stack.clear();
                return Ok(true);
            }
            15 => self.exec_vsindex()?,
            16 => self.exec_blend()?,
            12 => {
                let op2 = *code.get(*pc).ok_or(CffOutlineError::TruncatedCharString)?;
                *pc += 1;
                self.exec_escape_op(op2)?;
            }
            _ => self.exec_path_op(op)?,
        }
        Ok(false)
    }

    fn exec_hint_mask(
        &mut self,
        code: &[u8],
        is_counter_mask: bool,
        pc: &mut usize,
    ) -> Result<(), CffOutlineError> {
        if !self.stack.is_empty() {
            self.record_stems(true);
        }
        let nbytes = self.stems.len().div_ceil(8);
        if *pc + nbytes > code.len() {
            return Err(CffOutlineError::TruncatedCharString);
        }
        self.hint_masks.push(HintMaskEvent {
            is_counter_mask,
            mask_bytes: code[*pc..*pc + nbytes].to_vec(),
        });
        *pc += nbytes;
        Ok(())
    }

    fn call_subr(&mut self, local: bool, depth: usize) -> Result<bool, CffOutlineError> {
        let raw = self.pop()? as i32;
        let table = if local {
            self.local_subrs
        } else {
            self.global_subrs
        };
        let idx = raw + subr_bias(table.len());
        if idx < 0 || (idx as usize) >= table.len() {
            return Err(CffOutlineError::InvalidSubrIndex);
        }
        self.exec(table[idx as usize], depth + 1)
    }

    fn exec_vsindex(&mut self) -> Result<(), CffOutlineError> {
        let idx = self.pop()? as i32;
        if idx >= 0 {
            self.vsindex = idx as u16;
        }
        Ok(())
    }

    fn exec_blend(&mut self) -> Result<(), CffOutlineError> {
        let n = self.pop()? as usize;
        let ctx = match self.blend_ctx {
            Some(c) => c,
            None => return Err(CffOutlineError::StackUnderflow),
        };
        let sub = ctx
            .store
            .data_subtables
            .get(self.vsindex as usize)
            .ok_or(CffOutlineError::InvalidSubrIndex)?;
        let k = sub.region_indices.len();
        let needed = n.checked_mul(k + 1).ok_or(CffOutlineError::StackOverflow)?;
        if self.stack.len() < needed {
            return Err(CffOutlineError::StackUnderflow);
        }
        let base_start = self.stack.len() - needed;
        let deltas_start = base_start + n;
        let mut scalars = Vec::with_capacity(k);
        for &ridx in &sub.region_indices {
            let s = ctx
                .store
                .regions
                .get(ridx as usize)
                .map(|r| r.evaluate_scalar(ctx.normalized_coords))
                .unwrap_or(0.0);
            scalars.push(s);
        }
        for i in 0..n {
            let mut acc = self.stack[base_start + i];
            for (r, &s) in scalars.iter().enumerate() {
                acc += self.stack[deltas_start + i * k + r] * s;
            }
            self.stack[base_start + i] = acc;
        }
        self.stack.truncate(deltas_start);
        Ok(())
    }

    fn exec_path_op(&mut self, op: u8) -> Result<(), CffOutlineError> {
        match op {
            4 | 21 | 22 => self.exec_move_op(op),
            5..=7 => self.exec_line_op(op),
            8 | 24 | 25 | 26 | 27 | 30 | 31 => self.exec_curve_op(op),
            _ => {
                self.stack.clear();
                Ok(())
            }
        }
    }

    fn exec_move_op(&mut self, op: u8) -> Result<(), CffOutlineError> {
        match op {
            4 => {
                self.check_width(0, Some(1));
                let dy = *self.stack.first().ok_or(CffOutlineError::StackUnderflow)?;
                self.stack.clear();
                self.move_rel(0.0, dy);
            }
            22 => {
                self.check_width(0, Some(1));
                let dx = *self.stack.first().ok_or(CffOutlineError::StackUnderflow)?;
                self.stack.clear();
                self.move_rel(dx, 0.0);
            }
            21 => {
                self.check_width(0, Some(2));
                if self.stack.len() < 2 {
                    return Err(CffOutlineError::StackUnderflow);
                }
                let (dx, dy) = (self.stack[0], self.stack[1]);
                self.stack.clear();
                self.move_rel(dx, dy);
            }
            _ => {}
        }
        Ok(())
    }

    fn exec_line_op(&mut self, op: u8) -> Result<(), CffOutlineError> {
        let args: Vec<f32> = std::mem::take(&mut self.stack);
        match op {
            5 => {
                let mut i = 0;
                while i + 1 < args.len() {
                    self.line_rel(args[i], args[i + 1]);
                    i += 2;
                }
            }
            6 | 7 => {
                let mut horiz = op == 6;
                for d in args {
                    if horiz {
                        self.line_rel(d, 0.0);
                    } else {
                        self.line_rel(0.0, d);
                    }
                    horiz = !horiz;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn exec_curve_op(&mut self, op: u8) -> Result<(), CffOutlineError> {
        let a: Vec<f32> = std::mem::take(&mut self.stack);
        match op {
            8 => self.apply_rrcurveto(&a),
            24 => self.apply_rcurveline(&a),
            25 => self.apply_rlinecurve(&a),
            26 => self.apply_vvcurveto(&a),
            27 => self.apply_hhcurveto(&a),
            30 | 31 => self.apply_vh_hv_curveto(&a, op == 31),
            _ => {}
        }
        Ok(())
    }

    fn apply_rrcurveto(&mut self, a: &[f32]) {
        let mut i = 0;
        while i + 5 < a.len() {
            self.curve_rel(a[i], a[i + 1], a[i + 2], a[i + 3], a[i + 4], a[i + 5]);
            i += 6;
        }
    }

    fn apply_rcurveline(&mut self, a: &[f32]) {
        let mut i = 0;
        while i + 7 < a.len() {
            self.curve_rel(a[i], a[i + 1], a[i + 2], a[i + 3], a[i + 4], a[i + 5]);
            i += 6;
        }
        if i + 1 < a.len() {
            self.line_rel(a[i], a[i + 1]);
        }
    }

    fn apply_rlinecurve(&mut self, a: &[f32]) {
        let mut i = 0;
        while i + 7 < a.len() {
            self.line_rel(a[i], a[i + 1]);
            i += 2;
        }
        if i + 5 < a.len() {
            self.curve_rel(a[i], a[i + 1], a[i + 2], a[i + 3], a[i + 4], a[i + 5]);
        }
    }

    fn apply_vvcurveto(&mut self, a: &[f32]) {
        let mut i = 0;
        let mut dx1 = if a.len() % 4 == 1 {
            i = 1;
            a[0]
        } else {
            0.0
        };
        while i + 3 < a.len() {
            self.curve_rel(dx1, a[i], a[i + 1], a[i + 2], 0.0, a[i + 3]);
            dx1 = 0.0;
            i += 4;
        }
    }

    fn apply_hhcurveto(&mut self, a: &[f32]) {
        let mut i = 0;
        let mut dy1 = if a.len() % 4 == 1 {
            i = 1;
            a[0]
        } else {
            0.0
        };
        while i + 3 < a.len() {
            self.curve_rel(a[i], dy1, a[i + 1], a[i + 2], a[i + 3], 0.0);
            dy1 = 0.0;
            i += 4;
        }
    }

    fn apply_vh_hv_curveto(&mut self, a: &[f32], mut horiz: bool) {
        let mut i = 0;
        while i + 3 < a.len() {
            let is_last5 = i + 5 == a.len();
            let extra = if is_last5 { a[i + 4] } else { 0.0 };
            if horiz {
                self.curve_rel(a[i], 0.0, a[i + 1], a[i + 2], extra, a[i + 3]);
            } else {
                self.curve_rel(0.0, a[i], a[i + 1], a[i + 2], a[i + 3], extra);
            }
            i += if is_last5 { 5 } else { 4 };
            horiz = !horiz;
        }
    }

    fn exec_escape_op(&mut self, op2: u8) -> Result<(), CffOutlineError> {
        match op2 {
            34..=37 => self.exec_flex_op(op2),
            9..=30 => self.exec_arith_stack_op(op2),
            _ => {
                self.stack.clear();
                Ok(())
            }
        }
    }

    fn exec_flex_op(&mut self, op2: u8) -> Result<(), CffOutlineError> {
        let a: Vec<f32> = std::mem::take(&mut self.stack);
        match op2 {
            34 if a.len() >= 7 => {
                self.curve_rel(a[0], 0.0, a[1], a[2], a[3], 0.0);
                self.curve_rel(a[4], 0.0, a[5], -a[2], a[6], 0.0);
            }
            35 if a.len() >= 12 => {
                self.curve_rel(a[0], a[1], a[2], a[3], a[4], a[5]);
                self.curve_rel(a[6], a[7], a[8], a[9], a[10], a[11]);
            }
            36 if a.len() >= 9 => {
                self.curve_rel(a[0], a[1], a[2], a[3], a[4], 0.0);
                self.curve_rel(a[5], 0.0, a[6], a[7], a[8], -(a[1] + a[3] + a[7]));
            }
            37 if a.len() >= 11 => {
                let dx = a[0] + a[2] + a[4] + a[6] + a[8];
                let dy = a[1] + a[3] + a[5] + a[7] + a[9];
                self.curve_rel(a[0], a[1], a[2], a[3], a[4], a[5]);
                if dx.abs() > dy.abs() {
                    self.curve_rel(a[6], a[7], a[8], a[9], a[10], -dy);
                } else {
                    self.curve_rel(a[6], a[7], a[8], a[9], -dx, a[10]);
                }
            }
            _ => return Err(CffOutlineError::StackUnderflow),
        }
        Ok(())
    }

    fn exec_arith_stack_op(&mut self, op2: u8) -> Result<(), CffOutlineError> {
        match op2 {
            9 | 10 | 11 | 12 | 14 | 15 | 24 | 26 => self.exec_math_op(op2),
            18 | 20 | 21 | 22 | 27 | 28 | 29 | 30 => self.exec_stack_storage_op(op2),
            _ => Ok(()),
        }
    }

    fn exec_math_op(&mut self, op2: u8) -> Result<(), CffOutlineError> {
        match op2 {
            9 => {
                let v = self.pop()?.abs();
                self.push(v)
            }
            10 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(a + b)
            }
            11 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(a - b)
            }
            12 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(if b.abs() > 1e-12 { a / b } else { 0.0 })
            }
            14 => {
                let v = -self.pop()?;
                self.push(v)
            }
            15 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(if (a - b).abs() < 1e-6 { 1.0 } else { 0.0 })
            }
            24 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(a * b)
            }
            26 => {
                let v = self.pop()?.max(0.0).sqrt();
                self.push(v)
            }
            _ => Ok(()),
        }
    }

    fn exec_stack_storage_op(&mut self, op2: u8) -> Result<(), CffOutlineError> {
        match op2 {
            18 => {
                self.pop()?;
                Ok(())
            }
            20 => {
                let idx = (self.pop()? as usize).min(TRANSIENT_SLOTS - 1);
                self.transient[idx] = self.pop()?;
                Ok(())
            }
            21 => {
                let idx = (self.pop()? as usize).min(TRANSIENT_SLOTS - 1);
                self.push(self.transient[idx])
            }
            22 => {
                let (v2, v1, s2, s1) = (self.pop()?, self.pop()?, self.pop()?, self.pop()?);
                self.push(if v1 <= v2 { s1 } else { s2 })
            }
            27 => self.push(*self.stack.last().ok_or(CffOutlineError::StackUnderflow)?),
            28 => {
                let (b, a) = (self.pop()?, self.pop()?);
                self.push(b)?;
                self.push(a)
            }
            29 | 30 => self.exec_index_or_roll(op2 == 30),
            _ => Ok(()),
        }
    }

    fn exec_index_or_roll(&mut self, is_roll: bool) -> Result<(), CffOutlineError> {
        if !is_roll {
            let i = (self.pop()? as isize).max(0) as usize;
            let pos = self
                .stack
                .len()
                .checked_sub(1 + i)
                .ok_or(CffOutlineError::StackUnderflow)?;
            return self.push(self.stack[pos]);
        }
        let (shift, n) = (self.pop()? as isize, self.pop()? as usize);
        if n > 0 && n <= self.stack.len() {
            let start = self.stack.len() - n;
            let k = shift.rem_euclid(n as isize) as usize;
            self.stack[start..].rotate_right(k);
        }
        Ok(())
    }
}
