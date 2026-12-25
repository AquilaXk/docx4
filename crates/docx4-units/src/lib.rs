// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fixed-point OOXML coordinate primitives, branchless bit-packed property registers,
//! 64-bit Zone-Map + 32-bit inline Bloom filter (`BlockSummaryMask`), Roaring-style
//! sparse 64-bit bitmap chunks (`BitChunk64`), 1D scanline interval algebra (`ScanlineIntervalSet`),
//! Q16 fixed-point 2D affine geometry (`Affine2D`, `AabbTwip`, `DashPatternBits`),
//! field dirty bitmasks (`FieldDirtyMask`), symbol interner, and O(log N) Fenwick index.
//!
//! # Examples
//!
//! ```
//! use docx4_units::{Emu, HalfPt, Twip};
//!
//! assert_eq!(Twip::from_pt_int(12), Twip(240));
//! assert_eq!(Twip(1).to_emu(), Emu(635));
//! assert_eq!(Emu(635).round_to_twip(), Twip(1));
//! assert_eq!(HalfPt(24).to_twip(), Twip(240));
//! ```

#![forbid(unsafe_code)]

pub mod bezier_clip;
pub mod bezier_math;
pub mod exact_units;
#[doc(hidden)]
pub mod fixed24_8;
pub mod matrix3d_proj;
pub mod matrix_decomp;
pub mod measure_parse;
pub mod polygon_ops;
pub mod roaring_spatial;
pub mod spatial_index;

pub use exact_units::{
    Angle60k, ExactOoxmlValue, Percent100k, PhysicalUnit, Rational128, RoundingMode,
};
pub use matrix_decomp::{Affine2F, Projective2F, Qr2x2, Qr3x3, Svd2x2};
pub use polygon_ops::PolyBoolOp;
pub use roaring_spatial::{RTree2D, RoaringBitset};

use std::collections::HashMap;
use std::ops::{Add, AddAssign, Sub, SubAssign};

/// Twip (`dxa`, `ST_TwipsMeasure` / `ST_SignedTwipsMeasure`): 1/20 pt = 1/1440 inch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Twip(pub i32);

/// English Metric Unit (`EMU`): 1/914,400 inch = 1/12,700 pt = 1/635 twip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Emu(pub i64);

/// Half-point (`hps`, `ST_HpsMeasure`): 1/2 pt = 10 twips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct HalfPt(pub i32);

/// Eighth-point (`CT_Border/@w:sz`): 1/8 pt = 2.5 twips = 1,587.5 EMU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct EighthPt(pub i32);

/// 240ths of a single line (`w:spacing/@w:line` when `w:lineRule="auto"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Line240(pub i32);

/// Fiftieths of a percent (`ST_TblWidth` with `w:type="pct"`): 5000 = 100%.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Pct50(pub i32);

impl Twip {
    pub const ZERO: Self = Self(0);
    pub const PER_PT: i32 = 20;
    pub const PER_INCH: i32 = 1440;

    pub const fn from_pt_int(pt: i32) -> Self {
        Self(pt * Self::PER_PT)
    }

    pub const fn to_emu(self) -> Emu {
        Emu((self.0 as i64) * 635)
    }

    pub fn to_px_f64(self, dpi: f64) -> f64 {
        (self.0 as f64) * dpi / (Self::PER_INCH as f64)
    }

    pub fn to_px_i32(self, dpi: u32) -> i32 {
        (((self.0 as i64) * (dpi as i64) + 720) / 1440) as i32
    }

    pub fn from_px_f64(px: f64, dpi: f64) -> Self {
        Self(((px * (Self::PER_INCH as f64)) / dpi).round() as i32)
    }

    /// Snaps vertical line height up to integer multiples of `w:docGrid/@w:linePitch` (ECMA-376 §17.6.5).
    pub fn snap_up_to_grid(self, line_pitch: Twip) -> Twip {
        if line_pitch.0 <= 0 || self.0 <= 0 {
            return self;
        }
        let multiples = (self.0 + line_pitch.0 - 1) / line_pitch.0;
        Twip(multiples * line_pitch.0)
    }

    /// Rounds a tab-leader dot advance to whole 600-DPI device pixels (1 px = 2.4 twips = 1,524 EMU).
    pub fn round_to_600dpi_grid_emu(self) -> Emu {
        const PX_600DPI_EMU: i64 = 914_400 / 600;
        let emu = self.to_emu().0;
        let units = (emu + PX_600DPI_EMU / 2) / PX_600DPI_EMU;
        Emu(units.max(1) * PX_600DPI_EMU)
    }
}

impl Emu {
    pub const ZERO: Self = Self(0);
    pub const PER_TWIP: i64 = 635;
    pub const PER_PT: i64 = 12_700;
    pub const PER_INCH: i64 = 914_400;

    /// ECMA-376 layout truncates inline picture heights to whole twips, discarding sub-twip EMU remainders.
    pub const fn truncate_to_twip(self) -> Twip {
        Twip((self.0 / Self::PER_TWIP) as i32)
    }

    pub const fn round_to_twip(self) -> Twip {
        let half = if self.0 >= 0 { 317 } else { -317 };
        Twip(((self.0 + half) / Self::PER_TWIP) as i32)
    }
}

impl HalfPt {
    pub const fn to_twip(self) -> Twip {
        Twip(self.0 * 10)
    }

    pub const fn to_emu(self) -> Emu {
        Emu((self.0 as i64) * 6_350)
    }

    pub fn scaled_script_size(self) -> Self {
        let scaled = ((self.0 as f64) * 0.65).round() as i32;
        Self(scaled.max(1))
    }

    pub fn scaled_small_caps_size(self) -> Self {
        let scaled = ((self.0 as f64) * 0.80).round() as i32;
        Self(scaled.max(1))
    }
}

