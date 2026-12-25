// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust Adobe Tech Note #5176 (`CFF `) & #5177 (Type 2 CharString) interpreter.

use super::{read_u16_be, CffParsedMeta, GlyphOutline, LineSegmentF32, TableSlice};

pub(super) fn parse_cff_metadata(data: &[u8], cff: TableSlice) -> Option<CffParsedMeta> {
    let base = cff.offset;
    if cff.length < 4 || base + cff.length > data.len() {
        return None;
    }
    let major = data[base];
    let hdr_size = data[base + 2] as usize;
    if major != 1 || hdr_size < 4 || base + hdr_size > data.len() {
        return None;
    }

    let (_, after_name) = cff_index_bounds(data, base + hdr_size)?;
    let (top_count, after_top) = cff_index_bounds(data, after_name)?;
    if top_count == 0 {
        return None;
    }
    let top_dict_bytes = cff_index_item(data, after_name, 0)?;
    let (_, global_subrs_index_off) = cff_index_bounds(data, after_top)?;

    let top_ops = parse_cff_dict(top_dict_bytes);
    let mut charstrings_rel = None;
    let mut private_size_off = None;
    let mut fd_array_rel = None;
    let mut fd_select_rel = None;

    for (op, args) in &top_ops {
        match *op {
            17 if !args.is_empty() => charstrings_rel = Some(args[0] as usize),
            18 if args.len() >= 2 => private_size_off = Some((args[0] as usize, args[1] as usize)),
            1236 if !args.is_empty() => fd_array_rel = Some(args[0] as usize),
            1237 if !args.is_empty() => fd_select_rel = Some(args[0] as usize),
            _ => {}
        }
    }

    let charstrings_index_off = base + charstrings_rel?;
    let mut fd_local_subrs_index_offs = Vec::new();

    if let Some(fda_rel) = fd_array_rel {
        let fda_off = base + fda_rel;
        let (fd_count, _) = cff_index_bounds(data, fda_off)?;
        for fd_i in 0..fd_count {
            let mut local_subr_off = None;
            if let Some(fd_bytes) = cff_index_item(data, fda_off, fd_i) {
                for (op, args) in parse_cff_dict(fd_bytes) {
                    if op == 18 && args.len() >= 2 {
                        let p_size = args[0] as usize;
                        let p_off = base + (args[1] as usize);
                        if p_off + p_size <= data.len() {
                            for (pop, pargs) in parse_cff_dict(&data[p_off..p_off + p_size]) {
                                if pop == 19 && !pargs.is_empty() {
                                    local_subr_off = Some(p_off + (pargs[0] as usize));
                                }
                            }
                        }
                    }
                }
            }
            fd_local_subrs_index_offs.push(local_subr_off);
        }
    } else if let Some((p_size, p_rel)) = private_size_off {
        let p_off = base + p_rel;
        let mut local_subr_off = None;
        if p_off + p_size <= data.len() {
            for (pop, pargs) in parse_cff_dict(&data[p_off..p_off + p_size]) {
                if pop == 19 && !pargs.is_empty() {
                    local_subr_off = Some(p_off + (pargs[0] as usize));
                }
            }
        }
        fd_local_subrs_index_offs.push(local_subr_off);
    }

    Some(CffParsedMeta {
        cff_offset: base,
        charstrings_index_off,
        global_subrs_index_off,
        fd_select_off: fd_select_rel.map(|r| base + r),
        fd_local_subrs_index_offs,
    })
}

