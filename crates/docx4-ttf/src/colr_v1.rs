//! Complete OpenType `COLR` v0 & v1 Paint Graph parser and evaluator with `CPAL` palette
//! resolution, 2D affine transform composition, clip boxes, gradients, and composite modes.

use std::collections::BTreeSet;

use crate::colr_cpal::{ColrV0Table, CpalTable, RgbaColor8};
use crate::ot_layout::BinReader;

/// Maximum safe paint-graph recursion depth to guard against cyclic `COLR` graphs.
pub const MAX_COLR_V1_DEPTH: u8 = 32;

/// 2D affine matrix `[xx, yx, xy, yy, dx, dy]` following OpenType `Affine2x3`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine2x3 {
    pub xx: f32,
    pub yx: f32,
    pub xy: f32,
    pub yy: f32,
    pub dx: f32,
    pub dy: f32,
}

impl Default for Affine2x3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine2x3 {
    /// Identity 2D affine transformation.
    pub const IDENTITY: Self = Self {
        xx: 1.0,
        yx: 0.0,
        xy: 0.0,
        yy: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    /// Creates a pure translation matrix.
    pub fn translate(dx: f32, dy: f32) -> Self {
        Self {
            dx,
            dy,
            ..Self::IDENTITY
        }
    }

    /// Creates a scale matrix centered at `(cx, cy)`.
    pub fn scale_around(sx: f32, sy: f32, cx: f32, cy: f32) -> Self {
        Self::translate(cx, cy)
            .mul(Self {
                xx: sx,
                yy: sy,
                ..Self::IDENTITY
            })
            .mul(Self::translate(-cx, -cy))
    }

    /// Creates a counter-clockwise rotation matrix by `angle_half_turns` (1.0 = 180 deg) around `(cx, cy)`.
    pub(crate) fn rotate_around(angle_half_turns: f32, cx: f32, cy: f32) -> Self {
        let rad = angle_half_turns * std::f32::consts::PI;
        let (sin_a, cos_a) = rad.sin_cos();
        Self::translate(cx, cy)
            .mul(Self {
                xx: cos_a,
                yx: sin_a,
                xy: -sin_a,
                yy: cos_a,
                dx: 0.0,
                dy: 0.0,
            })
            .mul(Self::translate(-cx, -cy))
    }

    /// Creates a skew matrix around `(cx, cy)` per OpenType `PaintSkew` specification.
    pub(crate) fn skew_around(
        x_skew_half_turns: f32,
        y_skew_half_turns: f32,
        cx: f32,
        cy: f32,
    ) -> Self {
        let tx = (x_skew_half_turns * std::f32::consts::PI).tan();
        let ty = (y_skew_half_turns * std::f32::consts::PI).tan();
        Self::translate(cx, cy)
            .mul(Self {
                xx: 1.0,
                yx: ty,
                xy: -tx,
                yy: 1.0,
                dx: 0.0,
                dy: 0.0,
            })
            .mul(Self::translate(-cx, -cy))
    }

    /// Concatenates `self * other`.
    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, o: Self) -> Self {
        Self {
            xx: self.xx * o.xx + self.xy * o.yx,
            yx: self.yx * o.xx + self.yy * o.yx,
            xy: self.xx * o.xy + self.xy * o.yy,
            yy: self.yx * o.xy + self.yy * o.yy,
            dx: self.xx * o.dx + self.xy * o.dy + self.dx,
            dy: self.yx * o.dx + self.yy * o.dy + self.dy,
        }
    }

    /// Transforms a 2D point `(x, y)`.
    pub fn transform_point(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.xx * x + self.xy * y + self.dx,
            self.yx * x + self.yy * y + self.dy,
        )
    }
}

/// Gradient extend mode defined by OpenType `COLR` v1 `ColorLine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColrExtendMode {
    Pad,
    Repeat,
    Reflect,
}

impl ColrExtendMode {
    /// Decodes a raw `COLR` v1 extend mode byte.
    pub(crate) fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Repeat,
            2 => Self::Reflect,
            _ => Self::Pad,
        }
    }
}

/// Resolved RGBA gradient stop in a `COLR` v1 `ColorLine`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedColorStop {
    pub stop_offset: f32,
    pub color: RgbaColor8,
    pub alpha_scale: f32,
    pub uses_foreground: bool,
}