impl EighthPt {
    pub fn to_twip_ceil(self) -> Twip {
        if self.0 <= 0 {
            Twip(0)
        } else {
            Twip(((self.0 * 5) + 1) / 2)
        }
    }
}

impl Pct50 {
    pub const HUNDRED_PERCENT: Self = Self(5000);

    pub fn apply_to(self, basis: Twip) -> Twip {
        Twip((((basis.0 as i64) * (self.0 as i64)) / 5000) as i32)
    }
}

pub fn doc_grid_char_pitch_twip(normal_font_hps: HalfPt, char_space_4096: i32) -> Twip {
    let base_twip = normal_font_hps.to_twip().0 as i64;
    let delta_twip = ((char_space_4096 as i64) * 20) / 4096;
    Twip((base_twip + delta_twip).max(1) as i32)
}

impl Add for Twip {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}
impl AddAssign for Twip {
    fn add_assign(&mut self, rhs: Self) {
        self.0 += rhs.0;
    }
}
impl Sub for Twip {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}
impl SubAssign for Twip {
    fn sub_assign(&mut self, rhs: Self) {
        self.0 -= rhs.0;
    }
}

/// 2D integer Twip coordinate used across DrawingML vector tessellation and OMML math boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PointTwip {
    pub x: Twip,
    pub y: Twip,
}

impl PointTwip {
    #[inline]
    pub const fn new(x: i32, y: i32) -> Self {
        Self {
            x: Twip(x),
            y: Twip(y),
        }
    }

    #[inline]
    pub const fn translate(self, dx: Twip, dy: Twip) -> Self {
        Self {
            x: Twip(self.x.0 + dx.0),
            y: Twip(self.y.0 + dy.0),
        }
    }
}

/// Axis-aligned bounding box in Twips with single-register 8x8 (`u64`) spatial occupancy bitmask support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AabbTwip {
    pub min_x: Twip,
    pub min_y: Twip,
    pub max_x: Twip,
    pub max_y: Twip,
}

impl AabbTwip {
    pub const EMPTY: Self = Self {
        min_x: Twip(i32::MAX),
        min_y: Twip(i32::MAX),
        max_x: Twip(i32::MIN),
        max_y: Twip(i32::MIN),
    };

    #[inline]
    pub const fn from_xywh(x: Twip, y: Twip, w: Twip, h: Twip) -> Self {
        Self {
            min_x: x,
            min_y: y,
            max_x: Twip(x.0 + w.0),
            max_y: Twip(y.0 + h.0),
        }
    }

    pub fn from_points(pts: &[PointTwip]) -> Self {
        let mut b = Self::EMPTY;
        for p in pts {
            b.expand_point(*p);
        }
        b
    }

    #[inline]
    pub fn expand_point(&mut self, p: PointTwip) {
        if p.x.0 < self.min_x.0 {
            self.min_x = p.x;
        }
        if p.y.0 < self.min_y.0 {
            self.min_y = p.y;
        }
        if p.x.0 > self.max_x.0 {
            self.max_x = p.x;
        }
        if p.y.0 > self.max_y.0 {
            self.max_y = p.y;
        }
    }

    #[inline]
    pub const fn inflate(self, pad: Twip) -> Self {
        if self.min_x.0 > self.max_x.0 {
            return self;
        }
        Self {
            min_x: Twip(self.min_x.0 - pad.0),
            min_y: Twip(self.min_y.0 - pad.0),
            max_x: Twip(self.max_x.0 + pad.0),
            max_y: Twip(self.max_y.0 + pad.0),
        }
    }

    #[inline]
    pub const fn translate(self, dx: Twip, dy: Twip) -> Self {
        if self.min_x.0 > self.max_x.0 {
            return self;
        }
        Self {
            min_x: Twip(self.min_x.0 + dx.0),
            min_y: Twip(self.min_y.0 + dy.0),
            max_x: Twip(self.max_x.0 + dx.0),
            max_y: Twip(self.max_y.0 + dy.0),
        }
    }

    #[inline]
    pub const fn width(self) -> Twip {
        if self.max_x.0 >= self.min_x.0 {
            Twip(self.max_x.0 - self.min_x.0)
        } else {
            Twip::ZERO
        }
    }

    #[inline]
    pub const fn height(self) -> Twip {
        if self.max_y.0 >= self.min_y.0 {
            Twip(self.max_y.0 - self.min_y.0)
        } else {
            Twip::ZERO
        }
    }

    #[inline]
    pub const fn area_i64(self) -> i64 {
        (self.width().0 as i64) * (self.height().0 as i64)
    }

    #[inline]
    pub const fn contains(self, pt: PointTwip) -> bool {
        pt.x.0 >= self.min_x.0
            && pt.x.0 <= self.max_x.0
            && pt.y.0 >= self.min_y.0
            && pt.y.0 <= self.max_y.0
    }

    /// Packs this AABB's footprint within `domain` into an 8x8 `u64` occupancy bitboard (`bit = row * 8 + col`).
    pub fn occupancy_mask_8x8(self, domain: AabbTwip) -> u64 {
        let dw = (domain.max_x.0 - domain.min_x.0).max(1) as i64;
        let dh = (domain.max_y.0 - domain.min_y.0).max(1) as i64;
        if self.max_x.0 < domain.min_x.0
            || self.min_x.0 > domain.max_x.0
            || self.max_y.0 < domain.min_y.0
            || self.min_y.0 > domain.max_y.0
        {
            return 0;
        }
        let cx0 = ((((self.min_x.0 - domain.min_x.0) as i64) * 8) / dw).clamp(0, 7) as u32;
        let cx1 = ((((self.max_x.0 - domain.min_x.0) as i64) * 8) / dw).clamp(cx0 as i64, 7) as u32;
        let cy0 = ((((self.min_y.0 - domain.min_y.0) as i64) * 8) / dh).clamp(0, 7) as u32;
        let cy1 = ((((self.max_y.0 - domain.min_y.0) as i64) * 8) / dh).clamp(cy0 as i64, 7) as u32;

        let row_bits = (((1u16 << (cx1 - cx0 + 1)) - 1) << cx0) as u64;
        let mut mask = 0u64;
        for r in cy0..=cy1 {
            mask |= row_bits << (r * 8);
        }
        mask
    }

