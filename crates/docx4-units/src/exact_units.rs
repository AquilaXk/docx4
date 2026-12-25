// SPDX-License-Identifier: MIT OR Apache-2.0
//! Exact rational and checked fixed-point OOXML unit arithmetic, rounding modes,
//! `Percent100k`, `Angle60k`, DPI-aware conversions, and drift-free string parsing/formatting.

use std::cmp::Ordering;

use crate::{EighthPt, Emu, HalfPt, Twip};

/// Deterministic integer rounding strategies for fixed-point unit conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoundingMode {
    Floor,
    Ceil,
    Truncate,
    HalfAway,
    HalfEven,
}

/// OOXML percentage in 1/100,000ths (`100_000` = 100%, `ST_Percentage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Percent100k(pub i32);

impl Percent100k {
    pub const ZERO: Self = Self(0);
    pub const HUNDRED: Self = Self(100_000);
    pub const SCALE: i64 = 100_000;

    /// Constructs a `Percent100k` from whole percent with overflow checking.
    pub fn from_whole_percent(pct: i32) -> Option<Self> {
        pct.checked_mul(1_000).map(Self)
    }

    /// Applies this percentage to a signed `i64` basis with the chosen rounding mode.
    pub(crate) fn apply_i64(self, basis: i64, mode: RoundingMode) -> Option<i64> {
        let scaled = scale_div_i128(basis as i128, self.0 as i128, Self::SCALE as i128, mode)?;
        i64::try_from(scaled).ok()
    }

    /// Applies this percentage to a `Twip` with overflow checking.
    pub fn apply_twip(self, basis: Twip, mode: RoundingMode) -> Option<Twip> {
        let v = self.apply_i64(basis.0 as i64, mode)?;
        i32::try_from(v).ok().map(Twip)
    }

    /// Composes two percentages (`self * other / 100_000`).
    pub fn checked_compose(self, other: Self, mode: RoundingMode) -> Option<Self> {
        let scaled = scale_div_i128(self.0 as i128, other.0 as i128, Self::SCALE as i128, mode)?;
        i32::try_from(scaled).ok().map(Self)
    }

    /// Formats as a decimal percentage string (e.g. `"50%"`, `"12.345%"`).
    pub fn format_ooxml(self) -> String {
        format_fixed_decimal(self.0 as i128, 3, "%")
    }
}

/// OOXML angle in 1/60,000ths of a degree (`21_600_000` = 360 deg, `ST_Angle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Angle60k(pub i64);

impl Angle60k {
    pub const ZERO: Self = Self(0);
    pub const PER_DEGREE: i64 = 60_000;
    pub const RIGHT_ANGLE: Self = Self(90 * Self::PER_DEGREE);
    pub const STRAIGHT_ANGLE: Self = Self(180 * Self::PER_DEGREE);
    pub const FULL_CIRCLE: Self = Self(360 * Self::PER_DEGREE);

    /// Creates an `Angle60k` from whole degrees with overflow checking.
    pub fn from_degrees_int(deg: i64) -> Option<Self> {
        deg.checked_mul(Self::PER_DEGREE).map(Self)
    }

    /// Creates an `Angle60k` from floating-point degrees, rejecting non-finite values.
    pub fn from_degrees_f64(deg: f64) -> Option<Self> {
        if !deg.is_finite() {
            return None;
        }
        let scaled = (deg * (Self::PER_DEGREE as f64)).round();
        if scaled < (i64::MIN as f64) || scaled > (i64::MAX as f64) {
            return None;
        }
        Some(Self(scaled as i64))
    }

    /// Wraps any signed angle into the canonical half-open interval `[0, 21_600_000)`.
    pub const fn normalized(self) -> Self {
        let m = self.0 % Self::FULL_CIRCLE.0;
        if m < 0 {
            Self(m + Self::FULL_CIRCLE.0)
        } else {
            Self(m)
        }
    }