/// OpenType `COLR` v1 Porter-Duff and W3C blend composite modes (0..=27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColrCompositeMode {
    Clear,
    Src,
    Dest,
    SrcOver,
    DestOver,
    SrcIn,
    DestIn,
    SrcOut,
    DestOut,
    SrcAtop,
    DestAtop,
    Xor,
    Plus,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Multiply,
    HslHue,
    HslSaturation,
    HslColor,
    HslLuminosity,
}

impl ColrCompositeMode {
    /// Converts an OpenType `CompositeMode` numeric code into `ColrCompositeMode`.
    pub(crate) fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Clear,
            1 => Self::Src,
            2 => Self::Dest,
            3 => Self::SrcOver,
            4 => Self::DestOver,
            5 => Self::SrcIn,
            6 => Self::DestIn,
            7 => Self::SrcOut,
            8 => Self::DestOut,
            9 => Self::SrcAtop,
            10 => Self::DestAtop,
            11 => Self::Xor,
            12 => Self::Plus,
            13 => Self::Screen,
            14 => Self::Overlay,
            15 => Self::Darken,
            16 => Self::Lighten,
            17 => Self::ColorDodge,
            18 => Self::ColorBurn,
            19 => Self::HardLight,
            20 => Self::SoftLight,
            21 => Self::Difference,
            22 => Self::Exclusion,
            23 => Self::Multiply,
            24 => Self::HslHue,
            25 => Self::HslSaturation,
            26 => Self::HslColor,
            27 => Self::HslLuminosity,
            _ => Self::SrcOver,
        }
    }
}

/// Resolved paint fill specification produced by evaluating a `COLR` v1 paint subtree.
#[derive(Debug, Clone, PartialEq)]
pub enum EvaluatedPaintFill {
    Solid {
        color: RgbaColor8,
        alpha_scale: f32,
        uses_foreground: bool,
    },
    LinearGradient {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        extend: ColrExtendMode,
        stops: Vec<ResolvedColorStop>,
    },
    RadialGradient {
        x0: f32,
        y0: f32,
        r0: f32,
        x1: f32,
        y1: f32,
        r1: f32,
        extend: ColrExtendMode,
        stops: Vec<ResolvedColorStop>,
    },
    SweepGradient {
        cx: f32,
        cy: f32,
        start_angle: f32,
        end_angle: f32,
        extend: ColrExtendMode,
        stops: Vec<ResolvedColorStop>,
    },
}

/// Flattened drawing command emitted by the `COLR` v0/v1 evaluator.
#[derive(Debug, Clone, PartialEq)]
pub enum ColrDrawOp {
    PushClipBox {
        xmin: f32,
        ymin: f32,
        xmax: f32,
        ymax: f32,
    },
    PopClip,
    PushGlyphClip {
        glyph_id: u16,
        transform: Affine2x3,
    },
    FillPaint {
        paint: EvaluatedPaintFill,
        transform: Affine2x3,
    },
    PushCompositeGroup,
    PopCompositeGroup {
        mode: ColrCompositeMode,
    },
}

/// Bounding clip box defined in `COLR` v1 `ClipList`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColrClipBox {
    pub xmin: i16,
    pub ymin: i16,
    pub xmax: i16,
    pub ymax: i16,
}

/// Parsed OpenType `COLR` v0 and v1 table with raw paint graph backing store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColrV1Table {
    pub version: u16,
    pub v0: Option<ColrV0Table>,
    base_glyph_paints: Vec<(u16, usize)>,
    layer_paint_offsets: Vec<usize>,
    clip_records: Vec<(u16, u16, ColrClipBoxRaw)>,
    raw: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ColrClipBoxRaw {
    xmin: i16,
    ymin: i16,
    xmax: i16,
    ymax: i16,
}