pub(super) fn decode_cff_glyph(
    data: &[u8],
    meta: &CffParsedMeta,
    gid: u16,
    num_glyphs: u16,
) -> Option<GlyphOutline> {
    let _ = meta.cff_offset;
    let cs = cff_index_item(data, meta.charstrings_index_off, gid as usize)?;
    let fd_idx = match meta.fd_select_off {
        Some(fds_off) => resolve_fd_select(data, fds_off, gid, num_glyphs).unwrap_or(0),
        None => 0,
    };
    let local_subrs_off = meta
        .fd_local_subrs_index_offs
        .get(fd_idx)
        .copied()
        .flatten();

    let (gsubr_count, _) = cff_index_bounds(data, meta.global_subrs_index_off).unwrap_or((0, 0));
    let global_bias = subr_bias(gsubr_count);
    let local_bias = match local_subrs_off {
        Some(off) => subr_bias(cff_index_bounds(data, off).map(|x| x.0).unwrap_or(0)),
        None => 0,
    };

    let mut vm = Type2Vm {
        data,
        global_subrs_off: meta.global_subrs_index_off,
        global_bias,
        local_subrs_off,
        local_bias,
        stack: Vec::with_capacity(48),
        has_started_path: false,
        cleared_width: false,
        num_stems: 0,
        start_x: 0.0,
        start_y: 0.0,
        cur_x: 0.0,
        cur_y: 0.0,
        segments: Vec::new(),
    };

    vm.exec_stream(cs, 0)?;
    vm.close_contour();

    if vm.segments.is_empty() {
        return Some(GlyphOutline::default());
    }
    let mut xmin = f32::MAX;
    let mut ymin = f32::MAX;
    let mut xmax = f32::MIN;
    let mut ymax = f32::MIN;
    for s in &vm.segments {
        xmin = xmin.min(s.x0).min(s.x1);
        ymin = ymin.min(s.y0).min(s.y1);
        xmax = xmax.max(s.x0).max(s.x1);
        ymax = ymax.max(s.y0).max(s.y1);
    }
    Some(GlyphOutline {
        xmin: xmin.floor() as i16,
        ymin: ymin.floor() as i16,
        xmax: xmax.ceil() as i16,
        ymax: ymax.ceil() as i16,
        segments: vm.segments,
    })
}

pub(super) type CffCharstringAndSubrs<'a> = (&'a [u8], Vec<&'a [u8]>, Vec<&'a [u8]>);

pub(super) fn extract_cff_charstring_and_subrs<'a>(
    data: &'a [u8],
    meta: &CffParsedMeta,
    gid: u16,
    num_glyphs: u16,
) -> Option<CffCharstringAndSubrs<'a>> {
    let cs = cff_index_item(data, meta.charstrings_index_off, gid as usize)?;
    let fd_idx = match meta.fd_select_off {
        Some(fds_off) => resolve_fd_select(data, fds_off, gid, num_glyphs).unwrap_or(0),
        None => 0,
    };
    let local_subrs_off = meta
        .fd_local_subrs_index_offs
        .get(fd_idx)
        .copied()
        .flatten();
    let global_subrs = collect_cff_index_slices(data, meta.global_subrs_index_off);
    let local_subrs = match local_subrs_off {
        Some(off) => collect_cff_index_slices(data, off),
        None => Vec::new(),
    };
    Some((cs, local_subrs, global_subrs))
}

fn collect_cff_index_slices(data: &[u8], off: usize) -> Vec<&[u8]> {
    let (count, _) = match cff_index_bounds(data, off) {
        Some(v) => v,
        None => return Vec::new(),
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        if let Some(item) = cff_index_item(data, off, i) {
            out.push(item);
        }
    }
    out
}

pub(super) fn flatten_cff_charstring(
    data: &[u8],
    meta: &CffParsedMeta,
    gid: u16,
    num_glyphs: u16,
) -> Option<Vec<u8>> {
    let cs = cff_index_item(data, meta.charstrings_index_off, gid as usize)?;
    let fd_idx = match meta.fd_select_off {
        Some(fds_off) => resolve_fd_select(data, fds_off, gid, num_glyphs).unwrap_or(0),
        None => 0,
    };
    let local_subrs_off = meta
        .fd_local_subrs_index_offs
        .get(fd_idx)
        .copied()
        .flatten();
    let (gsubr_count, _) = cff_index_bounds(data, meta.global_subrs_index_off).unwrap_or((0, 0));
    let global_bias = subr_bias(gsubr_count);
    let local_bias = match local_subrs_off {
        Some(off) => subr_bias(cff_index_bounds(data, off).map(|x| x.0).unwrap_or(0)),
        None => 0,
    };
    let mut out = Vec::with_capacity(cs.len() + 32);
    let mut num_stack: Vec<(usize, i32)> = Vec::new();
    if inline_cff_stream(
        data,
        cs,
        meta.global_subrs_index_off,
        global_bias,
        local_subrs_off,
        local_bias,
        0,
        &mut out,
        &mut num_stack,
        &mut 0usize,
        &mut false,
    )? {
        if out.last().copied() != Some(14) {
            out.push(14);
        }
    } else if out.last().copied() != Some(14) {
        out.push(14);
    }
    Some(out)
}

