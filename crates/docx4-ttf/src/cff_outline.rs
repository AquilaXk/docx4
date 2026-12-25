// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust Adobe Type 2 CFF CharString stack machine and cubic Bezier outline extractor.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CffPathSegment {
    MoveTo {
        x: f32,
        y: f32,
    },
    LineTo {
        x: f32,
        y: f32,
    },
    CurveTo {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x: f32,
        y: f32,
    },
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CffEvaluatedOutline {
    pub width_delta: Option<f32>,
    pub segments: Vec<CffPathSegment>,
    pub bbox: Option<(f32, f32, f32, f32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CffOutlineError {
    TruncatedCharString,
    StackOverflow,
    StackUnderflow,
    SubrDepthExceeded,
    InvalidSubrIndex,
}

impl std::fmt::Display for CffOutlineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TruncatedCharString => write!(f, "truncated CFF Type 2 charstring"),
            Self::StackOverflow => write!(f, "CFF charstring operand stack overflow"),
            Self::StackUnderflow => write!(f, "CFF charstring operand stack underflow"),
            Self::SubrDepthExceeded => write!(f, "CFF subroutine call depth exceeded"),
            Self::InvalidSubrIndex => write!(f, "invalid CFF subroutine index"),
        }
    }
}

impl std::error::Error for CffOutlineError {}

const MAX_CFF_STACK: usize = 512;
const MAX_SUBR_DEPTH: usize = 16;

pub(crate) fn subr_bias(subr_count: usize) -> i32 {
    if subr_count < 1240 {
        107
    } else if subr_count < 33900 {
        1131
    } else {
        32768
    }
}

pub(crate) fn evaluate_type2_charstring(
    program: &[u8],
    local_subrs: &[&[u8]],
    global_subrs: &[&[u8]],
) -> Result<CffEvaluatedOutline, CffOutlineError> {
    let mut vm = CffVm {
        stack: Vec::with_capacity(48),
        segments: Vec::new(),
        cur_x: 0.0,
        cur_y: 0.0,
        open_contour: false,
        stem_hints: 0,
        seen_width_check: false,
        width_delta: None,
        local_subrs,
        global_subrs,
    };
    vm.exec(program, 0)?;
    if vm.open_contour {
        vm.segments.push(CffPathSegment::Close);
    }
    let bbox = compute_segments_bbox(&vm.segments);
    Ok(CffEvaluatedOutline {
        width_delta: vm.width_delta,
        segments: vm.segments,
        bbox,
    })
}

fn compute_segments_bbox(segs: &[CffPathSegment]) -> Option<(f32, f32, f32, f32)> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut any = false;
    let mut mark = |x: f32, y: f32| {
        any = true;
        if x < min_x {
            min_x = x;
        }
        if y < min_y {
            min_y = y;
        }
        if x > max_x {
            max_x = x;
        }
        if y > max_y {
            max_y = y;
        }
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
    if any {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}

struct CffVm<'a> {
    stack: Vec<f32>,
    segments: Vec<CffPathSegment>,
    cur_x: f32,
    cur_y: f32,
    open_contour: bool,
    stem_hints: usize,
    seen_width_check: bool,
    width_delta: Option<f32>,
    local_subrs: &'a [&'a [u8]],
    global_subrs: &'a [&'a [u8]],
}

impl<'a> CffVm<'a> {
    fn push(&mut self, v: f32) -> Result<(), CffOutlineError> {
        if self.stack.len() >= MAX_CFF_STACK {
            return Err(CffOutlineError::StackOverflow);
        }
        self.stack.push(v);
        Ok(())
    }