impl ColrV1Table {
    /// Parses either a `COLR` v0 or `COLR` v1 binary table.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let r = BinReader::new(bytes);
        let version = r.u16_at(0)?;
        let v0 = ColrV0Table::parse(bytes);
        if version == 0 {
            return Some(Self {
                version,
                v0,
                base_glyph_paints: Vec::new(),
                layer_paint_offsets: Vec::new(),
                clip_records: Vec::new(),
                raw: bytes.to_vec(),
            });
        }
        if version != 1 || bytes.len() < 34 {
            return None;
        }
        let bgl_off = r.u32_at(14)? as usize;
        let ll_off = r.u32_at(18)? as usize;
        let cl_off = r.u32_at(22)? as usize;
        let base_glyph_paints = parse_base_glyph_list(r, bgl_off)?;
        let layer_paint_offsets = if ll_off != 0 {
            parse_layer_list(r, ll_off)?
        } else {
            Vec::new()
        };
        let clip_records = if cl_off != 0 {
            parse_clip_list(r, cl_off).unwrap_or_default()
        } else {
            Vec::new()
        };
        Some(Self {
            version,
            v0,
            base_glyph_paints,
            layer_paint_offsets,
            clip_records,
            raw: bytes.to_vec(),
        })
    }

    /// Returns true if `gid` has either a v1 paint graph or v0 color layers.
    pub fn has_color_glyph(&self, gid: u16) -> bool {
        self.find_v1_paint_offset(gid).is_some()
            || self
                .v0
                .as_ref()
                .and_then(|v0| {
                    let dummy = CpalTable {
                        num_palette_entries: 1,
                        palettes: vec![vec![RgbaColor8 {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 255,
                        }]],
                    };
                    v0.resolve_glyph_layers(
                        gid,
                        &dummy,
                        0,
                        RgbaColor8 {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 255,
                        },
                    )
                })
                .is_some()
    }

    /// Returns the optional `ClipBox` for `gid`.
    pub fn clip_box(&self, gid: u16) -> Option<ColrClipBox> {
        for &(start, end, cb) in &self.clip_records {
            if gid >= start && gid <= end {
                return Some(ColrClipBox {
                    xmin: cb.xmin,
                    ymin: cb.ymin,
                    xmax: cb.xmax,
                    ymax: cb.ymax,
                });
            }
        }
        None
    }

    /// Evaluates `gid` into a sequence of flattened `ColrDrawOp` instructions.
    pub fn evaluate_glyph(
        &self,
        gid: u16,
        cpal: &CpalTable,
        palette_index: usize,
        foreground: RgbaColor8,
    ) -> Option<Vec<ColrDrawOp>> {
        if let Some(paint_off) = self.find_v1_paint_offset(gid) {
            return self.evaluate_v1_graph(gid, paint_off, cpal, palette_index, foreground);
        }
        self.evaluate_v0_fallback(gid, cpal, palette_index, foreground)
    }

    fn evaluate_v1_graph(
        &self,
        gid: u16,
        paint_off: usize,
        cpal: &CpalTable,
        palette_index: usize,
        foreground: RgbaColor8,
    ) -> Option<Vec<ColrDrawOp>> {
        let mut ops = Vec::new();
        let clip = self.clip_box(gid);
        if let Some(cb) = clip {
            ops.push(ColrDrawOp::PushClipBox {
                xmin: cb.xmin as f32,
                ymin: cb.ymin as f32,
                xmax: cb.xmax as f32,
                ymax: cb.ymax as f32,
            });
        }
        let mut visited = BTreeSet::new();
        let mut ctx = EvalCtx {
            table: self,
            cpal,
            palette_index,
            foreground,
            ops: &mut ops,
            visited: &mut visited,
        };
        ctx.eval_paint(paint_off, Affine2x3::IDENTITY, 0)?;
        if clip.is_some() {
            ops.push(ColrDrawOp::PopClip);
        }
        Some(ops)
    }

    fn evaluate_v0_fallback(
        &self,
        gid: u16,
        cpal: &CpalTable,
        palette_index: usize,
        foreground: RgbaColor8,
    ) -> Option<Vec<ColrDrawOp>> {
        let v0 = self.v0.as_ref()?;
        let layers = v0.resolve_glyph_layers(gid, cpal, palette_index, foreground)?;
        let mut ops = Vec::with_capacity(layers.len() * 3);
        for l in layers {
            ops.push(ColrDrawOp::PushGlyphClip {
                glyph_id: l.layer_glyph_id,
                transform: Affine2x3::IDENTITY,
            });
            ops.push(ColrDrawOp::FillPaint {
                paint: EvaluatedPaintFill::Solid {
                    color: l.color,
                    alpha_scale: 1.0,
                    uses_foreground: l.uses_foreground_text_color,
                },
                transform: Affine2x3::IDENTITY,
            });
            ops.push(ColrDrawOp::PopClip);
        }
        Some(ops)
    }

    fn find_v1_paint_offset(&self, gid: u16) -> Option<usize> {
        let idx = self
            .base_glyph_paints
            .binary_search_by_key(&gid, |&(g, _)| g)
            .ok()?;
        Some(self.base_glyph_paints[idx].1)
    }
}