#[allow(clippy::too_many_arguments)]
fn inline_cff_stream(
    data: &[u8],
    code: &[u8],
    global_subrs_off: usize,
    global_bias: i32,
    local_subrs_off: Option<usize>,
    local_bias: i32,
    depth: u8,
    out: &mut Vec<u8>,
    num_stack: &mut Vec<(usize, i32)>,
    num_stems: &mut usize,
    cleared_width: &mut bool,
) -> Option<bool> {
    if depth > 16 {
        return None;
    }
    let mut pc = 0usize;
    while pc < code.len() {
        let b0 = code[pc];
        match b0 {
            1 | 3 | 18 | 23 => {
                *num_stems += num_stack.len() / 2;
                *cleared_width = true;
                num_stack.clear();
                out.push(b0);
                pc += 1;
            }
            19 | 20 => {
                if !num_stack.is_empty() {
                    *num_stems += num_stack.len() / 2;
                    num_stack.clear();
                }
                *cleared_width = true;
                let mask_bytes = (*num_stems).div_ceil(8);
                if pc + 1 + mask_bytes > code.len() {
                    return None;
                }
                out.extend_from_slice(&code[pc..pc + 1 + mask_bytes]);
                pc += 1 + mask_bytes;
            }
            10 => {
                pc += 1;
                let (pos, val) = num_stack.pop()?;
                out.truncate(pos);
                let idx = val + local_bias;
                if idx >= 0 {
                    let sub_off = local_subrs_off?;
                    let sub_bytes = cff_index_item(data, sub_off, idx as usize)?;
                    if inline_cff_stream(
                        data,
                        sub_bytes,
                        global_subrs_off,
                        global_bias,
                        local_subrs_off,
                        local_bias,
                        depth + 1,
                        out,
                        num_stack,
                        num_stems,
                        cleared_width,
                    )? {
                        return Some(true);
                    }
                }
            }
            29 => {
                pc += 1;
                let (pos, val) = num_stack.pop()?;
                out.truncate(pos);
                let idx = val + global_bias;
                if idx >= 0 {
                    let sub_bytes = cff_index_item(data, global_subrs_off, idx as usize)?;
                    if inline_cff_stream(
                        data,
                        sub_bytes,
                        global_subrs_off,
                        global_bias,
                        local_subrs_off,
                        local_bias,
                        depth + 1,
                        out,
                        num_stack,
                        num_stems,
                        cleared_width,
                    )? {
                        return Some(true);
                    }
                }
            }
            11 => return Some(false),
            14 => {
                num_stack.clear();
                out.push(14);
                return Some(true);
            }
            12 => {
                if pc + 2 > code.len() {
                    return None;
                }
                num_stack.clear();
                out.push(code[pc]);
                out.push(code[pc + 1]);
                pc += 2;
            }
            28 => {
                if pc + 3 > code.len() {
                    return None;
                }
                let pos = out.len();
                let v = i16::from_be_bytes([code[pc + 1], code[pc + 2]]) as i32;
                out.extend_from_slice(&code[pc..pc + 3]);
                num_stack.push((pos, v));
                pc += 3;
            }
            255 => {
                if pc + 5 > code.len() {
                    return None;
                }
                let pos = out.len();
                let raw =
                    i32::from_be_bytes([code[pc + 1], code[pc + 2], code[pc + 3], code[pc + 4]]);
                out.extend_from_slice(&code[pc..pc + 5]);
                num_stack.push((pos, raw >> 16));
                pc += 5;
            }
            32..=246 => {
                let pos = out.len();
                let v = (b0 as i32) - 139;
                out.push(b0);
                num_stack.push((pos, v));
                pc += 1;
            }
            247..=250 => {
                if pc + 2 > code.len() {
                    return None;
                }
                let pos = out.len();
                let b1 = code[pc + 1] as i32;
                let v = ((b0 as i32) - 247) * 256 + b1 + 108;
                out.push(b0);
                out.push(code[pc + 1]);
                num_stack.push((pos, v));
                pc += 2;
            }
            251..=254 => {
                if pc + 2 > code.len() {
                    return None;
                }
                let pos = out.len();
                let b1 = code[pc + 1] as i32;
                let v = -((b0 as i32) - 251) * 256 - b1 - 108;
                out.push(b0);
                out.push(code[pc + 1]);
                num_stack.push((pos, v));
                pc += 2;
            }
            _ => {
                *cleared_width = true;
                num_stack.clear();
                out.push(b0);
                pc += 1;
            }
        }
    }
    Some(false)
}

