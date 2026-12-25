// SPDX-License-Identifier: MIT OR Apache-2.0
//! Windows GDI playback device context (`GdiDc`), object table (`4,096` slots), stock objects,
//! `MapMode`, `XForm` 2x3 affine matrix, and logical-to-twip coordinate mapper.

use crate::{
    BrushSpec, ColorRgba, FillRule, HatchKind, LineCapStyle, LineDashStyle, LineJoinStyle,
    MetafileCommand, MetafileError, MetafileFontSpec, MetafileLimits, PathVerb, PenSpec, PointF,
    RectF,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XForm2D {
    pub m11: f32,
    pub m12: f32,
    pub m21: f32,
    pub m22: f32,
    pub dx: f32,
    pub dy: f32,
}

impl Default for XForm2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl XForm2D {
    pub const IDENTITY: Self = Self {
        m11: 1.0,
        m12: 0.0,
        m21: 0.0,
        m22: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    pub fn multiply(a: Self, b: Self) -> Self {
        Self {
            m11: a.m11 * b.m11 + a.m12 * b.m21,
            m12: a.m11 * b.m12 + a.m12 * b.m22,
            m21: a.m21 * b.m11 + a.m22 * b.m21,
            m22: a.m21 * b.m12 + a.m22 * b.m22,
            dx: a.dx * b.m11 + a.dy * b.m21 + b.dx,
            dy: a.dx * b.m12 + a.dy * b.m22 + b.dy,
        }
    }

    pub fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (
            x * self.m11 + y * self.m21 + self.dx,
            x * self.m12 + y * self.m22 + self.dy,
        )
    }

    pub(crate) fn scale_factor(self) -> f32 {
        ((self.m11 * self.m11 + self.m12 * self.m12).sqrt()
            + (self.m21 * self.m21 + self.m22 * self.m22).sqrt())
            * 0.5
    }
}

#[derive(Debug, Clone)]
pub enum GdiObject {
    Pen(PenSpec),
    Brush(BrushSpec),
    Font(MetafileFontSpec),
    Palette,
    Region(RectF),
}

#[derive(Debug, Clone)]
pub struct DcSnapshot {
    pub map_mode: u32,
    pub win_org: (f32, f32),
    pub win_ext: (f32, f32),
    pub vp_org: (f32, f32),
    pub vp_ext: (f32, f32),
    pub world_xform: XForm2D,
    pub cur_pos: (f32, f32),
    pub pen: PenSpec,
    pub brush: BrushSpec,
    pub font: MetafileFontSpec,
    pub text_color: ColorRgba,
    pub bk_color: ColorRgba,
    pub bk_opaque: bool,
    pub poly_fill_rule: FillRule,
}

impl Default for DcSnapshot {
    fn default() -> Self {
        Self {
            map_mode: 1,
            win_org: (0.0, 0.0),
            win_ext: (1440.0, 1440.0),
            vp_org: (0.0, 0.0),
            vp_ext: (1440.0, 1440.0),
            world_xform: XForm2D::IDENTITY,
            cur_pos: (0.0, 0.0),
            pen: PenSpec::default(),
            brush: BrushSpec::default(),
            font: MetafileFontSpec::default(),
            text_color: ColorRgba::BLACK,
            bk_color: ColorRgba::WHITE,
            bk_opaque: true,
            poly_fill_rule: FillRule::EvenOdd,
        }
    }
}

pub const MAX_GDI_SLOTS: usize = 4_096;

pub struct GdiPlaybackContext {
    pub state: DcSnapshot,
    pub saved_stack: Vec<DcSnapshot>,
    pub objects: Vec<Option<GdiObject>>,
    pub target_bounds_twip: RectF,
    pub in_path_bracket: bool,
    pub path_verbs: Vec<PathVerb>,
    pub commands: Vec<MetafileCommand>,
    pub limits: MetafileLimits,
}

impl GdiPlaybackContext {
    pub fn new(target_bounds_twip: RectF, limits: MetafileLimits) -> Self {
        let s = DcSnapshot {
            win_org: (target_bounds_twip.left, target_bounds_twip.top),
            win_ext: (target_bounds_twip.width(), target_bounds_twip.height()),
            vp_org: (target_bounds_twip.left, target_bounds_twip.top),
            vp_ext: (target_bounds_twip.width(), target_bounds_twip.height()),
            ..DcSnapshot::default()
        };
        Self {
            state: s,
            saved_stack: Vec::new(),
            objects: vec![None; 64],
            target_bounds_twip,
            in_path_bracket: false,
            path_verbs: Vec::new(),
            commands: Vec::new(),
            limits,
        }
    }

    pub(crate) fn push_cmd(&mut self, cmd: MetafileCommand) -> Result<(), MetafileError> {
        if self.commands.len() >= self.limits.max_commands {
            return Err(MetafileError::CommandLimitExceeded {
                count: self.commands.len() + 1,
                max: self.limits.max_commands,
            });
        }
        self.commands.push(cmd);
        Ok(())
    }

    pub fn save_dc(&mut self) -> Result<(), MetafileError> {
        if self.saved_stack.len() < 128 {
            self.saved_stack.push(self.state.clone());
            self.push_cmd(MetafileCommand::SaveClip)?;
        }
        Ok(())
    }

    pub fn restore_dc(&mut self, rel_index: i32) -> Result<(), MetafileError> {
        let pops = if rel_index < 0 {
            (-rel_index) as usize
        } else {
            1usize
        };
        for _ in 0..pops {
            if let Some(prev) = self.saved_stack.pop() {
                self.state = prev;
                self.push_cmd(MetafileCommand::RestoreClip)?;
            }
        }
        Ok(())
    }

    pub(crate) fn store_object_first_free(&mut self, obj: GdiObject) -> u32 {
        for (idx, slot) in self.objects.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(obj);
                return idx as u32;
            }
        }
        if self.objects.len() < MAX_GDI_SLOTS {
            let idx = self.objects.len();
            self.objects.push(Some(obj));
            idx as u32
        } else {
            self.objects[0] = Some(obj);
            0
        }
    }

    pub(crate) fn store_object_at(&mut self, index: u32, obj: GdiObject) {
        let idx = index as usize;
        if idx >= MAX_GDI_SLOTS {
            return;
        }
        if idx >= self.objects.len() {
            self.objects.resize(idx + 1, None);
        }
        self.objects[idx] = Some(obj);
    }

    pub(crate) fn delete_object(&mut self, index: u32) {
        let idx = index as usize;
        if idx < self.objects.len() {
            self.objects[idx] = None;
        }
    }

    pub(crate) fn select_object(&mut self, handle: u32) {
        if (handle & 0x8000_0000) != 0 {
            match handle & 0x7FFF_FFFF {
                0 => self.state.brush = BrushSpec::Solid(ColorRgba::WHITE),
                1 => {
                    self.state.brush = BrushSpec::Solid(ColorRgba {
                        r: 192,
                        g: 192,
                        b: 192,
                        a: 255,
                    })
                }
                2 => {
                    self.state.brush = BrushSpec::Solid(ColorRgba {
                        r: 128,
                        g: 128,
                        b: 128,
                        a: 255,
                    })
                }
                3 => {
                    self.state.brush = BrushSpec::Solid(ColorRgba {
                        r: 64,
                        g: 64,
                        b: 64,
                        a: 255,
                    })
                }
                4 => self.state.brush = BrushSpec::Solid(ColorRgba::BLACK),
                5 => self.state.brush = BrushSpec::Null,
                6 => {
                    self.state.pen = PenSpec {
                        color: ColorRgba::WHITE,
                        ..PenSpec::default()
                    }
                }
                7 => {
                    self.state.pen = PenSpec {
                        color: ColorRgba::BLACK,
                        ..PenSpec::default()
                    }
                }
                8 => {
                    self.state.pen = PenSpec {
                        style: LineDashStyle::Null,
                        ..PenSpec::default()
                    }
                }
                _ => {}
            }
            return;
        }
        let idx = handle as usize;
        if let Some(Some(obj)) = self.objects.get(idx) {
            match obj {
                GdiObject::Pen(p) => self.state.pen = p.clone(),
                GdiObject::Brush(b) => self.state.brush = b.clone(),
                GdiObject::Font(f) => self.state.font = f.clone(),
                GdiObject::Palette | GdiObject::Region(_) => {}
            }
        }
    }

    pub(crate) fn map_point(&self, lx: f32, ly: f32) -> PointF {
        let (wx, wy) = self.state.world_xform.apply(lx, ly);
        let wx_ext = if self.state.win_ext.0.abs() < 1e-4 {
            1.0
        } else {
            self.state.win_ext.0
        };
        let wy_ext = if self.state.win_ext.1.abs() < 1e-4 {
            1.0
        } else {
            self.state.win_ext.1
        };
        let x = (wx - self.state.win_org.0) * (self.state.vp_ext.0 / wx_ext) + self.state.vp_org.0;
        let y = (wy - self.state.win_org.1) * (self.state.vp_ext.1 / wy_ext) + self.state.vp_org.1;
        PointF { x, y }
    }

    pub(crate) fn map_rect(&self, l: f32, t: f32, r: f32, b: f32) -> RectF {
        let p0 = self.map_point(l, t);
        let p1 = self.map_point(r, b);
        RectF {
            left: p0.x,
            top: p0.y,
            right: p1.x,
            bottom: p1.y,
        }
        .normalized()
    }

    pub(crate) fn map_scalar(&self, d: f32) -> f32 {
        let wx_ext = self.state.win_ext.0.abs().max(1.0);
        let scale = (self.state.vp_ext.0.abs() / wx_ext) * self.state.world_xform.scale_factor();
        (d * scale).abs().max(5.0)
    }

    pub(crate) fn active_pen(&self) -> Option<PenSpec> {
        if self.state.pen.style == LineDashStyle::Null {
            None
        } else {
            let mut p = self.state.pen.clone();
            p.width_twip = self.map_scalar(p.width_twip);
            Some(p)
        }
    }

    pub(crate) fn active_brush(&self) -> Option<BrushSpec> {
        match &self.state.brush {
            BrushSpec::Null => None,
            other => Some(other.clone()),
        }
    }
}