    #[inline]
    pub fn point_bit_8x8(pt: PointTwip, domain: AabbTwip) -> u64 {
        if !domain.contains(pt) {
            return 0;
        }
        let dw = (domain.max_x.0 - domain.min_x.0).max(1) as i64;
        let dh = (domain.max_y.0 - domain.min_y.0).max(1) as i64;
        let cx = ((((pt.x.0 - domain.min_x.0) as i64) * 8) / dw).clamp(0, 7) as u32;
        let cy = ((((pt.y.0 - domain.min_y.0) as i64) * 8) / dh).clamp(0, 7) as u32;
        1u64 << (cy * 8 + cx)
    }
}

/// Compile-time 91-entry Q15 (`32768 = 1.0`) quadrant sine table (`0..=90` degrees) for deterministic
/// integer rotation of DrawingML `a:xfrm/@rot` (1/60,000th degree units).
const SIN_Q15_QUADRANT: [i32; 91] = [
    0, 572, 1144, 1715, 2286, 2856, 3425, 3993, 4560, 5126, 5690, 6252, 6813, 7371, 7927, 8481,
    9032, 9580, 10126, 10668, 11207, 11743, 12275, 12803, 13328, 13848, 14365, 14876, 15384, 15886,
    16384, 16877, 17364, 17847, 18324, 18795, 19261, 19720, 20174, 20622, 21063, 21498, 21926,
    22348, 22763, 23170, 23571, 23965, 24351, 24730, 25102, 25466, 25822, 26170, 26510, 26842,
    27166, 27482, 27789, 28088, 28378, 28660, 28932, 29197, 29452, 29698, 29935, 30163, 30382,
    30592, 30792, 30983, 31164, 31336, 31499, 31651, 31795, 31928, 32052, 32166, 32270, 32365,
    32449, 32524, 32588, 32643, 32688, 32723, 32748, 32763, 32768,
];

/// Evaluates `(sin_q16, cos_q16)` (`65536 = 1.0`) from an OOXML angle in 60,000ths of a degree (`0..21_600_000`).
pub fn sin_cos_ooxml_60k_q16(angle_60k: i64) -> (i64, i64) {
    const FULL_CIRCLE: i64 = 360 * 60_000;
    let norm = ((angle_60k % FULL_CIRCLE) + FULL_CIRCLE) % FULL_CIRCLE;
    let sin_q16 = sin_ooxml_norm_q16(norm);
    let cos_norm = (norm + 90 * 60_000) % FULL_CIRCLE;
    let cos_q16 = sin_ooxml_norm_q16(cos_norm);
    (sin_q16, cos_q16)
}

fn sin_ooxml_norm_q16(norm_60k: i64) -> i64 {
    let quadrant = norm_60k / (90 * 60_000);
    let rem = norm_60k % (90 * 60_000);
    let (q_angle, sign) = match quadrant {
        0 => (rem, 1i64),
        1 => (90 * 60_000 - rem, 1i64),
        2 => (rem, -1i64),
        _ => (90 * 60_000 - rem, -1i64),
    };
    let deg = (q_angle / 60_000) as usize;
    let frac = q_angle % 60_000;
    let s0 = SIN_Q15_QUADRANT[deg.min(90)] as i64;
    let s1 = SIN_Q15_QUADRANT[(deg + 1).min(90)] as i64;
    let interp_q15 = s0 + ((s1 - s0) * frac) / 60_000;
    sign * (interp_q15 << 1)
}

/// Q16 fixed-point (`65536 = 1.0`) 2D affine transformation matrix `[m00 m01 tx; m10 m11 ty]`
/// resolving nested DrawingML `wpg:wgp` (`off`/`ext` <- `chOff`/`chExt`), `rot`, `flipH`, and `flipV`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Affine2D {
    pub m00_q16: i64,
    pub m01_q16: i64,
    pub m10_q16: i64,
    pub m11_q16: i64,
    pub tx_twip: i64,
    pub ty_twip: i64,
}

impl Default for Affine2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine2D {
    pub const ONE_Q16: i64 = 65_536;
    pub const IDENTITY: Self = Self {
        m00_q16: Self::ONE_Q16,
        m01_q16: 0,
        m10_q16: 0,
        m11_q16: Self::ONE_Q16,
        tx_twip: 0,
        ty_twip: 0,
    };

    #[inline]
    pub const fn translate(dx: Twip, dy: Twip) -> Self {
        Self {
            tx_twip: dx.0 as i64,
            ty_twip: dy.0 as i64,
            ..Self::IDENTITY
        }
    }