struct Type2Vm<'a> {
    data: &'a [u8],
    global_subrs_off: usize,
    global_bias: i32,
    local_subrs_off: Option<usize>,
    local_bias: i32,
    stack: Vec<f32>,
    has_started_path: bool,
    cleared_width: bool,
    num_stems: usize,
    start_x: f32,
    start_y: f32,
    cur_x: f32,
    cur_y: f32,
    segments: Vec<LineSegmentF32>,
}

impl<'a> Type2Vm<'a> {
    fn close_contour(&mut self) {
        if self.has_started_path
            && ((self.cur_x - self.start_x).abs() > 1e-4
                || (self.cur_y - self.start_y).abs() > 1e-4)
        {
            self.segments.push(LineSegmentF32 {
                x0: self.cur_x,
                y0: self.cur_y,
                x1: self.start_x,
                y1: self.start_y,
            });
            self.cur_x = self.start_x;
            self.cur_y = self.start_y;
        }
    }

    fn move_to(&mut self, nx: f32, ny: f32) {
        self.close_contour();
        self.cur_x = nx;
        self.cur_y = ny;
        self.start_x = nx;
        self.start_y = ny;
        self.has_started_path = true;
    }

    fn line_to(&mut self, nx: f32, ny: f32) {
        if (nx - self.cur_x).abs() > 1e-4 || (ny - self.cur_y).abs() > 1e-4 {
            self.segments.push(LineSegmentF32 {
                x0: self.cur_x,
                y0: self.cur_y,
                x1: nx,
                y1: ny,
            });
            self.cur_x = nx;
            self.cur_y = ny;
        }
    }

    fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32) {
        const STEPS: usize = 8;
        let x0 = self.cur_x;
        let y0 = self.cur_y;
        let mut px = x0;
        let mut py = y0;
        for k in 1..=STEPS {
            let t = (k as f32) / (STEPS as f32);
            let omt = 1.0 - t;
            let b0 = omt * omt * omt;
            let b1 = 3.0 * omt * omt * t;
            let b2 = 3.0 * omt * t * t;
            let b3 = t * t * t;
            let nx = b0 * x0 + b1 * x1 + b2 * x2 + b3 * x3;
            let ny = b0 * y0 + b1 * y1 + b2 * y2 + b3 * y3;
            self.segments.push(LineSegmentF32 {
                x0: px,
                y0: py,
                x1: nx,
                y1: ny,
            });
            px = nx;
            py = ny;
        }
        self.cur_x = x3;
        self.cur_y = y3;
    }

    fn exec_stream(&mut self, code: &[u8], call_depth: u8) -> Option<bool> {
        if call_depth > 16 {
            return None;
        }
        let mut pc = 0usize;
        while pc < code.len() {
            let b0 = code[pc];
            pc += 1;
            match b0 {
                1 | 3 | 18 | 23 => {
                    self.num_stems += self.stack.len() / 2;
                    self.cleared_width = true;
                    self.stack.clear();
                }
                19 | 20 => {
                    if !self.stack.is_empty() {
                        self.num_stems += self.stack.len() / 2;
                        self.stack.clear();
                    }
                    self.cleared_width = true;
                    let mask_bytes = self.num_stems.div_ceil(8);
                    if pc + mask_bytes > code.len() {
                        return None;
                    }
                    pc += mask_bytes;
                }
                4 => {
                    let start = if !self.cleared_width && self.stack.len() > 1 {
                        1
                    } else {
                        0
                    };
                    self.cleared_width = true;
                    if start < self.stack.len() {
                        let dy = self.stack[start];
                        self.move_to(self.cur_x, self.cur_y + dy);
                    }
                    self.stack.clear();
                }
                21 => {
                    let start = if !self.cleared_width && self.stack.len() > 2 {
                        1
                    } else {
                        0
                    };
                    self.cleared_width = true;
                    if start + 1 < self.stack.len() {
                        let dx = self.stack[start];
                        let dy = self.stack[start + 1];
                        self.move_to(self.cur_x + dx, self.cur_y + dy);
                    }
                    self.stack.clear();
                }
                22 => {
                    let start = if !self.cleared_width && self.stack.len() > 1 {
                        1
                    } else {
                        0
                    };
                    self.cleared_width = true;
                    if start < self.stack.len() {
                        let dx = self.stack[start];
                        self.move_to(self.cur_x + dx, self.cur_y);
                    }
                    self.stack.clear();
                }
                5 => {
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 1 < args.len() {
                        self.line_to(self.cur_x + args[i], self.cur_y + args[i + 1]);
                        i += 2;
                    }
                }
                6 | 7 => {
                    let mut horiz = b0 == 6;
                    let args = self.stack.clone();
                    self.stack.clear();
                    for d in args {
                        if horiz {
                            self.line_to(self.cur_x + d, self.cur_y);
                        } else {
                            self.line_to(self.cur_x, self.cur_y + d);
                        }
                        horiz = !horiz;
                    }
                }
                8 => {
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 5 < args.len() {
                        let x1 = self.cur_x + args[i];
                        let y1 = self.cur_y + args[i + 1];
                        let x2 = x1 + args[i + 2];
                        let y2 = y1 + args[i + 3];
                        let x3 = x2 + args[i + 4];
                        let y3 = y2 + args[i + 5];
                        self.cubic_to(x1, y1, x2, y2, x3, y3);
                        i += 6;
                    }
                }
                24 => {
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 7 < args.len() {
                        let x1 = self.cur_x + args[i];
                        let y1 = self.cur_y + args[i + 1];
                        let x2 = x1 + args[i + 2];
                        let y2 = y1 + args[i + 3];
                        let x3 = x2 + args[i + 4];
                        let y3 = y2 + args[i + 5];
                        self.cubic_to(x1, y1, x2, y2, x3, y3);
                        i += 6;
                    }
                    if i + 1 < args.len() {
                        self.line_to(self.cur_x + args[i], self.cur_y + args[i + 1]);
                    }
                }
                25 => {
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 7 < args.len() {
                        self.line_to(self.cur_x + args[i], self.cur_y + args[i + 1]);
                        i += 2;
                    }
                    if i + 5 < args.len() {
                        let x1 = self.cur_x + args[i];
                        let y1 = self.cur_y + args[i + 1];
                        let x2 = x1 + args[i + 2];
                        let y2 = y1 + args[i + 3];
                        let x3 = x2 + args[i + 4];
                        let y3 = y2 + args[i + 5];
                        self.cubic_to(x1, y1, x2, y2, x3, y3);
                    }
                }
                26 => {
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    let mut first_dx = 0.0f32;
                    if args.len() % 4 == 1 {
                        first_dx = args[0];
                        i = 1;
                    }
                    while i + 3 < args.len() {
                        let x1 = self.cur_x + first_dx;
                        let y1 = self.cur_y + args[i];
                        let x2 = x1 + args[i + 1];
                        let y2 = y1 + args[i + 2];
                        let x3 = x2;
                        let y3 = y2 + args[i + 3];
                        self.cubic_to(x1, y1, x2, y2, x3, y3);
                        first_dx = 0.0;
                        i += 4;
                    }
                }
                27 => {
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    let mut first_dy = 0.0f32;
                    if args.len() % 4 == 1 {
                        first_dy = args[0];
                        i = 1;
                    }
                    while i + 3 < args.len() {
                        let x1 = self.cur_x + args[i];
                        let y1 = self.cur_y + first_dy;
                        let x2 = x1 + args[i + 1];
                        let y2 = y1 + args[i + 2];
                        let x3 = x2 + args[i + 3];
                        let y3 = y2;
                        self.cubic_to(x1, y1, x2, y2, x3, y3);
                        first_dy = 0.0;
                        i += 4;
                    }
                }
                30 | 31 => {
                    let mut horiz_first = b0 == 31;
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 3 < args.len() {
                        let is_last_five = i + 5 == args.len();
                        let extra = if is_last_five { args[i + 4] } else { 0.0 };
                        if horiz_first {
                            let x1 = self.cur_x + args[i];
                            let y1 = self.cur_y;
                            let x2 = x1 + args[i + 1];
                            let y2 = y1 + args[i + 2];
                            let x3 = x2 + extra;
                            let y3 = y2 + args[i + 3];
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                        } else {
                            let x1 = self.cur_x;
                            let y1 = self.cur_y + args[i];
                            let x2 = x1 + args[i + 1];
                            let y2 = y1 + args[i + 2];
                            let x3 = x2 + args[i + 3];
                            let y3 = y2 + extra;
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                        }
                        i += if is_last_five { 5 } else { 4 };
                        horiz_first = !horiz_first;
                    }
                }
                10 => {
                    let idx = (self.stack.pop()? as i32) + self.local_bias;
                    if idx >= 0 {
                        if let Some(sub_off) = self.local_subrs_off {
                            if let Some(sub_bytes) =
                                cff_index_item(self.data, sub_off, idx as usize)
                            {
                                if self.exec_stream(sub_bytes, call_depth + 1)? {
                                    return Some(true);
                                }
                            }
                        }
                    }
                }
                29 => {
                    let idx = (self.stack.pop()? as i32) + self.global_bias;
                    if idx >= 0 {
                        if let Some(sub_bytes) =
                            cff_index_item(self.data, self.global_subrs_off, idx as usize)
                        {
                            if self.exec_stream(sub_bytes, call_depth + 1)? {
                                return Some(true);
                            }
                        }
                    }
                }
                11 => return Some(false),
                14 => {
                    self.stack.clear();
                    return Some(true);
                }
                12 => {
                    if pc >= code.len() {
                        return None;
                    }
                    let op2 = code[pc];
                    pc += 1;
                    match op2 {
                        34 if self.stack.len() >= 7 => {
                            let a = self.stack.clone();
                            self.stack.clear();
                            let x1 = self.cur_x + a[0];
                            let y1 = self.cur_y;
                            let x2 = x1 + a[1];
                            let y2 = y1 + a[2];
                            let x3 = x2 + a[3];
                            let y3 = y2;
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                            let x4 = x3 + a[4];
                            let y4 = y3;
                            let x5 = x4 + a[5];
                            let y5 = y1;
                            let x6 = x5 + a[6];
                            let y6 = y1;
                            self.cubic_to(x4, y4, x5, y5, x6, y6);
                        }
                        35 if self.stack.len() >= 12 => {
                            let a = self.stack.clone();
                            self.stack.clear();
                            let x1 = self.cur_x + a[0];
                            let y1 = self.cur_y + a[1];
                            let x2 = x1 + a[2];
                            let y2 = y1 + a[3];
                            let x3 = x2 + a[4];
                            let y3 = y2 + a[5];
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                            let x4 = x3 + a[6];
                            let y4 = y3 + a[7];
                            let x5 = x4 + a[8];
                            let y5 = y4 + a[9];
                            let x6 = x5 + a[10];
                            let y6 = y5 + a[11];
                            self.cubic_to(x4, y4, x5, y5, x6, y6);
                        }
                        36 if self.stack.len() >= 9 => {
                            let a = self.stack.clone();
                            self.stack.clear();
                            let start_y = self.cur_y;
                            let x1 = self.cur_x + a[0];
                            let y1 = self.cur_y + a[1];
                            let x2 = x1 + a[2];
                            let y2 = y1 + a[3];
                            let x3 = x2 + a[4];
                            let y3 = y2;
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                            let x4 = x3 + a[5];
                            let y4 = y3;
                            let x5 = x4 + a[6];
                            let y5 = y4 + a[7];
                            let x6 = x5 + a[8];
                            self.cubic_to(x4, y4, x5, y5, x6, start_y);
                        }
                        37 if self.stack.len() >= 11 => {
                            let a = self.stack.clone();
                            self.stack.clear();
                            let sx = self.cur_x;
                            let sy = self.cur_y;
                            let x1 = sx + a[0];
                            let y1 = sy + a[1];
                            let x2 = x1 + a[2];
                            let y2 = y1 + a[3];
                            let x3 = x2 + a[4];
                            let y3 = y2 + a[5];
                            self.cubic_to(x1, y1, x2, y2, x3, y3);
                            let x4 = x3 + a[6];
                            let y4 = y3 + a[7];
                            let x5 = x4 + a[8];
                            let y5 = y4 + a[9];
                            let (x6, y6) = if (x5 - sx).abs() > (y5 - sy).abs() {
                                (x5 + a[10], sy)
                            } else {
                                (sx, y5 + a[10])
                            };
                            self.cubic_to(x4, y4, x5, y5, x6, y6);
                        }
                        _ => self.stack.clear(),
                    }
                }
                28 => {
                    if pc + 2 > code.len() {
                        return None;
                    }
                    let v = i16::from_be_bytes([code[pc], code[pc + 1]]) as f32;
                    pc += 2;
                    self.stack.push(v);
                }
                255 => {
                    if pc + 4 > code.len() {
                        return None;
                    }
                    let raw =
                        i32::from_be_bytes([code[pc], code[pc + 1], code[pc + 2], code[pc + 3]]);
                    pc += 4;
                    self.stack.push((raw as f32) / 65536.0);
                }
                32..=246 => {
                    self.stack.push(((b0 as i32) - 139) as f32);
                }
                247..=250 => {
                    if pc >= code.len() {
                        return None;
                    }
                    let b1 = code[pc] as i32;
                    pc += 1;
                    self.stack
                        .push((((b0 as i32) - 247) * 256 + b1 + 108) as f32);
                }
                251..=254 => {
                    if pc >= code.len() {
                        return None;
                    }
                    let b1 = code[pc] as i32;
                    pc += 1;
                    self.stack
                        .push((-((b0 as i32) - 251) * 256 - b1 - 108) as f32);
                }
                _ => self.stack.clear(),
            }
        }
        Some(false)
    }
}

