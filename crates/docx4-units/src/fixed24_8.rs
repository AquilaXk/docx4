// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct F24Dot8(pub i32);

impl F24Dot8 {
    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(256);
    pub const HALF: Self = Self(128);
    pub const FRAC_MASK: i32 = 0xFF;

    #[inline]
    pub const fn from_int(v: i32) -> Self {
        Self(v.saturating_mul(256))
    }

    #[inline]
    pub fn from_f32(v: f32) -> Self {
        let scaled = (v as f64) * 256.0;
        Self(scaled.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32)
    }

    #[inline]
    pub fn from_f64(v: f64) -> Self {
        let scaled = v * 256.0;
        Self(scaled.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32)
    }

    #[inline]
    pub fn to_f32(self) -> f32 {
        (self.0 as f32) / 256.0
    }

    #[inline]
    pub fn to_f64(self) -> f64 {
        (self.0 as f64) / 256.0
    }

    #[inline]
    pub const fn floor_int(self) -> i32 {
        self.0 >> 8
    }

    #[inline]
    pub const fn ceil_int(self) -> i32 {
        (self.0 + 255) >> 8
    }

    #[inline]
    pub const fn round_int(self) -> i32 {
        (self.0 + 128) >> 8
    }

    #[inline]
    pub const fn fract_u8(self) -> u8 {
        (self.0 & 0xFF) as u8
    }

    #[inline]
    pub const fn checked_mul(self, rhs: Self) -> Option<Self> {
        let prod = (self.0 as i64) * (rhs.0 as i64);
        let shifted = (prod + 128) >> 8;
        if shifted < (i32::MIN as i64) || shifted > (i32::MAX as i64) {
            None
        } else {
            Some(Self(shifted as i32))
        }
    }

    #[inline]
    pub const fn saturating_mul(self, rhs: Self) -> Self {
        match self.checked_mul(rhs) {
            Some(v) => v,
            None => {
                if (self.0 ^ rhs.0) < 0 {
                    Self(i32::MIN)
                } else {
                    Self(i32::MAX)
                }
            }
        }
    }

    #[inline]
    pub const fn checked_div(self, rhs: Self) -> Option<Self> {
        if rhs.0 == 0 {
            return None;
        }
        let num = (self.0 as i64) << 8;
        let q = num / (rhs.0 as i64);
        if q < (i32::MIN as i64) || q > (i32::MAX as i64) {
            None
        } else {
            Some(Self(q as i32))
        }
    }
}