    /// Returns the shortest signed delta from `self` to `target` in `(-180 deg, +180 deg]`.
    pub const fn shortest_delta_to(self, target: Self) -> Self {
        let diff = target.normalized().0 - self.normalized().0;
        if diff > Self::STRAIGHT_ANGLE.0 {
            Self(diff - Self::FULL_CIRCLE.0)
        } else if diff <= -Self::STRAIGHT_ANGLE.0 {
            Self(diff + Self::FULL_CIRCLE.0)
        } else {
            Self(diff)
        }
    }

    /// Returns the quadrant index `0..=3` after normalization.
    pub const fn quadrant(self) -> u8 {
        (self.normalized().0 / Self::RIGHT_ANGLE.0) as u8
    }

    /// Converts to radians.
    pub fn to_radians(self) -> f64 {
        ((self.0 as f64) / (Self::PER_DEGREE as f64)).to_radians()
    }

    /// Converts to degrees.
    pub fn to_degrees(self) -> f64 {
        (self.0 as f64) / (Self::PER_DEGREE as f64)
    }

    /// Checked addition returning `None` on overflow.
    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        self.0.checked_add(rhs.0).map(Self)
    }

    /// Checked subtraction returning `None` on overflow.
    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        self.0.checked_sub(rhs.0).map(Self)
    }
}

/// Exact reduced rational number `num / den` (`den > 0`) backed by `i128`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rational128 {
    num: i128,
    den: i128,
}

impl Rational128 {
    pub const ZERO: Self = Self { num: 0, den: 1 };
    pub const ONE: Self = Self { num: 1, den: 1 };

    /// Creates a reduced rational number, returning `None` if `den == 0` or negation overflows.
    pub fn new(num: i128, den: i128) -> Option<Self> {
        if den == 0 {
            return None;
        }
        let (n, d) = if den < 0 {
            (num.checked_neg()?, den.checked_neg()?)
        } else {
            (num, den)
        };
        if n == 0 {
            return Some(Self::ZERO);
        }
        let g = gcd_u128(n.unsigned_abs(), d.unsigned_abs()) as i128;
        Some(Self {
            num: n / g,
            den: d / g,
        })
    }

    /// Creates an integer rational `value / 1`.
    pub const fn from_int(value: i128) -> Self {
        Self { num: value, den: 1 }
    }

    /// Returns the reduced numerator.
    pub const fn num(self) -> i128 {
        self.num
    }

    /// Returns the strictly positive reduced denominator.
    pub const fn den(self) -> i128 {
        self.den
    }

    /// Checked rational addition.
    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        let g = gcd_u128(self.den.unsigned_abs(), rhs.den.unsigned_abs()) as i128;
        let a = self.num.checked_mul(rhs.den / g)?;
        let b = rhs.num.checked_mul(self.den / g)?;
        let num = a.checked_add(b)?;
        let den = (self.den / g).checked_mul(rhs.den)?;
        Self::new(num, den)
    }

    /// Checked rational subtraction.
    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        self.checked_add(Self {
            num: rhs.num.checked_neg()?,
            den: rhs.den,
        })
    }

    /// Checked rational multiplication with cross-cancellation to delay overflow.
    pub fn checked_mul(self, rhs: Self) -> Option<Self> {
        if self.num == 0 || rhs.num == 0 {
            return Some(Self::ZERO);
        }
        let g1 = gcd_u128(self.num.unsigned_abs(), rhs.den.unsigned_abs()) as i128;
        let g2 = gcd_u128(rhs.num.unsigned_abs(), self.den.unsigned_abs()) as i128;
        let num = (self.num / g1).checked_mul(rhs.num / g2)?;
        let den = (self.den / g2).checked_mul(rhs.den / g1)?;
        Some(Self { num, den })
    }

    /// Checked rational division returning `None` on zero divisor or overflow.
    pub fn checked_div(self, rhs: Self) -> Option<Self> {
        if rhs.num == 0 {
            return None;
        }
        let inv = Self::new(rhs.den, rhs.num)?;
        self.checked_mul(inv)
    }

    /// Rounds this rational to `i128` under `mode`.
    pub(crate) fn round_i128(self, mode: RoundingMode) -> Option<i128> {
        div_round_i128(self.num, self.den, mode)
    }

    /// Rounds this rational to `i64` under `mode`.
    pub(crate) fn round_i64(self, mode: RoundingMode) -> Option<i64> {
        let r = self.round_i128(mode)?;
        i64::try_from(r).ok()
    }

    /// Converts to `f64`.
    pub fn to_f64(self) -> f64 {
        (self.num as f64) / (self.den as f64)
    }
}