    /// Builds ECMA-376 §20.1.7.5 group coordinate mapping from child space `(ch_off, ch_ext)` into parent `(off, ext)`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_group_box(
        off_x: Twip,
        off_y: Twip,
        ext_w: Twip,
        ext_h: Twip,
        ch_off_x: Twip,
        ch_off_y: Twip,
        ch_ext_w: Twip,
        ch_ext_h: Twip,
        rot_60k: i64,
        flip_h: bool,
        flip_v: bool,
    ) -> Self {
        let sx_q16 = ((ext_w.0.max(1) as i64) << 16) / (ch_ext_w.0.max(1) as i64);
        let sy_q16 = ((ext_h.0.max(1) as i64) << 16) / (ch_ext_h.0.max(1) as i64);
        let tx = (off_x.0 as i64) - (((ch_off_x.0 as i64) * sx_q16 + 32_768) >> 16);
        let ty = (off_y.0 as i64) - (((ch_off_y.0 as i64) * sy_q16 + 32_768) >> 16);
        let base = Self {
            m00_q16: sx_q16,
            m01_q16: 0,
            m10_q16: 0,
            m11_q16: sy_q16,
            tx_twip: tx,
            ty_twip: ty,
        };
        if rot_60k == 0 && !flip_h && !flip_v {
            return base;
        }
        let cx = Twip(off_x.0 + ext_w.0 / 2);
        let cy = Twip(off_y.0 + ext_h.0 / 2);
        Self::around_center(cx, cy, rot_60k, flip_h, flip_v).compose(base)
    }

    /// Builds rotation (`rot_60k`) and axis flip (`flip_h`, `flip_v`) around `(center_x, center_y)`.
    pub fn around_center(
        center_x: Twip,
        center_y: Twip,
        rot_60k: i64,
        flip_h: bool,
        flip_v: bool,
    ) -> Self {
        let fx: i64 = if flip_h { -1 } else { 1 };
        let fy: i64 = if flip_v { -1 } else { 1 };
        let (sin_q16, cos_q16) = sin_cos_ooxml_60k_q16(rot_60k);
        let m00 = cos_q16 * fx;
        let m01 = -sin_q16 * fy;
        let m10 = sin_q16 * fx;
        let m11 = cos_q16 * fy;
        let cx = center_x.0 as i64;
        let cy = center_y.0 as i64;
        let tx = cx - ((m00 * cx + m01 * cy + 32_768) >> 16);
        let ty = cy - ((m10 * cx + m11 * cy + 32_768) >> 16);
        Self {
            m00_q16: m00,
            m01_q16: m01,
            m10_q16: m10,
            m11_q16: m11,
            tx_twip: tx,
            ty_twip: ty,
        }
    }

    /// Matrix multiplication `self * child` (applies `child` first, then `self`).
    #[inline]
    pub const fn compose(self, child: Self) -> Self {
        let m00 = (self.m00_q16 * child.m00_q16 + self.m01_q16 * child.m10_q16 + 32_768) >> 16;
        let m01 = (self.m00_q16 * child.m01_q16 + self.m01_q16 * child.m11_q16 + 32_768) >> 16;
        let m10 = (self.m10_q16 * child.m00_q16 + self.m11_q16 * child.m10_q16 + 32_768) >> 16;
        let m11 = (self.m10_q16 * child.m01_q16 + self.m11_q16 * child.m11_q16 + 32_768) >> 16;
        let tx = self.tx_twip
            + ((self.m00_q16 * child.tx_twip + self.m01_q16 * child.ty_twip + 32_768) >> 16);
        let ty = self.ty_twip
            + ((self.m10_q16 * child.tx_twip + self.m11_q16 * child.ty_twip + 32_768) >> 16);
        Self {
            m00_q16: m00,
            m01_q16: m01,
            m10_q16: m10,
            m11_q16: m11,
            tx_twip: tx,
            ty_twip: ty,
        }
    }

    #[inline]
    pub const fn apply(self, pt: PointTwip) -> PointTwip {
        let px = pt.x.0 as i64;
        let py = pt.y.0 as i64;
        let nx = self.tx_twip + ((self.m00_q16 * px + self.m01_q16 * py + 32_768) >> 16);
        let ny = self.ty_twip + ((self.m10_q16 * px + self.m11_q16 * py + 32_768) >> 16);
        PointTwip {
            x: Twip(nx as i32),
            y: Twip(ny as i32),
        }
    }
}

/// Bit-packed 16-slot circular stroke dash register (`0xFFFF` = solid) evaluated with a single shift+mask per pixel step.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DashPatternBits(pub u16);

impl Default for DashPatternBits {
    fn default() -> Self {
        Self::SOLID
    }
}

impl DashPatternBits {
    pub const SOLID: Self = Self(0xFFFF);
    pub const DASH: Self = Self(0x00FF);
    pub const SYS_DASH: Self = Self(0x3333);
    pub const DOT: Self = Self(0x5555);
    pub const DASH_DOT: Self = Self(0x183F);
    pub const LG_DASH: Self = Self(0x0FFF);
    pub const LG_DASH_DOT: Self = Self(0x30FF);

    pub fn from_ooxml_prst(val: &str) -> Self {
        match val {
            "dash" => Self::DASH,
            "sysDash" => Self::SYS_DASH,
            "dot" | "sysDot" => Self::DOT,
            "dashDot" | "sysDashDot" => Self::DASH_DOT,
            "lgDash" => Self::LG_DASH,
            "lgDashDot" | "lgDashDotDot" | "sysDashDotDot" => Self::LG_DASH_DOT,
            _ => Self::SOLID,
        }
    }

    #[inline]
    pub const fn is_solid(self) -> bool {
        self.0 == 0xFFFF
    }

    #[inline]
    pub const fn bit_at_step(self, step: u32, period_px: u32) -> bool {
        let p = if period_px == 0 { 16 } else { period_px };
        let slot = (((step % p) * 16) / p) & 15;
        ((self.0 >> slot) & 1) != 0
    }
}

/// Bit-packed 16-slot tri-state register for ECMA-376 §17.7.3 toggle properties.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ToggleBitset16(pub u32);

impl ToggleBitset16 {
    pub const BOLD: u16 = 1 << 0;
    pub const BOLD_CS: u16 = 1 << 1;
    pub const ITALIC: u16 = 1 << 2;
    pub const ITALIC_CS: u16 = 1 << 3;
    pub const CAPS: u16 = 1 << 4;
    pub const SMALL_CAPS: u16 = 1 << 5;
    pub const STRIKE: u16 = 1 << 6;
    pub const DSTRIKE: u16 = 1 << 7;
    pub const OUTLINE: u16 = 1 << 8;
    pub const SHADOW: u16 = 1 << 9;
    pub const EMBOSS: u16 = 1 << 10;
    pub const IMPRINT: u16 = 1 << 11;
    pub const NO_PROOF: u16 = 1 << 12;
    pub const SNAP_TO_GRID: u16 = 1 << 13;
    pub const VANISH: u16 = 1 << 14;
    pub const WEB_HIDDEN: u16 = 1 << 15;

    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    #[inline]
    pub const fn from_parts(present: u16, values: u16) -> Self {
        Self(((present as u32) << 16) | ((values & present) as u32))
    }