struct EvalCtx<'a> {
    table: &'a ColrV1Table,
    cpal: &'a CpalTable,
    palette_index: usize,
    foreground: RgbaColor8,
    ops: &'a mut Vec<ColrDrawOp>,
    visited: &'a mut BTreeSet<usize>,
}

impl<'a> EvalCtx<'a> {
    fn resolve_color(&self, palette_entry: u16) -> (RgbaColor8, bool) {
        if palette_entry == 0xFFFF {
            return (self.foreground, true);
        }
        let pal = self
            .cpal
            .palettes
            .get(self.palette_index)
            .or_else(|| self.cpal.palettes.first());
        let color = pal
            .and_then(|p| p.get(palette_entry as usize).copied())
            .unwrap_or(self.foreground);
        (color, false)
    }

    fn eval_paint(&mut self, off: usize, xform: Affine2x3, depth: u8) -> Option<()> {
        if depth > MAX_COLR_V1_DEPTH || !self.visited.insert(off) {
            return None;
        }
        let r = BinReader::new(&self.table.raw);
        let fmt = r.u8_at(off)?;
        let result = match fmt {
            1 => self.eval_colr_layers(r, off, xform, depth),
            2 | 3 => self.eval_solid(r, off, xform),
            4 | 5 => self.eval_linear_gradient(r, off, xform),
            6 | 7 => self.eval_radial_gradient(r, off, xform),
            8 | 9 => self.eval_sweep_gradient(r, off, xform),
            10 => self.eval_glyph(r, off, xform, depth),
            11 => self.eval_colr_glyph(r, off, xform, depth),
            12..=31 => self.eval_transform_paint(r, off, fmt, xform, depth),
            32 => self.eval_composite(r, off, xform, depth),
            _ => None,
        };
        self.visited.remove(&off);
        result
    }

    fn eval_colr_layers(
        &mut self,
        r: BinReader<'_>,
        off: usize,
        xform: Affine2x3,
        depth: u8,
    ) -> Option<()> {
        let num = r.u8_at(off + 1)? as usize;
        let first = r.u32_at(off + 2)? as usize;
        let end = first.checked_add(num)?;
        if end > self.table.layer_paint_offsets.len() {
            return None;
        }
        for &p_off in &self.table.layer_paint_offsets[first..end] {
            self.eval_paint(p_off, xform, depth + 1)?;
        }
        Some(())
    }

    fn eval_solid(&mut self, r: BinReader<'_>, off: usize, xform: Affine2x3) -> Option<()> {
        let pal_idx = r.u16_at(off + 1)?;
        let alpha_scale = r.f2dot14_at(off + 3)?.clamp(0.0, 1.0);
        let (color, uses_foreground) = self.resolve_color(pal_idx);
        self.ops.push(ColrDrawOp::FillPaint {
            paint: EvaluatedPaintFill::Solid {
                color,
                alpha_scale,
                uses_foreground,
            },
            transform: xform,
        });
        Some(())
    }

    fn eval_linear_gradient(
        &mut self,
        r: BinReader<'_>,
        off: usize,
        xform: Affine2x3,
    ) -> Option<()> {
        let cl_off = off.checked_add(r.u24_at(off + 1)? as usize)?;
        let (extend, stops) = self.parse_color_line(r, cl_off)?;
        let x0 = r.i16_at(off + 4)? as f32;
        let y0 = r.i16_at(off + 6)? as f32;
        let x1 = r.i16_at(off + 8)? as f32;
        let y1 = r.i16_at(off + 10)? as f32;
        let x2 = r.i16_at(off + 12)? as f32;
        let y2 = r.i16_at(off + 14)? as f32;
        self.ops.push(ColrDrawOp::FillPaint {
            paint: EvaluatedPaintFill::LinearGradient {
                x0,
                y0,
                x1,
                y1,
                x2,
                y2,
                extend,
                stops,
            },
            transform: xform,
        });
        Some(())
    }