impl PartialOrd for Rational128 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Rational128 {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.den == other.den {
            return self.num.cmp(&other.num);
        }
        let lhs = self.num.checked_mul(other.den);
        let rhs = other.num.checked_mul(self.den);
        if let (Some(l), Some(r)) = (lhs, rhs) {
            return l.cmp(&r);
        }
        compare_cross_u128(self.num, self.den, other.num, other.den)
    }
}

fn compare_cross_u128(n1: i128, d1: i128, n2: i128, d2: i128) -> Ordering {
    let s1 = n1.signum();
    let s2 = n2.signum();
    if s1 != s2 {
        return s1.cmp(&s2);
    }
    if s1 == 0 {
        return Ordering::Equal;
    }
    let q1 = n1 / d1;
    let q2 = n2 / d2;
    if q1 != q2 {
        return q1.cmp(&q2);
    }
    let r1 = n1 % d1;
    let r2 = n2 % d2;
    if r1 == 0 && r2 == 0 {
        return Ordering::Equal;
    }
    if r1 == 0 {
        return if r2 > 0 {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    if r2 == 0 {
        return if r1 > 0 {
            Ordering::Greater
        } else {
            Ordering::Less
        };
    }
    compare_cross_u128(d2, r2.abs(), d1, r1.abs()).then(Ordering::Equal)
}

/// Computes `gcd(a, b)` via Euclidean remainder loop.
pub const fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

/// Exact integer division `num / den` with deterministic rounding (`den > 0`).
pub fn div_round_i128(num: i128, den: i128, mode: RoundingMode) -> Option<i128> {
    if den <= 0 {
        return None;
    }
    let q = num / den;
    let r = num % den;
    if r == 0 {
        return Some(q);
    }
    match mode {
        RoundingMode::Truncate => Some(q),
        RoundingMode::Floor => {
            if num < 0 {
                q.checked_sub(1)
            } else {
                Some(q)
            }
        }
        RoundingMode::Ceil => {
            if num > 0 {
                q.checked_add(1)
            } else {
                Some(q)
            }
        }
        RoundingMode::HalfAway => round_half_away(q, r, den),
        RoundingMode::HalfEven => round_half_even(q, r, den),
    }
}

fn round_half_away(q: i128, r: i128, den: i128) -> Option<i128> {
    let abs_r = r.unsigned_abs();
    let u_den = den.unsigned_abs();
    let cmp_half = (abs_r.checked_mul(2)?).cmp(&u_den);
    if cmp_half == Ordering::Less {
        Some(q)
    } else if r > 0 {
        q.checked_add(1)
    } else {
        q.checked_sub(1)
    }
}

fn round_half_even(q: i128, r: i128, den: i128) -> Option<i128> {
    let abs_r = r.unsigned_abs();
    let u_den = den.unsigned_abs();
    let twice = abs_r.checked_mul(2)?;
    match twice.cmp(&u_den) {
        Ordering::Less => Some(q),
        Ordering::Greater => {
            if r > 0 {
                q.checked_add(1)
            } else {
                q.checked_sub(1)
            }
        }
        Ordering::Equal => {
            if (q & 1) == 0 {
                Some(q)
            } else if r > 0 {
                q.checked_add(1)
            } else {
                q.checked_sub(1)
            }
        }
    }
}

/// Computes `(value * num) / den` with cancellation and deterministic rounding.
pub fn scale_div_i128(value: i128, num: i128, den: i128, mode: RoundingMode) -> Option<i128> {
    if den == 0 {
        return None;
    }
    let r = Rational128::new(value, 1)?.checked_mul(Rational128::new(num, den)?)?;
    r.round_i128(mode)
}

/// Supported physical and OOXML length units for exact rational conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhysicalUnit {
    Emu,
    Twip,
    Dxa,
    HalfPt,
    EighthPt,
    Pt,
    Mm,
    Cm,
    Inch,
    Px,
}

impl PhysicalUnit {
    /// Returns the exact rational number of EMUs in one unit (`dpi` used only for `Px`).
    pub(crate) fn emus_per_unit(self, dpi: u32) -> Option<Rational128> {
        match self {
            Self::Emu => Some(Rational128::from_int(1)),
            Self::Twip | Self::Dxa => Some(Rational128::from_int(635)),
            Self::HalfPt => Some(Rational128::from_int(6_350)),
            Self::EighthPt => Rational128::new(3_175, 2),
            Self::Pt => Some(Rational128::from_int(12_700)),
            Self::Mm => Some(Rational128::from_int(36_000)),
            Self::Cm => Some(Rational128::from_int(360_000)),
            Self::Inch => Some(Rational128::from_int(914_400)),
            Self::Px => {
                if dpi == 0 {
                    None
                } else {
                    Rational128::new(914_400, dpi as i128)
                }
            }
        }
    }

    /// Canonical suffix used in OOXML / CSS serialization.
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Emu => "emu",
            Self::Twip => "twip",
            Self::Dxa => "dxa",
            Self::HalfPt => "hps",
            Self::EighthPt => "eighthpt",
            Self::Pt => "pt",
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::Inch => "in",
            Self::Px => "px",
        }
    }
}