    #[inline]
    pub const fn present(self) -> u16 {
        (self.0 >> 16) as u16
    }

    #[inline]
    pub const fn values(self) -> u16 {
        (self.0 & 0xFFFF) as u16
    }

    #[inline]
    pub fn set(&mut self, bit: u16, val: Option<bool>) {
        let mut p = self.present();
        let mut v = self.values();
        match val {
            None => {
                p &= !bit;
                v &= !bit;
            }
            Some(true) => {
                p |= bit;
                v |= bit;
            }
            Some(false) => {
                p |= bit;
                v &= !bit;
            }
        }
        *self = Self::from_parts(p, v);
    }

    #[inline]
    pub const fn get(self, bit: u16) -> Option<bool> {
        if (self.present() & bit) == 0 {
            None
        } else {
            Some((self.values() & bit) != 0)
        }
    }

    #[inline]
    pub const fn override_with(self, child: Self) -> Self {
        let cp = child.present();
        let new_p = self.present() | cp;
        let new_v = (self.values() & !cp) | (child.values() & cp);
        Self::from_parts(new_p, new_v)
    }

    #[inline]
    pub const fn resolve_ecma376_xor(
        doc_defaults: Self,
        table_style: Self,
        para_style: Self,
        char_style: Self,
        direct: Self,
    ) -> u16 {
        let style_xor = doc_defaults.values()
            ^ table_style.values()
            ^ para_style.values()
            ^ char_style.values();
        let dp = direct.present();
        (style_xor & !dp) | (direct.values() & dp)
    }
}

/// 64-bit Block Zone-Map & Inline Bloom Filter for `O(1)` Query Optimizer predicate pushdown.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BlockSummaryMask(pub u64);

impl BlockSummaryMask {
    pub const HAS_INS: u32 = 1 << 0;
    pub const HAS_DEL: u32 = 1 << 1;
    pub const HAS_MOVE: u32 = 1 << 2;
    pub const HAS_COMMENT: u32 = 1 << 3;
    pub const HAS_BOOKMARK: u32 = 1 << 4;
    pub const HAS_FIELD: u32 = 1 << 5;
    pub const HAS_FOOTNOTE_REF: u32 = 1 << 6;
    pub const HAS_ENDNOTE_REF: u32 = 1 << 7;
    pub const HAS_DRAWING: u32 = 1 << 8;
    pub const HAS_TABLE: u32 = 1 << 9;
    pub const HAS_PAGE_BREAK: u32 = 1 << 10;
    pub const HAS_KEEP_NEXT: u32 = 1 << 11;
    pub const HAS_KEEP_LINES: u32 = 1 << 12;
    pub const HAS_SECT_BREAK: u32 = 1 << 13;
    pub const HAS_HYPERLINK: u32 = 1 << 14;
    pub const HAS_HANGUL: u32 = 1 << 15;
    pub const HAS_CUSTOM_STYLE: u32 = 1 << 16;
    pub const IS_DIRTY: u32 = 1 << 17;
    pub const HAS_NUMBERING: u32 = 1 << 18;
    pub const HAS_MULTI_COLUMN: u32 = 1 << 19;
    pub const HAS_FLOATING_ANCHOR: u32 = 1 << 20;
    pub const HAS_VMERGE: u32 = 1 << 21;
    pub const HAS_OUTLINE_HEADING: u32 = 1 << 22;
    pub const HAS_OMATH: u32 = 1 << 23;
    pub const HAS_OMATH_PARA: u32 = 1 << 24;
    pub const HAS_TEXTBOX: u32 = 1 << 25;
    pub const HAS_GROUP_SHAPE: u32 = 1 << 26;
    pub const HAS_VECTOR_ARROW: u32 = 1 << 27;
    pub const HAS_CUSTOM_GEOM: u32 = 1 << 28;
    pub const HAS_CHART: u32 = 1 << 29;
    pub const HAS_SMARTART: u32 = 1 << 30;
    pub const NUM_INDEXED_FLAGS: usize = 31;

    #[inline]
    pub const fn new() -> Self {
        Self(0)
    }

    #[inline]
    pub fn insert_flag(&mut self, flag: u32) {
        self.0 |= flag as u64;
    }

    #[inline]
    pub const fn flags(self) -> u32 {
        (self.0 & 0xFFFF_FFFF) as u32
    }

    #[inline]
    pub const fn bloom_bits(self) -> u32 {
        (self.0 >> 32) as u32
    }

    #[inline]
    pub fn insert_bloom_token(&mut self, token: &str) {
        if token.is_empty() {
            return;
        }
        let sig = Self::bloom_signature_for_token(token);
        self.0 |= (sig as u64) << 32;
    }

    /// Hashes every indexable word and math token in `text` into the 32-bit Bloom filter
    /// using the exact delimiter boundary rule of `docx4-query` with zero heap allocation.
    pub fn insert_bloom_text(&mut self, text: &str) {
        let mut start: Option<usize> = None;
        for (i, ch) in text.char_indices() {
            let is_tok = ch.is_alphanumeric()
                || ('\u{AC00}'..='\u{D7AF}').contains(&ch)
                || ('\u{0391}'..='\u{03C9}').contains(&ch)
                || matches!(ch, '∑' | '∫' | '∏' | '√');
            if is_tok {
                if start.is_none() {
                    start = Some(i);
                }
            } else if let Some(s) = start.take() {
                self.insert_bloom_token(&text[s..i]);
            }
        }
        if let Some(s) = start {
            self.insert_bloom_token(&text[s..]);
        }
    }