    fn eval_radial_gradient(
        &mut self,
        r: BinReader<'_>,
        off: usize,
        xform: Affine2x3,
    ) -> Option<()> {
        let cl_off = off.checked_add(r.u24_at(off + 1)? as usize)?;
        let (extend, stops) = self.parse_color_line(r, cl_off)?;
        let x0 = r.i16_at(off + 4)? as f32;
        let y0 = r.i16_at(off + 6)? as f32;
        let r0 = r.u16_at(off + 8)? as f32;
        let x1 = r.i16_at(off + 10)? as f32;
        let y1 = r.i16_at(off + 12)? as f32;
        let r1 = r.u16_at(off + 14)? as f32;
        self.ops.push(ColrDrawOp::FillPaint {
            paint: EvaluatedPaintFill::RadialGradient {
                x0,
                y0,
                r0,
                x1,
                y1,
                r1,
                extend,
                stops,
            },
            transform: xform,
        });
        Some(())
    }

    fn eval_sweep_gradient(
        &mut self,
        r: BinReader<'_>,
        off: usize,
        xform: Affine2x3,
    ) -> Option<()> {
        let cl_off = off.checked_add(r.u24_at(off + 1)? as usize)?;
        let (extend, stops) = self.parse_color_line(r, cl_off)?;
        let cx = r.i16_at(off + 4)? as f32;
        let cy = r.i16_at(off + 6)? as f32;
        let start_angle = r.f2dot14_at(off + 8)?;
        let end_angle = r.f2dot14_at(off + 10)?;
        self.ops.push(ColrDrawOp::FillPaint {
            paint: EvaluatedPaintFill::SweepGradient {
                cx,
                cy,
                start_angle,
                end_angle,
                extend,
                stops,
            },
            transform: xform,
        });
        Some(())
    }

    fn eval_glyph(
        &mut self,
        r: BinReader<'_>,
        off: usize,
        xform: Affine2x3,
        depth: u8,
    ) -> Option<()> {
        let paint_off = off.checked_add(r.u24_at(off + 1)? as usize)?;
        let glyph_id = r.u16_at(off + 4)?;
        self.ops.push(ColrDrawOp::PushGlyphClip {
            glyph_id,
            transform: xform,
        });
        self.eval_paint(paint_off, xform, depth + 1)?;
        self.ops.push(ColrDrawOp::PopClip);
        Some(())
    }

    fn eval_colr_glyph(
        &mut self,
        r: BinReader<'_>,
        off: usize,
        xform: Affine2x3,
        depth: u8,
    ) -> Option<()> {
        let ref_gid = r.u16_at(off + 1)?;
        let target_off = self.table.find_v1_paint_offset(ref_gid)?;
        self.eval_paint(target_off, xform, depth + 1)
    }

    fn eval_transform_paint(
        &mut self,
        r: BinReader<'_>,
        off: usize,
        fmt: u8,
        xform: Affine2x3,
        depth: u8,
    ) -> Option<()> {
        let child_off = off.checked_add(r.u24_at(off + 1)? as usize)?;
        let local = decode_paint_transform(r, off, fmt)?;
        self.eval_paint(child_off, xform.mul(local), depth + 1)
    }

    fn eval_composite(
        &mut self,
        r: BinReader<'_>,
        off: usize,
        xform: Affine2x3,
        depth: u8,
    ) -> Option<()> {
        let src_off = off.checked_add(r.u24_at(off + 1)? as usize)?;
        let mode = ColrCompositeMode::from_u8(r.u8_at(off + 4)?);
        let dst_off = off.checked_add(r.u24_at(off + 5)? as usize)?;
        self.ops.push(ColrDrawOp::PushCompositeGroup);
        self.eval_paint(dst_off, xform, depth + 1)?;
        self.eval_paint(src_off, xform, depth + 1)?;
        self.ops.push(ColrDrawOp::PopCompositeGroup { mode });
        Some(())
    }