/// Converts `value` from `from` unit into `to` unit using exact rational arithmetic.
pub fn convert_unit_exact(
    value: Rational128,
    from: PhysicalUnit,
    to: PhysicalUnit,
    dpi: u32,
) -> Option<Rational128> {
    let from_emu = from.emus_per_unit(dpi)?;
    let to_emu = to.emus_per_unit(dpi)?;
    let in_emu = value.checked_mul(from_emu)?;
    in_emu.checked_div(to_emu)
}

/// Converts an integer `value` between physical units with overflow checking and rounding.
pub fn convert_unit_i64(
    value: i64,
    from: PhysicalUnit,
    to: PhysicalUnit,
    dpi: u32,
    mode: RoundingMode,
) -> Option<i64> {
    let exact = convert_unit_exact(Rational128::from_int(value as i128), from, to, dpi)?;
    exact.round_i64(mode)
}

/// Checked EMU -> Twip conversion with explicit rounding mode.
pub fn emu_to_twip_checked(emu: Emu, mode: RoundingMode) -> Option<Twip> {
    let v = convert_unit_i64(emu.0, PhysicalUnit::Emu, PhysicalUnit::Twip, 96, mode)?;
    i32::try_from(v).ok().map(Twip)
}

/// Checked Twip -> EMU conversion returning `None` on overflow.
pub fn twip_to_emu_checked(twip: Twip) -> Option<Emu> {
    (twip.0 as i64).checked_mul(Emu::PER_TWIP).map(Emu)
}

/// Checked Twip addition, subtraction, and integer scaling helpers.
pub fn checked_add_twip(a: Twip, b: Twip) -> Option<Twip> {
    a.0.checked_add(b.0).map(Twip)
}

/// Checked Twip subtraction returning `None` on overflow.
pub fn checked_sub_twip(a: Twip, b: Twip) -> Option<Twip> {
    a.0.checked_sub(b.0).map(Twip)
}

/// Checked EMU addition returning `None` on overflow.
pub fn checked_add_emu(a: Emu, b: Emu) -> Option<Emu> {
    a.0.checked_add(b.0).map(Emu)
}

/// Checked HalfPt -> EighthPt exact conversion (`1 hps = 4 eighth-pt`).
pub fn halfpt_to_eighthpt_checked(hps: HalfPt) -> Option<EighthPt> {
    hps.0.checked_mul(4).map(EighthPt)
}

/// Parsed exact OOXML quantity without binary floating-point rounding drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExactOoxmlValue {
    Length {
        value: Rational128,
        unit: PhysicalUnit,
    },
    Percent(Percent100k),
    Angle(Angle60k),
}