pub fn decode_gdi_pen_style(style_flags: u32) -> (LineDashStyle, LineCapStyle, LineJoinStyle) {
    let dash = match style_flags & 0x0000_000F {
        0 | 6 => LineDashStyle::Solid,
        1 => LineDashStyle::Dash,
        2 => LineDashStyle::Dot,
        3 => LineDashStyle::DashDot,
        4 => LineDashStyle::DashDotDot,
        5 => LineDashStyle::Null,
        _ => LineDashStyle::Solid,
    };
    let cap = match style_flags & 0x0000_0F00 {
        0x0100 => LineCapStyle::Square,
        0x0200 => LineCapStyle::Flat,
        _ => LineCapStyle::Round,
    };
    let join = match style_flags & 0x0000_F000 {
        0x1000 => LineJoinStyle::Bevel,
        0x2000 => LineJoinStyle::Miter,
        _ => LineJoinStyle::Round,
    };
    (dash, cap, join)
}

pub fn decode_gdi_brush(
    style: u32,
    colorref: u32,
    hatch: u32,
    bk_color: Option<ColorRgba>,
) -> BrushSpec {
    match style {
        0 => BrushSpec::Solid(ColorRgba::from_colorref(colorref)),
        1 => BrushSpec::Null,
        2 => {
            let kind = match hatch {
                0 => HatchKind::Horizontal,
                1 => HatchKind::Vertical,
                2 => HatchKind::FDiagonal,
                3 => HatchKind::BDiagonal,
                4 => HatchKind::Cross,
                _ => HatchKind::DiagCross,
            };
            BrushSpec::Hatch {
                kind,
                fg: ColorRgba::from_colorref(colorref),
                bg: bk_color,
            }
        }
        _ => BrushSpec::Solid(ColorRgba::from_colorref(colorref)),
    }
}