    fn parse_color_line(
        &self,
        r: BinReader<'_>,
        off: usize,
    ) -> Option<(ColrExtendMode, Vec<ResolvedColorStop>)> {
        let extend = ColrExtendMode::from_u8(r.u8_at(off)?);
        let cnt = r.u16_at(off + 1)? as usize;
        let mut stops = Vec::with_capacity(cnt);
        for i in 0..cnt {
            let p = off + 3 + i * 6;
            let stop_offset = r.f2dot14_at(p)?;
            let pal_idx = r.u16_at(p + 2)?;
            let alpha_scale = r.f2dot14_at(p + 4)?.clamp(0.0, 1.0);
            let (color, uses_foreground) = self.resolve_color(pal_idx);
            stops.push(ResolvedColorStop {
                stop_offset,
                color,
                alpha_scale,
                uses_foreground,
            });
        }
        Some((extend, stops))
    }
}

fn decode_paint_transform(r: BinReader<'_>, off: usize, fmt: u8) -> Option<Affine2x3> {
    match fmt {
        12..=15 => decode_matrix_or_translate(r, off, fmt),
        16..=23 => decode_scale_transform(r, off, fmt),
        24..=31 => decode_rotate_or_skew(r, off, fmt),
        _ => None,
    }
}

fn decode_matrix_or_translate(r: BinReader<'_>, off: usize, fmt: u8) -> Option<Affine2x3> {
    if fmt <= 13 {
        let a_off = off.checked_add(r.u24_at(off + 4)? as usize)?;
        Some(Affine2x3 {
            xx: r.fixed16_16_at(a_off)?,
            yx: r.fixed16_16_at(a_off + 4)?,
            xy: r.fixed16_16_at(a_off + 8)?,
            yy: r.fixed16_16_at(a_off + 12)?,
            dx: r.fixed16_16_at(a_off + 16)?,
            dy: r.fixed16_16_at(a_off + 20)?,
        })
    } else {
        Some(Affine2x3::translate(
            r.i16_at(off + 4)? as f32,
            r.i16_at(off + 6)? as f32,
        ))
    }
}

fn decode_scale_transform(r: BinReader<'_>, off: usize, fmt: u8) -> Option<Affine2x3> {
    match fmt {
        16 | 17 => Some(Affine2x3::scale_around(
            r.f2dot14_at(off + 4)?,
            r.f2dot14_at(off + 6)?,
            0.0,
            0.0,
        )),
        18 | 19 => Some(Affine2x3::scale_around(
            r.f2dot14_at(off + 4)?,
            r.f2dot14_at(off + 6)?,
            r.i16_at(off + 8)? as f32,
            r.i16_at(off + 10)? as f32,
        )),
        20 | 21 => {
            let s = r.f2dot14_at(off + 4)?;
            Some(Affine2x3::scale_around(s, s, 0.0, 0.0))
        }
        22 | 23 => {
            let s = r.f2dot14_at(off + 4)?;
            Some(Affine2x3::scale_around(
                s,
                s,
                r.i16_at(off + 6)? as f32,
                r.i16_at(off + 8)? as f32,
            ))
        }
        _ => None,
    }
}

fn decode_rotate_or_skew(r: BinReader<'_>, off: usize, fmt: u8) -> Option<Affine2x3> {
    match fmt {
        24 | 25 => Some(Affine2x3::rotate_around(r.f2dot14_at(off + 4)?, 0.0, 0.0)),
        26 | 27 => Some(Affine2x3::rotate_around(
            r.f2dot14_at(off + 4)?,
            r.i16_at(off + 6)? as f32,
            r.i16_at(off + 8)? as f32,
        )),
        28 | 29 => Some(Affine2x3::skew_around(
            r.f2dot14_at(off + 4)?,
            r.f2dot14_at(off + 6)?,
            0.0,
            0.0,
        )),
        30 | 31 => Some(Affine2x3::skew_around(
            r.f2dot14_at(off + 4)?,
            r.f2dot14_at(off + 6)?,
            r.i16_at(off + 8)? as f32,
            r.i16_at(off + 10)? as f32,
        )),
        _ => None,
    }
}