    fn take_width_if_odd(&mut self, expected_mod: usize, exact: Option<usize>) {
        if self.seen_width_check {
            return;
        }
        self.seen_width_check = true;
        let has_width = match exact {
            Some(ex) => self.stack.len() > ex,
            None => expected_mod > 0 && (self.stack.len() % expected_mod == 1),
        };
        if has_width && !self.stack.is_empty() {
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

    fn exec(&mut self, code: &[u8], depth: usize) -> Result<bool, CffOutlineError> {
        if depth > MAX_SUBR_DEPTH {
            return Err(CffOutlineError::SubrDepthExceeded);
        }
        let mut pc = 0usize;
        while pc < code.len() {
            let b0 = code[pc];
            pc += 1;
            match b0 {
                1 | 3 | 18 | 23 => {
                    self.take_width_if_odd(2, None);
                    self.stem_hints += self.stack.len() / 2;
                    self.stack.clear();
                }
                4 => {
                    self.take_width_if_odd(0, Some(1));
                    if self.stack.is_empty() {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let dy = self.stack[0];
                    self.stack.clear();
                    self.move_rel(0.0, dy);
                }
                5 => {
                    if self.stack.len() < 2 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 1 < args.len() {
                        self.line_rel(args[i], args[i + 1]);
                        i += 2;
                    }
                }
                6 => {
                    if self.stack.is_empty() {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let args = self.stack.clone();
                    self.stack.clear();
                    for (idx, &v) in args.iter().enumerate() {
                        if idx % 2 == 0 {
                            self.line_rel(v, 0.0);
                        } else {
                            self.line_rel(0.0, v);
                        }
                    }
                }
                7 => {
                    if self.stack.is_empty() {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let args = self.stack.clone();
                    self.stack.clear();
                    for (idx, &v) in args.iter().enumerate() {
                        if idx % 2 == 0 {
                            self.line_rel(0.0, v);
                        } else {
                            self.line_rel(v, 0.0);
                        }
                    }
                }
                8 => {
                    if self.stack.len() < 6 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let args = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 5 < args.len() {
                        self.curve_rel(
                            args[i],
                            args[i + 1],
                            args[i + 2],
                            args[i + 3],
                            args[i + 4],
                            args[i + 5],
                        );
                        i += 6;
                    }
                }
                10 => {
                    let raw = match self.stack.pop() {
                        Some(v) => v as i32,
                        None => return Err(CffOutlineError::StackUnderflow),
                    };
                    let idx = raw + subr_bias(self.local_subrs.len());
                    if idx < 0 || (idx as usize) >= self.local_subrs.len() {
                        return Err(CffOutlineError::InvalidSubrIndex);
                    }
                    let sub = self.local_subrs[idx as usize];
                    if self.exec(sub, depth + 1)? {
                        return Ok(true);
                    }
                }
                11 => {
                    return Ok(false);
                }
                12 => {
                    if pc >= code.len() {
                        return Err(CffOutlineError::TruncatedCharString);
                    }
                    let b1 = code[pc];
                    pc += 1;
                    match b1 {
                        34 => {
                            if self.stack.len() < 7 {
                                return Err(CffOutlineError::StackUnderflow);
                            }
                            let a = self.stack.clone();
                            self.stack.clear();
                            self.curve_rel(a[0], 0.0, a[1], a[2], a[3], 0.0);
                            self.curve_rel(a[4], 0.0, a[5], -a[2], a[6], 0.0);
                        }
                        35 => {
                            if self.stack.len() < 12 {
                                return Err(CffOutlineError::StackUnderflow);
                            }
                            let a = self.stack.clone();
                            self.stack.clear();
                            self.curve_rel(a[0], a[1], a[2], a[3], a[4], a[5]);
                            self.curve_rel(a[6], a[7], a[8], a[9], a[10], a[11]);
                        }
                        36 => {
                            if self.stack.len() < 9 {
                                return Err(CffOutlineError::StackUnderflow);
                            }
                            let a = self.stack.clone();
                            self.stack.clear();
                            self.curve_rel(a[0], a[1], a[2], a[3], a[4], 0.0);
                            self.curve_rel(a[5], 0.0, a[6], a[7], a[8], -(a[1] + a[3] + a[7]));
                        }
                        37 => {
                            if self.stack.len() < 11 {
                                return Err(CffOutlineError::StackUnderflow);
                            }
                            let a = self.stack.clone();
                            self.stack.clear();
                            let dx = a[0] + a[2] + a[4] + a[6] + a[8];
                            let dy = a[1] + a[3] + a[5] + a[7] + a[9];
                            if dx.abs() > dy.abs() {
                                self.curve_rel(a[0], a[1], a[2], a[3], a[4], a[5]);
                                self.curve_rel(a[6], a[7], a[8], a[9], a[10], -dy);
                            } else {
                                self.curve_rel(a[0], a[1], a[2], a[3], a[4], a[5]);
                                self.curve_rel(a[6], a[7], a[8], a[9], -dx, a[10]);
                            }
                        }
                        _ => {
                            self.stack.clear();
                        }
                    }
                }
                14 => {
                    self.take_width_if_odd(0, Some(0));
                    self.stack.clear();
                    return Ok(true);
                }
                19 | 20 => {
                    self.take_width_if_odd(2, None);
                    self.stem_hints += self.stack.len() / 2;
                    self.stack.clear();
                    let mask_bytes = self.stem_hints.div_ceil(8);
                    if pc + mask_bytes > code.len() {
                        return Err(CffOutlineError::TruncatedCharString);
                    }
                    pc += mask_bytes;
                }
                21 => {
                    self.take_width_if_odd(0, Some(2));
                    if self.stack.len() < 2 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let dx = self.stack[0];
                    let dy = self.stack[1];
                    self.stack.clear();
                    self.move_rel(dx, dy);
                }
                22 => {
                    self.take_width_if_odd(0, Some(1));
                    if self.stack.is_empty() {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let dx = self.stack[0];
                    self.stack.clear();
                    self.move_rel(dx, 0.0);
                }
                24 => {
                    if self.stack.len() < 8 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let a = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 7 < a.len() {
                        self.curve_rel(a[i], a[i + 1], a[i + 2], a[i + 3], a[i + 4], a[i + 5]);
                        i += 6;
                    }
                    if i + 1 < a.len() {
                        self.line_rel(a[i], a[i + 1]);
                    }
                }
                25 => {
                    if self.stack.len() < 8 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let a = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    while i + 7 < a.len() {
                        self.line_rel(a[i], a[i + 1]);
                        i += 2;
                    }
                    if i + 5 < a.len() {
                        self.curve_rel(a[i], a[i + 1], a[i + 2], a[i + 3], a[i + 4], a[i + 5]);
                    }
                }
                26 => {
                    if self.stack.len() < 4 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let a = self.stack.clone();
                    self.stack.clear();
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
                27 => {
                    if self.stack.len() < 4 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let a = self.stack.clone();
                    self.stack.clear();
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
                28 => {
                    if pc + 2 > code.len() {
                        return Err(CffOutlineError::TruncatedCharString);
                    }
                    let v = i16::from_be_bytes([code[pc], code[pc + 1]]) as f32;
                    pc += 2;
                    self.push(v)?;
                }
                29 => {
                    let raw = match self.stack.pop() {
                        Some(v) => v as i32,
                        None => return Err(CffOutlineError::StackUnderflow),
                    };
                    let idx = raw + subr_bias(self.global_subrs.len());
                    if idx < 0 || (idx as usize) >= self.global_subrs.len() {
                        return Err(CffOutlineError::InvalidSubrIndex);
                    }
                    let sub = self.global_subrs[idx as usize];
                    if self.exec(sub, depth + 1)? {
                        return Ok(true);
                    }
                }
                30 => {
                    if self.stack.len() < 4 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let a = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    let mut vertical = true;
                    while i + 3 < a.len() {
                        let last_extra = if i + 5 == a.len() { a[i + 4] } else { 0.0 };
                        if vertical {
                            self.curve_rel(0.0, a[i], a[i + 1], a[i + 2], a[i + 3], last_extra);
                        } else {
                            self.curve_rel(a[i], 0.0, a[i + 1], a[i + 2], last_extra, a[i + 3]);
                        }
                        vertical = !vertical;
                        i += 4;
                        if last_extra != 0.0 {
                            break;
                        }
                    }
                }
                31 => {
                    if self.stack.len() < 4 {
                        return Err(CffOutlineError::StackUnderflow);
                    }
                    let a = self.stack.clone();
                    self.stack.clear();
                    let mut i = 0;
                    let mut horiz = true;
                    while i + 3 < a.len() {
                        let last_extra = if i + 5 == a.len() { a[i + 4] } else { 0.0 };
                        if horiz {
                            self.curve_rel(a[i], 0.0, a[i + 1], a[i + 2], last_extra, a[i + 3]);
                        } else {
                            self.curve_rel(0.0, a[i], a[i + 1], a[i + 2], a[i + 3], last_extra);
                        }
                        horiz = !horiz;
                        i += 4;
                        if last_extra != 0.0 {
                            break;
                        }
                    }
                }
                32..=246 => {
                    self.push((b0 as i32 - 139) as f32)?;
                }
                247..=250 => {
                    if pc >= code.len() {
                        return Err(CffOutlineError::TruncatedCharString);
                    }
                    let b1 = code[pc] as i32;
                    pc += 1;
                    let v = (b0 as i32 - 247) * 256 + b1 + 108;
                    self.push(v as f32)?;
                }
                251..=254 => {
                    if pc >= code.len() {
                        return Err(CffOutlineError::TruncatedCharString);
                    }
                    let b1 = code[pc] as i32;
                    pc += 1;
                    let v = -(b0 as i32 - 251) * 256 - b1 - 108;
                    self.push(v as f32)?;
                }
                255 => {
                    if pc + 4 > code.len() {
                        return Err(CffOutlineError::TruncatedCharString);
                    }
                    let fixed =
                        i32::from_be_bytes([code[pc], code[pc + 1], code[pc + 2], code[pc + 3]]);
                    pc += 4;
                    self.push((fixed as f32) / 65536.0)?;
                }
                _ => {
                    self.stack.clear();
                }
            }
        }
        Ok(false)
    }
}

pub fn encode_cff_int(v: i32) -> Vec<u8> {
    if (-107..=107).contains(&v) {
        vec![(v + 139) as u8]
    } else if (108..=1131).contains(&v) {
        let d = v - 108;
        vec![(247 + d / 256) as u8, (d % 256) as u8]
    } else if (-1131..=-108).contains(&v) {
        let d = -v - 108;
        vec![(251 + d / 256) as u8, (d % 256) as u8]
    } else {
        let s = v as i16;
        let b = s.to_be_bytes();
        vec![28, b[0], b[1]]
    }
}