fn subr_bias(count: usize) -> i32 {
    if count < 1240 {
        107
    } else if count < 33900 {
        1131
    } else {
        32768
    }
}

fn resolve_fd_select(data: &[u8], off: usize, gid: u16, num_glyphs: u16) -> Option<usize> {
    if off >= data.len() {
        return None;
    }
    match data[off] {
        0 => {
            let idx = off + 1 + (gid as usize);
            if idx < data.len() && gid < num_glyphs {
                Some(data[idx] as usize)
            } else {
                None
            }
        }
        3 => {
            let n_ranges = read_u16_be(data, off + 1).ok()? as usize;
            let ranges_base = off + 3;
            if ranges_base + n_ranges * 3 + 2 > data.len() {
                return None;
            }
            let mut lo = 0usize;
            let mut hi = n_ranges;
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                let first = read_u16_be(data, ranges_base + mid * 3).ok()?;
                let next_first = read_u16_be(data, ranges_base + (mid + 1) * 3).ok()?;
                if gid < first {
                    hi = mid;
                } else if gid >= next_first {
                    lo = mid + 1;
                } else {
                    return Some(data[ranges_base + mid * 3 + 2] as usize);
                }
            }
            None
        }
        _ => None,
    }
}

fn cff_index_bounds(data: &[u8], off: usize) -> Option<(usize, usize)> {
    let count = read_u16_be(data, off).ok()? as usize;
    if count == 0 {
        return Some((0, off + 2));
    }
    if off + 3 > data.len() {
        return None;
    }
    let off_size = data[off + 2] as usize;
    if !(1..=4).contains(&off_size) {
        return None;
    }
    let offsets_start = off + 3;
    let last_off_pos = offsets_start + count * off_size;
    let last_off = read_cff_offset(data, last_off_pos, off_size)?;
    let data_base = offsets_start + (count + 1) * off_size - 1;
    let end = data_base.checked_add(last_off)?;
    if end > data.len() {
        return None;
    }
    Some((count, end))
}