fn parse_base_glyph_list(r: BinReader<'_>, base: usize) -> Option<Vec<(u16, usize)>> {
    let cnt = r.u32_at(base)? as usize;
    if base.checked_add(4)?.checked_add(cnt.checked_mul(6)?)? > r.len() {
        return None;
    }
    let mut out = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let p = base + 4 + i * 6;
        let gid = r.u16_at(p)?;
        let paint_off = base.checked_add(r.u32_at(p + 2)? as usize)?;
        out.push((gid, paint_off));
    }
    out.sort_by_key(|&(g, _)| g);
    Some(out)
}

fn parse_layer_list(r: BinReader<'_>, base: usize) -> Option<Vec<usize>> {
    let cnt = r.u32_at(base)? as usize;
    if base.checked_add(4)?.checked_add(cnt.checked_mul(4)?)? > r.len() {
        return None;
    }
    let mut out = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let p = base + 4 + i * 4;
        out.push(base.checked_add(r.u32_at(p)? as usize)?);
    }
    Some(out)
}

fn parse_clip_list(r: BinReader<'_>, base: usize) -> Option<Vec<(u16, u16, ColrClipBoxRaw)>> {
    let fmt = r.u8_at(base)?;
    if fmt != 1 {
        return None;
    }
    let cnt = r.u32_at(base + 1)? as usize;
    let mut out = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let p = base + 5 + i * 7;
        let start = r.u16_at(p)?;
        let end = r.u16_at(p + 2)?;
        let cb_off = base.checked_add(r.u24_at(p + 4)? as usize)?;
        let cb_fmt = r.u8_at(cb_off)?;
        if cb_fmt == 1 || cb_fmt == 2 {
            out.push((
                start,
                end,
                ColrClipBoxRaw {
                    xmin: r.i16_at(cb_off + 1)?,
                    ymin: r.i16_at(cb_off + 3)?,
                    xmax: r.i16_at(cb_off + 5)?,
                    ymax: r.i16_at(cb_off + 7)?,
                },
            ));
        }
    }
    Some(out)
}

/// Synthesizes a valid `COLR` v1 binary table with a translated gradient + solid composite glyph.
pub fn synthesize_colr_v1_gradient_binary(
    base_gid: u16,
    layer_gid_a: u16,
    layer_gid_b: u16,
) -> Vec<u8> {
    let mut b = vec![0u8; 34];
    b[0..2].copy_from_slice(&1u16.to_be_bytes());
    b[14..18].copy_from_slice(&34u32.to_be_bytes());
    b.extend_from_slice(&1u32.to_be_bytes());
    b.extend_from_slice(&base_gid.to_be_bytes());
    b.extend_from_slice(&10u32.to_be_bytes());
    b.push(32u8);
    push_u24(&mut b, 20);
    b.push(23u8);
    push_u24(&mut b, 8);
    append_solid_glyph_paint(&mut b, layer_gid_a);
    append_translated_gradient_paint(&mut b, layer_gid_b);
    b
}

fn append_solid_glyph_paint(b: &mut Vec<u8>, gid: u16) {
    b.push(10u8);
    push_u24(b, 6);
    b.extend_from_slice(&gid.to_be_bytes());
    b.push(2u8);
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&16384i16.to_be_bytes());
    b.push(0u8);
}

fn append_translated_gradient_paint(b: &mut Vec<u8>, gid: u16) {
    b.push(14u8);
    push_u24(b, 8);
    b.extend_from_slice(&20i16.to_be_bytes());
    b.extend_from_slice(&(-10i16).to_be_bytes());
    b.push(10u8);
    push_u24(b, 6);
    b.extend_from_slice(&gid.to_be_bytes());
    b.push(4u8);
    push_u24(b, 16);
    for v in [0i16, 0, 1000, 0, 0, 1000] {
        b.extend_from_slice(&v.to_be_bytes());
    }
    b.push(0u8);
    b.extend_from_slice(&2u16.to_be_bytes());
    b.extend_from_slice(&0i16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&16384i16.to_be_bytes());
    b.extend_from_slice(&16384i16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&16384i16.to_be_bytes());
}

fn push_u24(out: &mut Vec<u8>, v: u32) {
    out.push(((v >> 16) & 0xFF) as u8);
    out.push(((v >> 8) & 0xFF) as u8);
    out.push((v & 0xFF) as u8);
}
