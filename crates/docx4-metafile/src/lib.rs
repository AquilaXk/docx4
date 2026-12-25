// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `#![forbid(unsafe_code)]` vector metafile interpreter, rasterizer, PDF operator emitter,
//! and binary encoder for `[MS-WMF]`, `[MS-EMF]`, `[MS-EMFPLUS]`, and Apple QuickDraw `PICT`.

#![forbid(unsafe_code)]

pub mod aa_rasterizer;
pub mod clip_raster;
pub mod emf;
pub mod emf_builder;
pub mod emfplus;
pub mod gdi_state;
pub mod gradient_brush;
pub mod hatch_rop;
pub mod path_stroke;
pub mod pict;
pub mod record_catalog;
pub mod region_bool;
pub mod svg_bridge;
pub mod svg_emit;
pub mod text_metrics;
pub mod wmf;
pub mod write_emf;

use docx4_image::budget::{PixelBudget, Refusal};
use docx4_image::{DecodedImage, ImageDecodeError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetafileFormat {
    AldusPlaceableWmf,
    StandardWmf,
    Emf,
    EmfPlusDual,
    MacPictV1,
    MacPictV2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ColorRgba {
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub fn from_colorref(v: u32) -> Self {
        Self {
            r: (v & 0xFF) as u8,
            g: ((v >> 8) & 0xFF) as u8,
            b: ((v >> 16) & 0xFF) as u8,
            a: 255,
        }
    }

    pub fn from_argb(v: u32) -> Self {
        Self {
            a: ((v >> 24) & 0xFF) as u8,
            r: ((v >> 16) & 0xFF) as u8,
            g: ((v >> 8) & 0xFF) as u8,
            b: (v & 0xFF) as u8,
        }
    }

    pub fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub fn width(self) -> f32 {
        (self.right - self.left).abs().max(1.0)
    }

    pub fn height(self) -> f32 {
        (self.bottom - self.top).abs().max(1.0)
    }

    pub fn normalized(self) -> Self {
        Self {
            left: self.left.min(self.right),
            top: self.top.min(self.bottom),
            right: self.left.max(self.right),
            bottom: self.top.max(self.bottom),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineDashStyle {
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
    Null,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCapStyle {
    Flat,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineJoinStyle {
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PenSpec {
    pub style: LineDashStyle,
    pub width_twip: f32,
    pub color: ColorRgba,
    pub cap: LineCapStyle,
    pub join: LineJoinStyle,
}

impl Default for PenSpec {
    fn default() -> Self {
        Self {
            style: LineDashStyle::Solid,
            width_twip: 15.0,
            color: ColorRgba::BLACK,
            cap: LineCapStyle::Flat,
            join: LineJoinStyle::Miter,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HatchKind {
    Horizontal,
    Vertical,
    FDiagonal,
    BDiagonal,
    Cross,
    DiagCross,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BrushSpec {
    Null,
    Solid(ColorRgba),
    Hatch {
        kind: HatchKind,
        fg: ColorRgba,
        bg: Option<ColorRgba>,
    },
    LinearGradient {
        start: PointF,
        end: PointF,
        c0: ColorRgba,
        c1: ColorRgba,
    },
}

impl Default for BrushSpec {
    fn default() -> Self {
        Self::Solid(ColorRgba::WHITE)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetafileFontSpec {
    pub family: String,
    pub size_twip: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
    pub escapement_tenths_deg: i32,
}

impl Default for MetafileFontSpec {
    fn default() -> Self {
        Self {
            family: "Arial".to_string(),
            size_twip: 240.0,
            bold: false,
            italic: false,
            underline: false,
            strikeout: false,
            escapement_tenths_deg: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    EvenOdd,
    NonZeroWinding,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathVerb {
    MoveTo(PointF),
    LineTo(PointF),
    CubicTo(PointF, PointF, PointF),
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MetafileCommand {
    SaveClip,
    RestoreClip,
    IntersectClip(RectF),
    DrawPath {
        verbs: Vec<PathVerb>,
        pen: Option<PenSpec>,
        brush: Option<BrushSpec>,
        fill_rule: FillRule,
    },
    DrawPolygon {
        points: Vec<PointF>,
        closed: bool,
        pen: Option<PenSpec>,
        brush: Option<BrushSpec>,
        fill_rule: FillRule,
    },
    DrawPolyPolygon {
        rings: Vec<Vec<PointF>>,
        pen: Option<PenSpec>,
        brush: Option<BrushSpec>,
        fill_rule: FillRule,
    },
    DrawRect {
        rect: RectF,
        corner_rx: f32,
        corner_ry: f32,
        pen: Option<PenSpec>,
        brush: Option<BrushSpec>,
    },
    DrawEllipse {
        rect: RectF,
        pen: Option<PenSpec>,
        brush: Option<BrushSpec>,
    },
    DrawArcPieChord {
        rect: RectF,
        start_deg: f32,
        sweep_deg: f32,
        mode: ArcMode,
        pen: Option<PenSpec>,
        brush: Option<BrushSpec>,
    },
    DrawText {
        origin: PointF,
        text: String,
        font: MetafileFontSpec,
        color: ColorRgba,
        bg: Option<ColorRgba>,
    },
    DrawBitmap {
        dest: RectF,
        image: DecodedImage,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArcMode {
    OpenArc,
    Pie,
    Chord,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetafilePicture {
    pub format: MetafileFormat,
    pub bounds_twip: RectF,
    pub commands: Vec<MetafileCommand>,
    pub record_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetafileLimits {
    pub max_records: usize,
    pub max_commands: usize,
    pub max_points_per_record: usize,
    pub pixel_budget: PixelBudget,
    pub nesting_depth: u8,
}

impl Default for MetafileLimits {
    fn default() -> Self {
        Self {
            max_records: 250_000,
            max_commands: 500_000,
            max_points_per_record: 1_000_000,
            pixel_budget: PixelBudget::default(),
            nesting_depth: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MetafileError {
    UnrecognizedFormat,
    TruncatedRecord,
    MalformedHeader(&'static str),
    RecordLimitExceeded { count: usize, max: usize },
    CommandLimitExceeded { count: usize, max: usize },
    PointLimitExceeded { count: usize, max: usize },
    BudgetRefusal(Refusal),
    ImageError(ImageDecodeError),
}

impl std::fmt::Display for MetafileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnrecognizedFormat => write!(f, "unrecognized metafile format"),
            Self::TruncatedRecord => write!(f, "truncated metafile record"),
            Self::MalformedHeader(msg) => write!(f, "malformed metafile header: {}", msg),
            Self::RecordLimitExceeded { count, max } => {
                write!(f, "metafile record count {} exceeds limit {}", count, max)
            }
            Self::CommandLimitExceeded { count, max } => {
                write!(f, "metafile command count {} exceeds limit {}", count, max)
            }
            Self::PointLimitExceeded { count, max } => {
                write!(f, "metafile point count {} exceeds limit {}", count, max)
            }
            Self::BudgetRefusal(r) => write!(f, "metafile budget refusal: {}", r),
            Self::ImageError(e) => write!(f, "embedded metafile image error: {}", e),
        }
    }
}

impl std::error::Error for MetafileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::BudgetRefusal(r) => Some(r),
            Self::ImageError(e) => Some(e),
            _ => None,
        }
    }
}

impl From<Refusal> for MetafileError {
    fn from(r: Refusal) -> Self {
        Self::BudgetRefusal(r)
    }
}

impl From<ImageDecodeError> for MetafileError {
    fn from(e: ImageDecodeError) -> Self {
        Self::ImageError(e)
    }
}

pub fn sniff_metafile_format(bytes: &[u8]) -> Option<MetafileFormat> {
    if bytes.len() >= 88 && bytes[0..4] == [1, 0, 0, 0] && &bytes[40..44] == b" EMF" {
        return Some(MetafileFormat::Emf);
    }
    if bytes.len() >= 22 && bytes[0..4] == [0xD7, 0xCD, 0xC6, 0x9A] {
        return Some(MetafileFormat::AldusPlaceableWmf);
    }
    if bytes.len() >= 18 {
        let mt = u16::from_le_bytes([bytes[0], bytes[1]]);
        let hs = u16::from_le_bytes([bytes[2], bytes[3]]);
        let ver = u16::from_le_bytes([bytes[4], bytes[5]]);
        if (mt == 1 || mt == 2) && hs == 9 && (ver == 0x0100 || ver == 0x0300) {
            return Some(MetafileFormat::StandardWmf);
        }
    }
    for base in [0usize, 512usize] {
        if bytes.len() >= base + 14 {
            let op_v2 = u16::from_be_bytes([bytes[base + 10], bytes[base + 11]]);
            let ver_v2 = u16::from_be_bytes([bytes[base + 12], bytes[base + 13]]);
            if op_v2 == 0x0011 && ver_v2 == 0x02FF {
                return Some(MetafileFormat::MacPictV2);
            }
            if bytes[base + 10] == 0x11 && bytes[base + 11] == 0x01 {
                return Some(MetafileFormat::MacPictV1);
            }
        }
    }
    None
}

pub fn decode_metafile(bytes: &[u8]) -> Result<MetafilePicture, MetafileError> {
    decode_metafile_with_limits(bytes, &MetafileLimits::default())
}

pub fn decode_metafile_with_limits(
    bytes: &[u8],
    limits: &MetafileLimits,
) -> Result<MetafilePicture, MetafileError> {
    match sniff_metafile_format(bytes) {
        Some(MetafileFormat::Emf) => emf::parse_emf(bytes, limits),
        Some(MetafileFormat::AldusPlaceableWmf | MetafileFormat::StandardWmf) => {
            wmf::parse_wmf(bytes, limits)
        }
        Some(MetafileFormat::MacPictV1 | MetafileFormat::MacPictV2) => {
            pict::parse_pict(bytes, limits)
        }
        Some(MetafileFormat::EmfPlusDual) => emf::parse_emf(bytes, limits),
        None => Err(MetafileError::UnrecognizedFormat),
    }
}

impl MetafilePicture {
    pub fn from_svg_bytes(svg: &[u8]) -> Result<Self, MetafileError> {
        let s = std::str::from_utf8(svg)
            .map_err(|_| MetafileError::MalformedHeader("invalid UTF-8 SVG"))?;
        crate::svg_bridge::parse_svg_to_metafile(s)
    }

    pub fn to_emf_bytes(&self) -> Vec<u8> {
        crate::write_emf::encode_picture_to_emf(self)
    }

    pub fn inspect_raw_records(
        raw: &[u8],
    ) -> Result<Vec<crate::record_catalog::MetafileRecordDiag>, MetafileError> {
        crate::record_catalog::inspect_metafile_records(raw)
    }

    pub fn sample_hatch_pixel(style: u8, x: u32, y: u32) -> bool {
        crate::hatch_rop::sample_gdiplus_hatch(style, x, y)
    }

    /// Emits this `MetafilePicture` as a complete SVG 1.1 XML string.
    pub fn to_svg_string(
        &self,
        opts: crate::svg_emit::SvgEmitOptions,
    ) -> Result<String, MetafileError> {
        crate::svg_emit::emit_picture_to_svg(self, opts)
    }

    /// Renders this `MetafilePicture` using the antialiased supersampled RGBA rasterizer.
    pub fn render_antialiased(
        &self,
        cfg: crate::aa_rasterizer::AaRenderConfig,
        budget: &PixelBudget,
    ) -> Result<DecodedImage, MetafileError> {
        crate::aa_rasterizer::render_picture_antialiased(self, cfg, budget)
    }
}