fn cff_index_item(data: &[u8], off: usize, index: usize) -> Option<&[u8]> {
    let count = read_u16_be(data, off).ok()? as usize;
    if index >= count || off + 3 > data.len() {
        return None;
    }
    let off_size = data[off + 2] as usize;
    if !(1..=4).contains(&off_size) {
        return None;
    }
    let offsets_start = off + 3;
    let o0 = read_cff_offset(data, offsets_start + index * off_size, off_size)?;
    let o1 = read_cff_offset(data, offsets_start + (index + 1) * off_size, off_size)?;
    if o0 > o1 {
        return None;
    }
    let data_base = offsets_start + (count + 1) * off_size - 1;
    let s = data_base.checked_add(o0)?;
    let e = data_base.checked_add(o1)?;
    if e > data.len() {
        return None;
    }
    Some(&data[s..e])
}

fn read_cff_offset(data: &[u8], pos: usize, off_size: usize) -> Option<usize> {
    if pos + off_size > data.len() {
        return None;
    }
    let mut v = 0usize;
    for i in 0..off_size {
        v = (v << 8) | (data[pos + i] as usize);
    }
    Some(v)
}

fn parse_cff_dict(bytes: &[u8]) -> Vec<(u16, Vec<i32>)> {
    let mut out = Vec::new();
    let mut args = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b0 = bytes[i];
        i += 1;
        match b0 {
            12 => {
                if i < bytes.len() {
                    let op = 1200 + (bytes[i] as u16);
                    i += 1;
                    out.push((op, std::mem::take(&mut args)));
                }
            }
            0..=21 => {
                out.push((b0 as u16, std::mem::take(&mut args)));
            }
            28 => {
                if i + 2 <= bytes.len() {
                    let v = i16::from_be_bytes([bytes[i], bytes[i + 1]]) as i32;
                    i += 2;
                    args.push(v);
                }
            }
            29 => {
                if i + 4 <= bytes.len() {
                    let v =
                        i32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
                    i += 4;
                    args.push(v);
                }
            }
            30 => {
                while i < bytes.len() {
                    let nib_byte = bytes[i];
                    i += 1;
                    if (nib_byte & 0xF0) == 0xF0 || (nib_byte & 0x0F) == 0x0F {
                        break;
                    }
                }
                args.push(0);
            }
            32..=246 => args.push((b0 as i32) - 139),
            247..=250 => {
                if i < bytes.len() {
                    let b1 = bytes[i] as i32;
                    i += 1;
                    args.push(((b0 as i32) - 247) * 256 + b1 + 108);
                }
            }
            251..=254 if i < bytes.len() => {
                let b1 = bytes[i] as i32;
                i += 1;
                args.push(-((b0 as i32) - 251) * 256 - b1 - 108);
            }
            _ => {}
        }
    }
    out
}