    #[inline]
    pub fn bloom_signature_for_token(token: &str) -> u32 {
        let mut h: u32 = 0x811C_9DC5;
        for &b in token.as_bytes() {
            let folded = b.to_ascii_lowercase();
            h ^= folded as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        let mut h2 = h;
        h2 ^= h2 >> 16;
        h2 = h2.wrapping_mul(0x85EB_CA6B);
        h2 ^= h2 >> 13;
        let bit1 = 1u32 << (h & 31);
        let bit2 = 1u32 << (h2 & 31);
        bit1 | bit2
    }

    #[inline]
    pub const fn may_match(self, required_flags: u32, required_bloom_sig: u32) -> bool {
        let required64 = ((required_bloom_sig as u64) << 32) | (required_flags as u64);
        (self.0 & required64) == required64
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Bit-packed field dependency register controlling 2-pass layout convergence in `O(1)`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FieldDirtyMask(pub u32);

impl FieldDirtyMask {
    pub const NONE: u32 = 0;
    pub const DIRTY_PAGE: u32 = 1 << 0;
    pub const DIRTY_NUMPAGES: u32 = 1 << 1;
    pub const DIRTY_SECTIONPAGES: u32 = 1 << 2;
    pub const DIRTY_PAGEREF: u32 = 1 << 3;
    pub const DIRTY_REF: u32 = 1 << 4;
    pub const DIRTY_TOC: u32 = 1 << 5;
    pub const DIRTY_SEQ: u32 = 1 << 6;
    pub const DIRTY_DATE: u32 = 1 << 7;
    pub const DIRTY_DOCPROP: u32 = 1 << 8;

    pub const PAGE_LAYOUT_DEPENDENT: u32 =
        Self::DIRTY_NUMPAGES | Self::DIRTY_SECTIONPAGES | Self::DIRTY_PAGEREF | Self::DIRTY_TOC;

    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    #[inline]
    pub fn insert(&mut self, bits: u32) {
        self.0 |= bits;
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `true` only when a second pagination pass is needed to resolve forward page counts/refs.
    #[inline]
    pub const fn requires_second_layout_pass(self) -> bool {
        (self.0 & Self::PAGE_LAYOUT_DEPENDENT) != 0
    }
}

/// Roaring-style sparse 64-bit block bitmap (`[(chunk_id, u64_bits)]`) for hardware-popcnt
/// inverted index joins (`AND`, `OR`, `AND_NOT`) and `tzcnt` bit iteration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BitChunk64 {
    chunks: Vec<(u32, u64)>,
}

impl BitChunk64 {
    #[inline]
    pub fn new() -> Self {
        Self { chunks: Vec::new() }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    #[inline]
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    pub fn insert(&mut self, index: u32) {
        let cid = index >> 6;
        let bit = 1u64 << (index & 63);
        if let Some(last) = self.chunks.last_mut() {
            if last.0 == cid {
                last.1 |= bit;
                return;
            }
            if last.0 < cid {
                self.chunks.push((cid, bit));
                return;
            }
        }
        match self.chunks.binary_search_by_key(&cid, |&(c, _)| c) {
            Ok(pos) => self.chunks[pos].1 |= bit,
            Err(pos) => self.chunks.insert(pos, (cid, bit)),
        }
    }

    #[inline]
    pub fn contains(&self, index: u32) -> bool {
        let cid = index >> 6;
        let bit = 1u64 << (index & 63);
        match self.chunks.binary_search_by_key(&cid, |&(c, _)| c) {
            Ok(pos) => (self.chunks[pos].1 & bit) != 0,
            Err(_) => false,
        }
    }

    /// Exact cardinality computed via hardware `POPCNT` (`u64::count_ones`).
    #[inline]
    pub fn cardinality(&self) -> u32 {
        self.chunks.iter().map(|&(_, w)| w.count_ones()).sum()
    }

    /// Two-pointer sorted chunk `AND` intersection skipping disjoint 64-block ranges in 1 branch.
    pub fn intersect_and(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.chunks.len().min(other.chunks.len()));
        let mut i = 0usize;
        let mut j = 0usize;
        while i < self.chunks.len() && j < other.chunks.len() {
            let (ca, wa) = self.chunks[i];
            let (cb, wb) = other.chunks[j];
            if ca == cb {
                let w = wa & wb;
                if w != 0 {
                    out.push((ca, w));
                }
                i += 1;
                j += 1;
            } else if ca < cb {
                i += 1;
            } else {
                j += 1;
            }
        }
        Self { chunks: out }
    }

    pub fn union_or(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.chunks.len() + other.chunks.len());
        let mut i = 0usize;
        let mut j = 0usize;
        while i < self.chunks.len() && j < other.chunks.len() {
            let (ca, wa) = self.chunks[i];
            let (cb, wb) = other.chunks[j];
            if ca == cb {
                out.push((ca, wa | wb));
                i += 1;
                j += 1;
            } else if ca < cb {
                out.push((ca, wa));
                i += 1;
            } else {
                out.push((cb, wb));
                j += 1;
            }
        }
        if i < self.chunks.len() {
            out.extend_from_slice(&self.chunks[i..]);
        }
        if j < other.chunks.len() {
            out.extend_from_slice(&other.chunks[j..]);
        }
        Self { chunks: out }
    }

    pub fn and_not(&self, excluded: &Self) -> Self {
        let mut out = Vec::with_capacity(self.chunks.len());
        let mut i = 0usize;
        let mut j = 0usize;
        while i < self.chunks.len() {
            let (ca, wa) = self.chunks[i];
            while j < excluded.chunks.len() && excluded.chunks[j].0 < ca {
                j += 1;
            }
            if j < excluded.chunks.len() && excluded.chunks[j].0 == ca {
                let w = wa & !excluded.chunks[j].1;
                if w != 0 {
                    out.push((ca, w));
                }
            } else {
                out.push((ca, wa));
            }
            i += 1;
        }
        Self { chunks: out }
    }

    /// Collects matching block indices using `TZCNT` (`trailing_zeros`) bit-clearing (`w &= w - 1`).
    pub fn to_vec(&self) -> Vec<u32> {
        let mut res = Vec::with_capacity(self.cardinality() as usize);
        for &(cid, mut w) in &self.chunks {
            let base = cid << 6;
            while w != 0 {
                let tz = w.trailing_zeros();
                res.push(base + tz);
                w &= w - 1;
            }
        }
        res
    }
}

/// 1D scanline interval subtractor computing available horizontal `[left, right)` Twip spans
/// after carving out floating `wp:anchor` wrap-exclusion rectangles (`wrapSquare` / `wrapTight` / `wrapTopAndBottom`).
#[derive(Debug, Clone)]
pub struct ScanlineIntervalSet {
    spans: Vec<(Twip, Twip)>,
}

impl ScanlineIntervalSet {
    pub fn single(left: Twip, right: Twip) -> Self {
        if right.0 <= left.0 {
            Self { spans: Vec::new() }
        } else {
            Self {
                spans: vec![(left, right)],
            }
        }
    }

    /// Subtracts `[cut_left, cut_right)` from all surviving intervals on the current scanline band.
    pub fn subtract(&mut self, cut_left: Twip, cut_right: Twip) {
        if cut_right.0 <= cut_left.0 || self.spans.is_empty() {
            return;
        }
        let mut next = Vec::with_capacity(self.spans.len() + 1);
        for &(l, r) in &self.spans {
            if cut_right.0 <= l.0 || cut_left.0 >= r.0 {
                next.push((l, r));
            } else {
                if cut_left.0 > l.0 {
                    next.push((l, cut_left));
                }
                if cut_right.0 < r.0 {
                    next.push((cut_right, r));
                }
            }
        }
        self.spans = next;
    }

    pub fn spans(&self) -> &[(Twip, Twip)] {
        &self.spans
    }

    /// Picks the widest surviving horizontal span of at least `min_width`, or `None` if blocked
    /// (e.g. `wrapTopAndBottom` or narrow gutter requiring Y-advance past the anchor bottom).
    pub fn widest_at_least(&self, min_width: Twip) -> Option<(Twip, Twip)> {
        self.spans
            .iter()
            .copied()
            .filter(|&(l, r)| (r.0 - l.0) >= min_width.0)
            .max_by_key(|&(l, r)| r.0 - l.0)
    }
}

/// Compact `u32` symbol interning pool eliminating repeated heap string comparisons in hot loops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SymbolId(pub u32);

#[derive(Debug, Clone, Default)]
pub struct SymbolInterner {
    to_id: HashMap<String, SymbolId>,
    from_id: Vec<String>,
}

impl SymbolInterner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn intern(&mut self, s: &str) -> SymbolId {
        if let Some(&id) = self.to_id.get(s) {
            return id;
        }
        let id = SymbolId(self.from_id.len() as u32);
        let owned = s.to_string();
        self.from_id.push(owned.clone());
        self.to_id.insert(owned, id);
        id
    }

    pub fn lookup(&self, s: &str) -> Option<SymbolId> {
        self.to_id.get(s).copied()
    }

    pub fn resolve(&self, id: SymbolId) -> &str {
        &self.from_id[id.0 as usize]
    }
}

/// `O(log N)` Fenwick Tree (Binary Indexed Tree) for incremental page vertical offsets and block byte offsets.
#[derive(Debug, Clone, Default)]
pub struct FenwickIndex {
    tree: Vec<i64>,
    values: Vec<i64>,
}

impl FenwickIndex {
    pub fn from_slice(initial: &[i64]) -> Self {
        let n = initial.len();
        let mut tree = vec![0i64; n + 1];
        for (i, &val) in initial.iter().enumerate() {
            let idx1 = i + 1;
            tree[idx1] += val;
            let parent = idx1 + (idx1 & idx1.wrapping_neg());
            if parent <= n {
                tree[parent] += tree[idx1];
            }
        }
        Self {
            tree,
            values: initial.to_vec(),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn set(&mut self, index: usize, new_value: i64) {
        let delta = new_value - self.values[index];
        if delta == 0 {
            return;
        }
        self.values[index] = new_value;
        let n = self.values.len();
        let mut i = index + 1;
        while i <= n {
            self.tree[i] += delta;
            i += i & i.wrapping_neg();
        }
    }

    pub fn prefix_sum(&self, end_exclusive: usize) -> i64 {
        let mut sum = 0i64;
        let mut i = end_exclusive.min(self.values.len());
        while i > 0 {
            sum += self.tree[i];
            i &= i - 1;
        }
        sum
    }

    pub fn find_bucket(&self, target: i64) -> (usize, i64) {
        let n = self.values.len();
        if n == 0 || target <= 0 {
            return (0, 0);
        }
        let highest_bit = 1usize << (usize::BITS - 1 - n.leading_zeros());
        let mut pos = 0usize;
        let mut acc = 0i64;
        let mut step = highest_bit;
        while step > 0 {
            let next = pos + step;
            if next <= n && acc + self.tree[next] <= target {
                pos = next;
                acc += self.tree[next];
            }
            step >>= 1;
        }
        if pos >= n {
            let last = n - 1;
            (last, acc - self.values[last])
        } else {
            (pos, acc)
        }
    }
}

impl AabbTwip {
    pub fn clip_polygon(
        &self,
        poly: &[crate::bezier_clip::Point2F],
    ) -> Vec<crate::bezier_clip::Point2F> {
        crate::bezier_clip::clip_polygon_to_aabb(poly, *self)
    }

    pub fn intersects_box(&self, other: AabbTwip) -> bool {
        crate::spatial_index::aabb_intersects(*self, other)
    }
}

impl Twip {
    pub fn parse_css_or_ooxml(raw: &str) -> Option<Self> {
        crate::measure_parse::parse_universal_length_to_twip(raw, true, Twip(220))
    }
}

impl PointTwip {
    pub fn to_fixed24_8(self) -> (crate::fixed24_8::F24Dot8, crate::fixed24_8::F24Dot8) {
        (
            crate::fixed24_8::F24Dot8::from_int(self.x.0),
            crate::fixed24_8::F24Dot8::from_int(self.y.0),
        )
    }

    pub fn project_isometric(self, z_twip: i32) -> crate::bezier_clip::Point2F {
        let rig = crate::matrix3d_proj::CameraRig3D::from_ooxml_preset("isometricTopUp");
        let v = crate::matrix3d_proj::Vec3F::new(self.x.0 as f64, self.y.0 as f64, z_twip as f64);
        rig.project_to_viewport(v, crate::bezier_clip::Point2F::ZERO, 1.0, 10_000.0)
            .0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_conversions_and_word_truncation_match_spec() {
        assert_eq!(Twip::from_pt_int(12), Twip(240));
        assert_eq!(Twip(1440).to_emu(), Emu(914_400));
        assert_eq!(HalfPt(22).to_twip(), Twip(220));
        assert_eq!(Emu(2_661_310).truncate_to_twip(), Twip(4191));
        assert_eq!(Twip(250).snap_up_to_grid(Twip(360)), Twip(360));
        assert_eq!(Twip(361).snap_up_to_grid(Twip(360)), Twip(720));
        assert_eq!(HalfPt(20).scaled_script_size(), HalfPt(13));
        assert_eq!(HalfPt(20).scaled_small_caps_size(), HalfPt(16));
    }

    #[test]
    fn q16_affine_group_transform_and_8x8_bitboard_occupancy_work() {
        let grp = Affine2D::from_group_box(
            Twip(1000),
            Twip(500),
            Twip(4000),
            Twip(2000),
            Twip(0),
            Twip(0),
            Twip(2000),
            Twip(1000),
            0,
            false,
            false,
        );
        let mapped = grp.apply(PointTwip::new(500, 250));
        assert_eq!(mapped, PointTwip::new(2000, 1000));

        let rot90 = Affine2D::around_center(Twip(100), Twip(100), 90 * 60_000, false, false);
        let p_rot = rot90.apply(PointTwip::new(200, 100));
        assert!((p_rot.x.0 - 100).abs() <= 1);
        assert!((p_rot.y.0 - 200).abs() <= 1);

        let domain = AabbTwip::from_xywh(Twip(0), Twip(0), Twip(800), Twip(800));
        let sub = AabbTwip::from_xywh(Twip(120), Twip(220), Twip(150), Twip(150));
        let mask = sub.occupancy_mask_8x8(domain);
        let probe_in = AabbTwip::point_bit_8x8(PointTwip::new(180, 280), domain);
        let probe_out = AabbTwip::point_bit_8x8(PointTwip::new(720, 720), domain);
        assert_ne!(mask & probe_in, 0);
        assert_eq!(mask & probe_out, 0);
    }

    #[test]
    fn toggle_bitset16_branchless_xor_and_direct_override() {
        let mut p = ToggleBitset16::empty();
        p.set(ToggleBitset16::BOLD, Some(true));
        p.set(ToggleBitset16::ITALIC, Some(true));

        let mut c = ToggleBitset16::empty();
        c.set(ToggleBitset16::BOLD, Some(true));

        let mut direct = ToggleBitset16::empty();
        direct.set(ToggleBitset16::CAPS, Some(true));

        let resolved = ToggleBitset16::resolve_ecma376_xor(
            ToggleBitset16::empty(),
            ToggleBitset16::empty(),
            p,
            c,
            direct,
        );
        assert_eq!(resolved & ToggleBitset16::BOLD, 0);
        assert_ne!(resolved & ToggleBitset16::ITALIC, 0);
        assert_ne!(resolved & ToggleBitset16::CAPS, 0);
    }

    #[test]
    fn block_summary_mask_bitchunk64_and_scanline_intervals_work() {
        let mut mask = BlockSummaryMask::new();
        mask.insert_flag(
            BlockSummaryMask::HAS_INS
                | BlockSummaryMask::HAS_HANGUL
                | BlockSummaryMask::HAS_OMATH
                | BlockSummaryMask::HAS_GROUP_SHAPE,
        );
        mask.insert_bloom_token("ReviewerKim");
        let kim_sig = BlockSummaryMask::bloom_signature_for_token("reviewerkim");
        assert!(mask.may_match(
            BlockSummaryMask::HAS_INS | BlockSummaryMask::HAS_OMATH,
            kim_sig
        ));

        let mut bm_a = BitChunk64::new();
        let mut bm_b = BitChunk64::new();
        for &x in &[3u32, 64, 130, 2049, 4095] {
            bm_a.insert(x);
        }
        for &x in &[64u32, 131, 2049, 8000] {
            bm_b.insert(x);
        }
        let inter = bm_a.intersect_and(&bm_b);
        assert_eq!(inter.cardinality(), 2);
        assert_eq!(inter.to_vec(), vec![64, 2049]);

        let diff = bm_a.and_not(&bm_b);
        assert_eq!(diff.to_vec(), vec![3, 130, 4095]);

        let mut iv = ScanlineIntervalSet::single(Twip(1440), Twip(10466));
        iv.subtract(Twip(4000), Twip(6500));
        assert_eq!(
            iv.spans(),
            &[(Twip(1440), Twip(4000)), (Twip(6500), Twip(10466))]
        );
        assert_eq!(
            iv.widest_at_least(Twip(1000)),
            Some((Twip(6500), Twip(10466)))
        );

        let mut fd = FieldDirtyMask::empty();
        fd.insert(FieldDirtyMask::DIRTY_PAGE);
        assert!(!fd.requires_second_layout_pass());
        fd.insert(FieldDirtyMask::DIRTY_NUMPAGES);
        assert!(fd.requires_second_layout_pass());
    }
}