#[inline]
pub fn mul_div_round_i64(a: i64, b: i64, denom: i64) -> Option<i64> {
    if denom == 0 {
        return None;
    }
    let prod = (a as i128) * (b as i128);
    let d = denom as i128;
    let half = d.abs() / 2;
    let adjusted = if (prod >= 0) == (d >= 0) {
        prod + half
    } else {
        prod - half
    };
    let q = adjusted / d;
    if q < (i64::MIN as i128) || q > (i64::MAX as i128) {
        None
    } else {
        Some(q as i64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedScanEdge {
    pub x_top: F24Dot8,
    pub y_top: F24Dot8,
    pub x_bot: F24Dot8,
    pub y_bot: F24Dot8,
    pub dx_dy_16_16: i64,
    pub winding: i8,
}

impl FixedScanEdge {
    pub fn from_points(p0_x: F24Dot8, p0_y: F24Dot8, p1_x: F24Dot8, p1_y: F24Dot8) -> Option<Self> {
        if p0_y == p1_y {
            return None;
        }
        let (x_top, y_top, x_bot, y_bot, winding) = if p0_y < p1_y {
            (p0_x, p0_y, p1_x, p1_y, 1i8)
        } else {
            (p1_x, p1_y, p0_x, p0_y, -1i8)
        };
        let dy = (y_bot.0 as i64) - (y_top.0 as i64);
        let dx = (x_bot.0 as i64) - (x_top.0 as i64);
        let dx_dy_16_16 = (dx << 16) / dy;
        Some(Self {
            x_top,
            y_top,
            x_bot,
            y_bot,
            dx_dy_16_16,
            winding,
        })
    }

    #[inline]
    pub fn x_at_y(&self, y: F24Dot8) -> F24Dot8 {
        if y <= self.y_top {
            return self.x_top;
        }
        if y >= self.y_bot {
            return self.x_bot;
        }
        let dy = (y.0 - self.y_top.0) as i64;
        let dx = (dy * self.dx_dy_16_16 + 0x8000) >> 16;
        F24Dot8((self.x_top.0 as i64 + dx).clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    }
}

pub struct AnalyticCoverageRow {
    area: Vec<i32>,
    delta: Vec<i32>,
}

impl AnalyticCoverageRow {
    pub fn with_width(width: usize) -> Self {
        Self {
            area: vec![0; width + 2],
            delta: vec![0; width + 2],
        }
    }

    pub fn clear(&mut self) {
        self.area.fill(0);
        self.delta.fill(0);
    }

    pub fn width(&self) -> usize {
        self.area.len().saturating_sub(2)
    }

    pub fn accumulate_scanline_segment(
        &mut self,
        x0: F24Dot8,
        y0_sub: i32,
        x1: F24Dot8,
        y1_sub: i32,
        winding: i8,
    ) {
        let dy = (y1_sub - y0_sub) * (winding as i32);
        if dy == 0 || self.width() == 0 {
            return;
        }
        let w_max = (self.width() as i32) * 256;
        let (mut left_x, mut right_x) = if x0.0 <= x1.0 {
            (x0.0, x1.0)
        } else {
            (x1.0, x0.0)
        };
        if right_x <= 0 {
            self.delta[0] += dy * 256;
            return;
        }
        if left_x >= w_max {
            return;
        }
        if left_x < 0 {
            left_x = 0;
        }
        if right_x > w_max {
            right_x = w_max;
        }

        let px0 = (left_x >> 8) as usize;
        let px1 = (right_x >> 8) as usize;
        if px0 == px1 {
            let mid_frac = ((left_x & 0xFF) + (right_x & 0xFF)) / 2;
            self.area[px0] += dy * (256 - mid_frac);
            self.delta[px0 + 1] += dy * 256;
            return;
        }

        let dx = (right_x - left_x).max(1);
        let first_w = 256 - (left_x & 0xFF);
        let dy_first = ((dy as i64) * (first_w as i64) / (dx as i64)) as i32;
        self.area[px0] += (dy_first * first_w) / 2;
        let mut rem_dy = dy - dy_first;

        if px1 > px0 + 1 {
            let span_count = (px1 - px0 - 1) as i32;
            let dy_step = ((dy as i64) * 256 / (dx as i64)) as i32;
            for (step, slot) in self.area[(px0 + 1)..px1].iter_mut().enumerate() {
                *slot += dy_first * 256 + (step as i32) * dy_step * 256 + (dy_step * 128);
            }
            rem_dy -= dy_step * span_count;
        }
        let last_w = right_x & 0xFF;
        let consumed_before_last = dy - rem_dy;
        self.area[px1] += consumed_before_last * 256 + (rem_dy * (512 - last_w)) / 2;
        self.delta[px1 + 1] += dy * 256;
    }

    pub fn resolve_alpha_scanline(&self, even_odd: bool, out_alpha: &mut [u8]) {
        let limit = out_alpha.len().min(self.width());
        let mut running = 0i32;
        for (i, dst) in out_alpha[..limit].iter_mut().enumerate() {
            running += self.delta[i];
            let cov = (running + self.area[i]) >> 8;
            let alpha = if even_odd {
                let m = cov.abs() & 511;
                if m > 256 {
                    512 - m
                } else {
                    m
                }
            } else {
                cov.abs().min(256)
            };
            *dst = ((alpha * 255 + 128) >> 8).clamp(0, 255) as u8;
        }
    }
}
