// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-EMFPLUS]` GDI+ metafile record interpreter (object table `0..63`, brushes, pens, paths,
//! compressed int16/float32 geometry, world transforms, embedded PNG/JPEG/Metafile nesting guard).

use crate::gdi_state::XForm2D;
use crate::{
    ArcMode, BrushSpec, ColorRgba, FillRule, LineCapStyle, LineDashStyle, LineJoinStyle,
    MetafileCommand, MetafileError, MetafileFontSpec, MetafileLimits, PathVerb, PenSpec, PointF,
    RectF,
};
use docx4_image::DecodedImage;

#[derive(Clone)]
enum PlusObject {
    Brush(BrushSpec),
    Pen(PenSpec),
    Path(Vec<PathVerb>),
    Font(MetafileFontSpec),
    Image(DecodedImage),
}

pub struct EmfPlusEngine {
    objects: Vec<Option<PlusObject>>,
    world: XForm2D,
    saved: Vec<XForm2D>,
    dpi_x: f32,
    dpi_y: f32,
    page_scale: f32,
    bounds_twip: RectF,
    limits: MetafileLimits,
}

fn r_u16(b: &[u8], off: usize) -> Result<u16, MetafileError> {
    if off + 2 <= b.len() {
        Ok(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        Err(MetafileError::TruncatedRecord)
    }
}

fn r_i16(b: &[u8], off: usize) -> Result<i16, MetafileError> {
    r_u16(b, off).map(|v| v as i16)
}

fn r_u32(b: &[u8], off: usize) -> Result<u32, MetafileError> {
    if off + 4 <= b.len() {
        Ok(u32::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        Err(MetafileError::TruncatedRecord)
    }
}

fn r_f32(b: &[u8], off: usize) -> Result<f32, MetafileError> {
    r_u32(b, off).map(f32::from_bits)
}

impl EmfPlusEngine {
    pub fn new(bounds_twip: RectF, limits: MetafileLimits) -> Self {
        Self {
            objects: vec![None; 64],
            world: XForm2D::IDENTITY,
            saved: Vec::new(),
            dpi_x: 96.0,
            dpi_y: 96.0,
            page_scale: 1.0,
            bounds_twip,
            limits,
        }
    }

    fn unit_to_twip(&self) -> (f32, f32) {
        let sx = (1440.0 / self.dpi_x.max(1.0)) * self.page_scale;
        let sy = (1440.0 / self.dpi_y.max(1.0)) * self.page_scale;
        (sx, sy)
    }

    fn map_pt(&self, x: f32, y: f32) -> PointF {
        let (wx, wy) = self.world.apply(x, y);
        let (sx, sy) = self.unit_to_twip();
        PointF {
            x: (wx * sx).clamp(-100_000.0, self.bounds_twip.width().max(100_000.0)),
            y: (wy * sy).clamp(-100_000.0, self.bounds_twip.height().max(100_000.0)),
        }
    }

    fn map_rect(&self, x: f32, y: f32, w: f32, h: f32) -> RectF {
        let p0 = self.map_pt(x, y);
        let p1 = self.map_pt(x + w, y + h);
        RectF {
            left: p0.x,
            top: p0.y,
            right: p1.x,
            bottom: p1.y,
        }
        .normalized()
    }

    fn resolve_brush(&self, flags: u16, id_or_argb: u32) -> Option<BrushSpec> {
        if (flags & 0x8000) != 0 {
            Some(BrushSpec::Solid(ColorRgba::from_argb(id_or_argb)))
        } else {
            match self.objects.get((id_or_argb & 0x3F) as usize) {
                Some(Some(PlusObject::Brush(b))) => Some(b.clone()),
                _ => None,
            }
        }
    }

    fn resolve_pen(&self, id: usize) -> Option<PenSpec> {
        match self.objects.get(id & 0x3F) {
            Some(Some(PlusObject::Pen(p))) => Some(p.clone()),
            _ => None,
        }
    }

    pub(crate) fn process_chunk(
        &mut self,
        chunk: &[u8],
        out_cmds: &mut Vec<MetafileCommand>,
    ) -> Result<(), MetafileError> {
        let mut pos = 0usize;
        while pos + 12 <= chunk.len() {
            let rec_type = r_u16(chunk, pos)?;
            let flags = r_u16(chunk, pos + 2)?;
            let rec_size = r_u32(chunk, pos + 4)? as usize;
            let data_size = r_u32(chunk, pos + 8)? as usize;
            if rec_size < 12 || pos + rec_size > chunk.len() {
                break;
            }
            let payload_end = (pos + 12 + data_size).min(pos + rec_size);
            let data = &chunk[pos + 12..payload_end];
            pos += rec_size;

            match rec_type {
                0x4001 => {
                    if data.len() >= 16 {
                        let dx = r_u32(data, 8)? as f32;
                        let dy = r_u32(data, 12)? as f32;
                        if dx > 1.0 {
                            self.dpi_x = dx;
                        }
                        if dy > 1.0 {
                            self.dpi_y = dy;
                        }
                    }
                }
                0x4002 => break,
                0x4008 => {
                    let obj_id = (flags & 0x003F) as usize;
                    let obj_type = (flags >> 8) & 0x003F;
                    if let Some(parsed) = self.parse_object(obj_type, data)? {
                        self.objects[obj_id] = Some(parsed);
                    }
                }
                0x400A => {
                    let brush = if data.len() >= 4 {
                        self.resolve_brush(flags, r_u32(data, 0)?)
                    } else {
                        None
                    };
                    let cnt = if data.len() >= 8 {
                        r_u32(data, 4)? as usize
                    } else {
                        0
                    };
                    let compressed = (flags & 0x4000) != 0;
                    let mut off = 8usize;
                    for _ in 0..cnt {
                        let (x, y, w, h) = read_plus_rect(data, &mut off, compressed)?;
                        let rect = self.map_rect(x, y, w, h);
                        push_checked(
                            out_cmds,
                            MetafileCommand::DrawRect {
                                rect,
                                corner_rx: 0.0,
                                corner_ry: 0.0,
                                pen: None,
                                brush: brush.clone(),
                            },
                            self.limits.max_commands,
                        )?;
                    }
                }
                0x400B => {
                    let pen = self.resolve_pen((flags & 0x3F) as usize);
                    let cnt = if data.len() >= 4 {
                        r_u32(data, 0)? as usize
                    } else {
                        0
                    };
                    let compressed = (flags & 0x4000) != 0;
                    let mut off = 4usize;
                    for _ in 0..cnt {
                        let (x, y, w, h) = read_plus_rect(data, &mut off, compressed)?;
                        let rect = self.map_rect(x, y, w, h);
                        push_checked(
                            out_cmds,
                            MetafileCommand::DrawRect {
                                rect,
                                corner_rx: 0.0,
                                corner_ry: 0.0,
                                pen: pen.clone(),
                                brush: None,
                            },
                            self.limits.max_commands,
                        )?;
                    }
                }
                0x400C => {
                    if data.len() >= 8 {
                        let brush = self.resolve_brush(flags, r_u32(data, 0)?);
                        let cnt = r_u32(data, 4)? as usize;
                        if cnt > self.limits.max_points_per_record {
                            return Err(MetafileError::PointLimitExceeded {
                                count: cnt,
                                max: self.limits.max_points_per_record,
                            });
                        }
                        let compressed = (flags & 0x4000) != 0;
                        let mut off = 8usize;
                        let mut pts = Vec::with_capacity(cnt);
                        for _ in 0..cnt {
                            let (x, y) = read_plus_point(data, &mut off, compressed)?;
                            pts.push(self.map_pt(x, y));
                        }
                        push_checked(
                            out_cmds,
                            MetafileCommand::DrawPolygon {
                                points: pts,
                                closed: true,
                                pen: None,
                                brush,
                                fill_rule: FillRule::EvenOdd,
                            },
                            self.limits.max_commands,
                        )?;
                    }
                }
                0x400D => {
                    if data.len() >= 4 {
                        let pen = self.resolve_pen((flags & 0x3F) as usize);
                        let cnt = r_u32(data, 0)? as usize;
                        if cnt > self.limits.max_points_per_record {
                            return Err(MetafileError::PointLimitExceeded {
                                count: cnt,
                                max: self.limits.max_points_per_record,
                            });
                        }
                        let compressed = (flags & 0x4000) != 0;
                        let closed = (flags & 0x2000) != 0;
                        let mut off = 4usize;
                        let mut pts = Vec::with_capacity(cnt);
                        for _ in 0..cnt {
                            let (x, y) = read_plus_point(data, &mut off, compressed)?;
                            pts.push(self.map_pt(x, y));
                        }
                        push_checked(
                            out_cmds,
                            MetafileCommand::DrawPolygon {
                                points: pts,
                                closed,
                                pen,
                                brush: None,
                                fill_rule: FillRule::EvenOdd,
                            },
                            self.limits.max_commands,
                        )?;
                    }
                }
                0x400E | 0x400F => {
                    let is_fill = rec_type == 0x400E;
                    let mut off = 0usize;
                    let brush = if is_fill && data.len() >= 4 {
                        off = 4;
                        self.resolve_brush(flags, r_u32(data, 0)?)
                    } else {
                        None
                    };
                    let pen = if !is_fill {
                        self.resolve_pen((flags & 0x3F) as usize)
                    } else {
                        None
                    };
                    let compressed = (flags & 0x4000) != 0;
                    if let Ok((x, y, w, h)) = read_plus_rect(data, &mut off, compressed) {
                        let rect = self.map_rect(x, y, w, h);
                        push_checked(
                            out_cmds,
                            MetafileCommand::DrawEllipse { rect, pen, brush },
                            self.limits.max_commands,
                        )?;
                    }
                }
                0x4010..=0x4012 => {
                    let mut off = 0usize;
                    let brush = if rec_type == 0x4010 && data.len() >= 4 {
                        off = 4;
                        self.resolve_brush(flags, r_u32(data, 0)?)
                    } else {
                        None
                    };
                    let pen = if rec_type != 0x4010 {
                        self.resolve_pen((flags & 0x3F) as usize)
                    } else {
                        None
                    };
                    if data.len() >= off + 8 {
                        let start_deg = r_f32(data, off)?;
                        let sweep_deg = r_f32(data, off + 4)?;
                        off += 8;
                        let compressed = (flags & 0x4000) != 0;
                        if let Ok((x, y, w, h)) = read_plus_rect(data, &mut off, compressed) {
                            let rect = self.map_rect(x, y, w, h);
                            let mode = if rec_type == 0x4012 {
                                ArcMode::OpenArc
                            } else {
                                ArcMode::Pie
                            };
                            push_checked(
                                out_cmds,
                                MetafileCommand::DrawArcPieChord {
                                    rect,
                                    start_deg,
                                    sweep_deg,
                                    mode,
                                    pen,
                                    brush,
                                },
                                self.limits.max_commands,
                            )?;
                        }
                    }
                }
                0x4014 => {
                    if data.len() >= 4 {
                        let brush = self.resolve_brush(flags, r_u32(data, 0)?);
                        let path_id = (flags & 0x3F) as usize;
                        if let Some(Some(PlusObject::Path(verbs))) = self.objects.get(path_id) {
                            let mapped = self.map_verbs(verbs);
                            push_checked(
                                out_cmds,
                                MetafileCommand::DrawPath {
                                    verbs: mapped,
                                    pen: None,
                                    brush,
                                    fill_rule: FillRule::EvenOdd,
                                },
                                self.limits.max_commands,
                            )?;
                        }
                    }
                }
                0x4015 => {
                    let path_id = (flags & 0x3F) as usize;
                    let pen_id = if data.len() >= 4 {
                        r_u32(data, 0)? as usize
                    } else {
                        0
                    };
                    let pen = self.resolve_pen(pen_id);
                    if let Some(Some(PlusObject::Path(verbs))) = self.objects.get(path_id) {
                        let mapped = self.map_verbs(verbs);
                        push_checked(
                            out_cmds,
                            MetafileCommand::DrawPath {
                                verbs: mapped,
                                pen,
                                brush: None,
                                fill_rule: FillRule::EvenOdd,
                            },
                            self.limits.max_commands,
                        )?;
                    }
                }
                0x401A => {
                    let img_id = (flags & 0x3F) as usize;
                    if let Some(Some(PlusObject::Image(img))) = self.objects.get(img_id).cloned() {
                        if data.len() >= 24 {
                            let compressed = (flags & 0x4000) != 0;
                            let mut off = 24usize;
                            if let Ok((x, y, w, h)) = read_plus_rect(data, &mut off, compressed) {
                                let dest = self.map_rect(x, y, w, h);
                                push_checked(
                                    out_cmds,
                                    MetafileCommand::DrawBitmap { dest, image: img },
                                    self.limits.max_commands,
                                )?;
                            }
                        }
                    }
                }
                0x401C => {
                    if data.len() >= 28 {
                        let brush = self.resolve_brush(flags, r_u32(data, 0)?);
                        let color = match brush {
                            Some(BrushSpec::Solid(c)) => c,
                            _ => ColorRgba::BLACK,
                        };
                        let font_id = (flags & 0x3F) as usize;
                        let font = match self.objects.get(font_id) {
                            Some(Some(PlusObject::Font(f))) => f.clone(),
                            _ => MetafileFontSpec::default(),
                        };
                        let len = r_u32(data, 8)? as usize;
                        let rx = r_f32(data, 12)?;
                        let ry = r_f32(data, 16)?;
                        if data.len() >= 28 + len * 2 {
                            let mut u16s = Vec::with_capacity(len);
                            for i in 0..len {
                                u16s.push(r_u16(data, 28 + i * 2)?);
                            }
                            let text = String::from_utf16_lossy(&u16s);
                            let origin = self.map_pt(rx, ry);
                            push_checked(
                                out_cmds,
                                MetafileCommand::DrawText {
                                    origin,
                                    text,
                                    font,
                                    color,
                                    bg: None,
                                },
                                self.limits.max_commands,
                            )?;
                        }
                    }
                }
                0x402A => {
                    if data.len() >= 24 {
                        self.world = XForm2D {
                            m11: r_f32(data, 0)?,
                            m12: r_f32(data, 4)?,
                            m21: r_f32(data, 8)?,
                            m22: r_f32(data, 12)?,
                            dx: r_f32(data, 16)?,
                            dy: r_f32(data, 20)?,
                        };
                    }
                }
                0x402B => self.world = XForm2D::IDENTITY,
                0x402C => {
                    if data.len() >= 24 {
                        let xf = XForm2D {
                            m11: r_f32(data, 0)?,
                            m12: r_f32(data, 4)?,
                            m21: r_f32(data, 8)?,
                            m22: r_f32(data, 12)?,
                            dx: r_f32(data, 16)?,
                            dy: r_f32(data, 20)?,
                        };
                        self.world = if (flags & 0x2000) != 0 {
                            XForm2D::multiply(self.world, xf)
                        } else {
                            XForm2D::multiply(xf, self.world)
                        };
                    }
                }
                0x402D => {
                    if data.len() >= 8 {
                        let dx = r_f32(data, 0)?;
                        let dy = r_f32(data, 4)?;
                        self.world.dx += dx;
                        self.world.dy += dy;
                    }
                }
                0x402E => {
                    if data.len() >= 8 {
                        let sx = r_f32(data, 0)?;
                        let sy = r_f32(data, 4)?;
                        self.world.m11 *= sx;
                        self.world.m22 *= sy;
                    }
                }
                0x4025 => {
                    if self.saved.len() < 64 {
                        self.saved.push(self.world);
                    }
                }
                0x4026 => {
                    if let Some(w) = self.saved.pop() {
                        self.world = w;
                    }
                }
                0x4030 if data.len() >= 4 => {
                    self.page_scale = r_f32(data, 0)?.max(0.001);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn map_verbs(&self, verbs: &[PathVerb]) -> Vec<PathVerb> {
        verbs
            .iter()
            .map(|v| match *v {
                PathVerb::MoveTo(p) => PathVerb::MoveTo(self.map_pt(p.x, p.y)),
                PathVerb::LineTo(p) => PathVerb::LineTo(self.map_pt(p.x, p.y)),
                PathVerb::CubicTo(a, b, c) => PathVerb::CubicTo(
                    self.map_pt(a.x, a.y),
                    self.map_pt(b.x, b.y),
                    self.map_pt(c.x, c.y),
                ),
                PathVerb::Close => PathVerb::Close,
            })
            .collect()
    }

    fn parse_object(
        &self,
        obj_type: u16,
        data: &[u8],
    ) -> Result<Option<PlusObject>, MetafileError> {
        match obj_type {
            1 => {
                if data.len() < 12 {
                    return Ok(None);
                }
                let btype = r_u32(data, 4)?;
                if btype == 0 {
                    let argb = r_u32(data, 8)?;
                    Ok(Some(PlusObject::Brush(BrushSpec::Solid(
                        ColorRgba::from_argb(argb),
                    ))))
                } else if btype == 4 && data.len() >= 40 {
                    let rx = r_f32(data, 12)?;
                    let ry = r_f32(data, 16)?;
                    let rw = r_f32(data, 20)?;
                    let rh = r_f32(data, 24)?;
                    let c0 = ColorRgba::from_argb(r_u32(data, 28)?);
                    let c1 = ColorRgba::from_argb(r_u32(data, 32)?);
                    Ok(Some(PlusObject::Brush(BrushSpec::LinearGradient {
                        start: self.map_pt(rx, ry),
                        end: self.map_pt(rx + rw, ry + rh),
                        c0,
                        c1,
                    })))
                } else {
                    Ok(Some(PlusObject::Brush(BrushSpec::Solid(ColorRgba::BLACK))))
                }
            }
            2 => {
                if data.len() < 28 {
                    return Ok(None);
                }
                let pflags = r_u32(data, 8)?;
                let width = r_f32(data, 16)?;
                let mut off = 20usize;
                if (pflags & 0x0001) != 0 {
                    off += 24;
                }
                for bit in [0x0002u32, 0x0004, 0x0008, 0x0010, 0x0020, 0x0040] {
                    if (pflags & bit) != 0 {
                        off += 4;
                    }
                }
                let color = if off + 12 <= data.len() {
                    ColorRgba::from_argb(r_u32(data, off + 8)?)
                } else {
                    ColorRgba::BLACK
                };
                let (sx, _) = self.unit_to_twip();
                Ok(Some(PlusObject::Pen(PenSpec {
                    style: LineDashStyle::Solid,
                    width_twip: (width * sx).max(10.0),
                    color,
                    cap: LineCapStyle::Round,
                    join: LineJoinStyle::Round,
                })))
            }
            3 => {
                if data.len() < 12 {
                    return Ok(None);
                }
                let cnt = r_u32(data, 4)? as usize;
                let pflags = r_u32(data, 8)?;
                let compressed = (pflags & 0x4000) != 0;
                if cnt > self.limits.max_points_per_record {
                    return Err(MetafileError::PointLimitExceeded {
                        count: cnt,
                        max: self.limits.max_points_per_record,
                    });
                }
                let mut off = 12usize;
                let mut pts = Vec::with_capacity(cnt);
                for _ in 0..cnt {
                    let (x, y) = read_plus_point(data, &mut off, compressed)?;
                    pts.push(PointF { x, y });
                }
                if off + cnt > data.len() {
                    return Ok(None);
                }
                let types = &data[off..off + cnt];
                let mut verbs = Vec::new();
                let mut i = 0usize;
                while i < cnt {
                    let t = types[i] & 0x07;
                    let close = (types[i] & 0x80) != 0;
                    match t {
                        0 => {
                            verbs.push(PathVerb::MoveTo(pts[i]));
                            i += 1;
                        }
                        1 => {
                            verbs.push(PathVerb::LineTo(pts[i]));
                            if close {
                                verbs.push(PathVerb::Close);
                            }
                            i += 1;
                        }
                        3 if i + 2 < cnt => {
                            let c_end = (types[i + 2] & 0x80) != 0;
                            verbs.push(PathVerb::CubicTo(pts[i], pts[i + 1], pts[i + 2]));
                            if close || c_end {
                                verbs.push(PathVerb::Close);
                            }
                            i += 3;
                        }
                        _ => {
                            i += 1;
                        }
                    }
                }
                Ok(Some(PlusObject::Path(verbs)))
            }
            5 => {
                if data.len() < 8 {
                    return Ok(None);
                }
                let itype = r_u32(data, 4)?;
                if itype == 1 && data.len() >= 28 {
                    let btype = r_u32(data, 24)?;
                    if btype == 2 && data.len() > 28 {
                        let img = DecodedImage::decode_auto_with_budget(
                            &data[28..],
                            &self.limits.pixel_budget,
                        )?;
                        return Ok(Some(PlusObject::Image(img)));
                    }
                } else if itype == 2 && data.len() > 16 {
                    let next_depth = self
                        .limits
                        .pixel_budget
                        .check_nesting(self.limits.nesting_depth)?;
                    let mut sub_lim = self.limits;
                    sub_lim.nesting_depth = next_depth;
                    let sub_pic = crate::decode_metafile_with_limits(&data[16..], &sub_lim)?;
                    let rendered = crate::clip_raster::render_metafile_to_rgba(&sub_pic, 128, 128)?;
                    return Ok(Some(PlusObject::Image(rendered)));
                }
                Ok(None)
            }
            6 => {
                if data.len() < 24 {
                    return Ok(None);
                }
                let em_size = r_f32(data, 4)?;
                let style = r_u32(data, 12)?;
                let len = r_u32(data, 20)? as usize;
                let mut u16s = Vec::with_capacity(len.min(64));
                for i in 0..len.min((data.len() - 24) / 2) {
                    u16s.push(r_u16(data, 24 + i * 2)?);
                }
                let (sx, _) = self.unit_to_twip();
                Ok(Some(PlusObject::Font(MetafileFontSpec {
                    family: String::from_utf16_lossy(&u16s),
                    size_twip: (em_size * sx).max(120.0),
                    bold: (style & 1) != 0,
                    italic: (style & 2) != 0,
                    underline: (style & 4) != 0,
                    strikeout: (style & 8) != 0,
                    escapement_tenths_deg: 0,
                })))
            }
            _ => Ok(None),
        }
    }
}

fn read_plus_point(
    b: &[u8],
    off: &mut usize,
    compressed: bool,
) -> Result<(f32, f32), MetafileError> {
    if compressed {
        let x = r_i16(b, *off)? as f32;
        let y = r_i16(b, *off + 2)? as f32;
        *off += 4;
        Ok((x, y))
    } else {
        let x = r_f32(b, *off)?;
        let y = r_f32(b, *off + 4)?;
        *off += 8;
        Ok((x, y))
    }
}

fn read_plus_rect(
    b: &[u8],
    off: &mut usize,
    compressed: bool,
) -> Result<(f32, f32, f32, f32), MetafileError> {
    if compressed {
        let x = r_i16(b, *off)? as f32;
        let y = r_i16(b, *off + 2)? as f32;
        let w = r_i16(b, *off + 4)? as f32;
        let h = r_i16(b, *off + 6)? as f32;
        *off += 8;
        Ok((x, y, w, h))
    } else {
        let x = r_f32(b, *off)?;
        let y = r_f32(b, *off + 4)?;
        let w = r_f32(b, *off + 8)?;
        let h = r_f32(b, *off + 12)?;
        *off += 16;
        Ok((x, y, w, h))
    }
}

fn push_checked(
    cmds: &mut Vec<MetafileCommand>,
    cmd: MetafileCommand,
    max: usize,
) -> Result<(), MetafileError> {
    if cmds.len() >= max {
        Err(MetafileError::CommandLimitExceeded {
            count: cmds.len() + 1,
            max,
        })
    } else {
        cmds.push(cmd);
        Ok(())
    }
}