/// Parses an OOXML / CSS unit string into an exact rational length, percentage, or angle.
pub fn parse_exact_ooxml_value(raw: &str, default_unit: PhysicalUnit) -> Option<ExactOoxmlValue> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let split = find_number_end(s);
    if split == 0 {
        return None;
    }
    let num_str = &s[..split];
    let unit_str = s[split..].trim().to_ascii_lowercase();
    let rat = parse_decimal_rational(num_str)?;
    match unit_str.as_str() {
        "" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: default_unit,
        }),
        "emu" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::Emu,
        }),
        "twip" | "twips" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::Twip,
        }),
        "dxa" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::Dxa,
        }),
        "hps" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::HalfPt,
        }),
        "eighthpt" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::EighthPt,
        }),
        "pt" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::Pt,
        }),
        "mm" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::Mm,
        }),
        "cm" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::Cm,
        }),
        "in" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::Inch,
        }),
        "px" => Some(ExactOoxmlValue::Length {
            value: rat,
            unit: PhysicalUnit::Px,
        }),
        "%" => {
            let scaled = rat.checked_mul(Rational128::from_int(1_000))?;
            let p = scaled.round_i64(RoundingMode::HalfEven)?;
            i32::try_from(p)
                .ok()
                .map(|v| ExactOoxmlValue::Percent(Percent100k(v)))
        }
        "deg" => {
            let scaled = rat.checked_mul(Rational128::from_int(Angle60k::PER_DEGREE as i128))?;
            let a = scaled.round_i64(RoundingMode::HalfEven)?;
            Some(ExactOoxmlValue::Angle(Angle60k(a)))
        }
        _ => None,
    }
}

fn find_number_end(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
        i += 1;
    }
    let mut seen_dot = false;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            i += 1;
        } else if bytes[i] == b'.' && !seen_dot {
            seen_dot = true;
            i += 1;
        } else {
            break;
        }
    }
    i
}

/// Parses an exact decimal string like `"-12.345"` into a reduced `Rational128`.
pub fn parse_decimal_rational(raw: &str) -> Option<Rational128> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    let mut int_val: i128 = 0;
    let mut den: i128 = 1;
    let mut seen_dot = false;
    let mut digits = 0usize;
    for b in rest.bytes() {
        if b == b'.' {
            if seen_dot {
                return None;
            }
            seen_dot = true;
        } else if b.is_ascii_digit() {
            int_val = int_val.checked_mul(10)?.checked_add((b - b'0') as i128)?;
            if seen_dot {
                den = den.checked_mul(10)?;
            }
            digits += 1;
        } else {
            return None;
        }
    }
    if digits == 0 {
        return None;
    }
    let signed = if neg { int_val.checked_neg()? } else { int_val };
    Rational128::new(signed, den)
}

/// Formats an exact `Emu` value in `target` unit with up to `max_decimals` fractional digits.
pub fn format_emu_as_ooxml_unit(
    emu: Emu,
    target: PhysicalUnit,
    dpi: u32,
    max_decimals: u32,
    mode: RoundingMode,
) -> Option<String> {
    let exact = convert_unit_exact(
        Rational128::from_int(emu.0 as i128),
        PhysicalUnit::Emu,
        target,
        dpi,
    )?;
    let scale = 10i128.checked_pow(max_decimals.min(9))?;
    let scaled = exact
        .checked_mul(Rational128::from_int(scale))?
        .round_i128(mode)?;
    Some(format_fixed_decimal(
        scaled,
        max_decimals.min(9),
        target.suffix(),
    ))
}

fn format_fixed_decimal(scaled: i128, decimals: u32, suffix: &str) -> String {
    if decimals == 0 {
        return format!("{}{}", scaled, suffix);
    }
    let scale = 10i128.pow(decimals);
    let sign = if scaled < 0 { "-" } else { "" };
    let abs = scaled.unsigned_abs();
    let u_scale = scale as u128;
    let whole = abs / u_scale;
    let frac = abs % u_scale;
    if frac == 0 {
        return format!("{}{}{}", sign, whole, suffix);
    }
    let frac_raw = format!("{:0width$}", frac, width = decimals as usize);
    let trimmed = frac_raw.trim_end_matches('0');
    format!("{}{}.{}{}", sign, whole, trimmed, suffix)
}
