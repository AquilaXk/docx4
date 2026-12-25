// SPDX-License-Identifier: MIT OR Apache-2.0
//! 2D and 3D affine/projective linear algebra: matrix inversion, QR decomposition,
//! analytic 2x2 SVD, 3x3 symmetric Jacobi SVD, and 4-point projective homographies.

use crate::bezier_clip::Point2F;
use crate::matrix3d_proj::{Mat4F, Vec3F};

/// Double-precision 2D affine matrix `[a, b, tx; c, d, ty]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine2F {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Default for Affine2F {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine2F {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// Constructs from translation, rotation (radians), scale, and X-shear.
    pub fn from_trs_skew(tx: f64, ty: f64, rot_rad: f64, sx: f64, sy: f64, skew_x: f64) -> Self {
        let (s, c) = rot_rad.sin_cos();
        Self {
            a: c * sx,
            b: c * sx * skew_x - s * sy,
            c: s * sx,
            d: s * sx * skew_x + c * sy,
            tx,
            ty,
        }
    }

    /// Matrix determinant `a*d - b*c`.
    pub fn determinant(self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    /// Computes exact inverse affine transform, returning `None` for singular matrices.
    pub fn inverse(self) -> Option<Self> {
        let det = self.determinant();
        if det.abs() <= 1e-12 {
            return None;
        }
        let inv = 1.0 / det;
        let a = self.d * inv;
        let b = -self.b * inv;
        let c = -self.c * inv;
        let d = self.a * inv;
        let tx = -(a * self.tx + b * self.ty);
        let ty = -(c * self.tx + d * self.ty);
        Some(Self { a, b, c, d, tx, ty })
    }

    /// Matrix composition `self * rhs` (applies `rhs` first, then `self`).
    pub fn compose(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.b * rhs.c,
            b: self.a * rhs.b + self.b * rhs.d,
            c: self.c * rhs.a + self.d * rhs.c,
            d: self.c * rhs.b + self.d * rhs.d,
            tx: self.a * rhs.tx + self.b * rhs.ty + self.tx,
            ty: self.c * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    /// Transforms a 2D point.
    pub fn apply_point(self, p: Point2F) -> Point2F {
        Point2F::new(
            self.a * p.x + self.b * p.y + self.tx,
            self.c * p.x + self.d * p.y + self.ty,
        )
    }

    /// Transforms a 2D direction vector (ignoring translation).
    pub fn apply_vector(self, v: Point2F) -> Point2F {
        Point2F::new(self.a * v.x + self.b * v.y, self.c * v.x + self.d * v.y)
    }

    /// Computes the 2x2 QR decomposition of the linear part `L = Q * R`.
    pub fn qr_decompose(self) -> Qr2x2 {
        decompose_qr_2x2([[self.a, self.b], [self.c, self.d]])
    }

    /// Computes the 2x2 singular value decomposition `L = U * diag(s1, s2) * V^T`.
    pub fn svd_decompose(self) -> Svd2x2 {
        decompose_svd_2x2([[self.a, self.b], [self.c, self.d]])
    }
}

/// 2x2 QR factorization `Q * R` where `Q` is orthogonal and `R` is upper-triangular.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Qr2x2 {
    pub q: [[f64; 2]; 2],
    pub r: [[f64; 2]; 2],
    pub rotation_rad: f64,
}

impl Qr2x2 {
    /// Reconstructs `Q * R`.
    pub fn reconstruct(&self) -> [[f64; 2]; 2] {
        mul_2x2(self.q, self.r)
    }

    /// Extracts horizontal shear factor `r01 / r00` if `r00 != 0`.
    pub fn shear_x(&self) -> f64 {
        if self.r[0][0].abs() <= 1e-12 {
            0.0
        } else {
            self.r[0][1] / self.r[0][0]
        }
    }
}

/// Performs Givens QR decomposition on a 2x2 matrix with non-negative `R[0][0]`.
pub fn decompose_qr_2x2(m: [[f64; 2]; 2]) -> Qr2x2 {
    let a = m[0][0];
    let b = m[0][1];
    let c = m[1][0];
    let d = m[1][1];
    let norm = a.hypot(c);
    if norm <= 1e-15 {
        return Qr2x2 {
            q: [[1.0, 0.0], [0.0, 1.0]],
            r: [[0.0, b], [0.0, d]],
            rotation_rad: 0.0,
        };
    }
    let cos_t = a / norm;
    let sin_t = c / norm;
    let q = [[cos_t, -sin_t], [sin_t, cos_t]];
    let r = [[norm, cos_t * b + sin_t * d], [0.0, -sin_t * b + cos_t * d]];
    Qr2x2 {
        q,
        r,
        rotation_rad: sin_t.atan2(cos_t),
    }
}

/// 2x2 Singular Value Decomposition `M = U * diag(s1, s2) * V^T` with `s1 >= |s2|`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Svd2x2 {
    pub u: [[f64; 2]; 2],
    pub s: [f64; 2],
    pub v: [[f64; 2]; 2],
}

impl Svd2x2 {
    /// Reconstructs `U * diag(s1, s2) * V^T`.
    pub fn reconstruct(&self) -> [[f64; 2]; 2] {
        let us = [
            [self.u[0][0] * self.s[0], self.u[0][1] * self.s[1]],
            [self.u[1][0] * self.s[0], self.u[1][1] * self.s[1]],
        ];
        mul_2x2(us, transpose_2x2(self.v))
    }

    /// Returns the condition number `s1 / |s2|`, or `f64::INFINITY` if singular.
    pub fn condition_number(&self) -> f64 {
        let s2 = self.s[1].abs();
        if s2 <= 1e-15 {
            f64::INFINITY
        } else {
            self.s[0].abs() / s2
        }
    }
}

/// Analytic 2x2 SVD via closed-form symmetric Jacobi diagonalization.
pub fn decompose_svd_2x2(m: [[f64; 2]; 2]) -> Svd2x2 {
    let e = (m[0][0] + m[1][1]) * 0.5;
    let f = (m[0][0] - m[1][1]) * 0.5;
    let g = (m[1][0] + m[0][1]) * 0.5;
    let h = (m[1][0] - m[0][1]) * 0.5;

    let q_len = e.hypot(h);
    let r_len = f.hypot(g);
    let s1 = q_len + r_len;
    let s2 = q_len - r_len;

    let a1 = g.atan2(f);
    let a2 = h.atan2(e);
    let theta = (a2 - a1) * 0.5;
    let phi = (a2 + a1) * 0.5;

    let (su, cu) = phi.sin_cos();
    let (sv, cv) = theta.sin_cos();
    let u = [[cu, -su], [su, cu]];
    let v = [[cv, sv], [-sv, cv]];

    if s2 < 0.0 {
        Svd2x2 {
            u: [[u[0][0], -u[0][1]], [u[1][0], -u[1][1]]],
            s: [s1, -s2],
            v,
        }
    } else {
        Svd2x2 { u, s: [s1, s2], v }
    }
}

fn mul_2x2(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [
        [
            a[0][0] * b[0][0] + a[0][1] * b[1][0],
            a[0][0] * b[0][1] + a[0][1] * b[1][1],
        ],
        [
            a[1][0] * b[0][0] + a[1][1] * b[1][0],
            a[1][0] * b[0][1] + a[1][1] * b[1][1],
        ],
    ]
}

fn transpose_2x2(a: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [[a[0][0], a[1][0]], [a[0][1], a[1][1]]]
}

/// 2D projective homography (`3x3` homogeneous transform).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projective2F {
    pub m: [[f64; 3]; 3],
}

impl Default for Projective2F {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Projective2F {
    pub const IDENTITY: Self = Self {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    /// Lifts an `Affine2F` into homogeneous 3x3 form.
    pub const fn from_affine(aff: Affine2F) -> Self {
        Self {
            m: [
                [aff.a, aff.b, aff.tx],
                [aff.c, aff.d, aff.ty],
                [0.0, 0.0, 1.0],
            ],
        }
    }

    /// Solves the 4-point projective mapping sending `src[i]` to `dst[i]`.
    pub fn from_quad_to_quad(src: [Point2F; 4], dst: [Point2F; 4]) -> Option<Self> {
        let mut a = [[0.0f64; 8]; 8];
        let mut b = [0.0f64; 8];
        for i in 0..4 {
            let sx = src[i].x;
            let sy = src[i].y;
            let dx = dst[i].x;
            let dy = dst[i].y;
            let r0 = i * 2;
            let r1 = r0 + 1;
            a[r0] = [sx, sy, 1.0, 0.0, 0.0, 0.0, -dx * sx, -dx * sy];
            b[r0] = dx;
            a[r1] = [0.0, 0.0, 0.0, sx, sy, 1.0, -dy * sx, -dy * sy];
            b[r1] = dy;
        }
        let x = solve_linear_8x8(a, b)?;
        Some(Self {
            m: [[x[0], x[1], x[2]], [x[3], x[4], x[5]], [x[6], x[7], 1.0]],
        })
    }

    /// Applies the projective transform, returning `None` if `w == 0` (at infinity).
    pub fn apply_point(self, p: Point2F) -> Option<Point2F> {
        let x = self.m[0][0] * p.x + self.m[0][1] * p.y + self.m[0][2];
        let y = self.m[1][0] * p.x + self.m[1][1] * p.y + self.m[1][2];
        let w = self.m[2][0] * p.x + self.m[2][1] * p.y + self.m[2][2];
        if w.abs() <= 1e-12 {
            None
        } else {
            Some(Point2F::new(x / w, y / w))
        }
    }

    /// Composes `self * rhs`.
    pub fn compose(self, rhs: Self) -> Self {
        let mut out = [[0.0; 3]; 3];
        for (r, out_row) in out.iter_mut().enumerate() {
            for (c, cell) in out_row.iter_mut().enumerate() {
                *cell = self.m[r][0] * rhs.m[0][c]
                    + self.m[r][1] * rhs.m[1][c]
                    + self.m[r][2] * rhs.m[2][c];
            }
        }
        Self { m: out }
    }

    /// Computes the exact 3x3 adjugate inverse, returning `None` if singular.
    pub fn inverse(self) -> Option<Self> {
        let m = self.m;
        let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
        let c01 = -(m[1][0] * m[2][2] - m[1][2] * m[2][0]);
        let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
        let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
        if det.abs() <= 1e-12 {
            return None;
        }
        let inv = 1.0 / det;
        let c10 = -(m[0][1] * m[2][2] - m[0][2] * m[2][1]);
        let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
        let c12 = -(m[0][0] * m[2][1] - m[0][1] * m[2][0]);
        let c20 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
        let c21 = -(m[0][0] * m[1][2] - m[0][2] * m[1][0]);
        let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];
        Some(Self {
            m: [
                [c00 * inv, c10 * inv, c20 * inv],
                [c01 * inv, c11 * inv, c21 * inv],
                [c02 * inv, c12 * inv, c22 * inv],
            ],
        })
    }
}

fn solve_linear_8x8(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> Option<[f64; 8]> {
    for col in 0..8 {
        let mut pivot = col;
        let mut best = a[col][col].abs();
        for (row, a_row) in a.iter().enumerate().skip(col + 1) {
            if a_row[col].abs() > best {
                best = a_row[col].abs();
                pivot = row;
            }
        }
        if best <= 1e-12 {
            return None;
        }
        if pivot != col {
            a.swap(col, pivot);
            b.swap(col, pivot);
        }
        let diag = a[col][col];
        for row in (col + 1)..8 {
            let factor = a[row][col] / diag;
            let (pivot_row, rest) = a.split_at_mut(row);
            let src_row = &pivot_row[col];
            for (dst, &src) in rest[0][col..].iter_mut().zip(&src_row[col..]) {
                *dst -= factor * src;
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0f64; 8];
    for row in (0..8).rev() {
        let mut sum = b[row];
        for k in (row + 1)..8 {
            sum -= a[row][k] * x[k];
        }
        x[row] = sum / a[row][row];
    }
    Some(x)
}

/// Computes the exact inverse of a 4x4 matrix via partial-pivoting Gauss-Jordan elimination.
pub fn invert_mat4(mat: &Mat4F) -> Option<Mat4F> {
    let mut aug = [[0.0f64; 8]; 4];
    for r in 0..4 {
        aug[r][..4].copy_from_slice(&mat.m[r]);
        aug[r][r + 4] = 1.0;
    }
    for col in 0..4 {
        let pivot = find_pivot_4x8(&aug, col)?;
        if pivot != col {
            aug.swap(col, pivot);
        }
        eliminate_col_4x8(&mut aug, col);
    }
    let mut out = [[0.0f64; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = aug[r][c + 4];
        }
    }
    Some(Mat4F { m: out })
}

fn find_pivot_4x8(aug: &[[f64; 8]; 4], col: usize) -> Option<usize> {
    let mut pivot = col;
    let mut best = aug[col][col].abs();
    for (row, aug_row) in aug.iter().enumerate().skip(col + 1) {
        if aug_row[col].abs() > best {
            best = aug_row[col].abs();
            pivot = row;
        }
    }
    if best <= 1e-12 {
        None
    } else {
        Some(pivot)
    }
}

fn eliminate_col_4x8(aug: &mut [[f64; 8]; 4], col: usize) {
    let inv_diag = 1.0 / aug[col][col];
    for val in &mut aug[col][col..] {
        *val *= inv_diag;
    }
    let pivot_row = aug[col];
    for (row, dst_row) in aug.iter_mut().enumerate() {
        if row == col {
            continue;
        }
        let factor = dst_row[col];
        if factor.abs() <= 1e-15 {
            continue;
        }
        for (dst, &src) in dst_row[col..].iter_mut().zip(&pivot_row[col..]) {
            *dst -= factor * src;
        }
    }
}

/// 3x3 QR decomposition `M = Q * R` computed via modified Gram-Schmidt orthogonalization.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Qr3x3 {
    pub q: [[f64; 3]; 3],
    pub r: [[f64; 3]; 3],
}

impl Qr3x3 {
    /// Reconstructs `Q * R`.
    pub fn reconstruct(&self) -> [[f64; 3]; 3] {
        mul_3x3(self.q, self.r)
    }
}

/// Computes modified Gram-Schmidt QR decomposition of the upper-left 3x3 block of `mat`.
pub fn qr_decompose_3x3(mat: &Mat4F) -> Qr3x3 {
    let mut cols = [
        Vec3F::new(mat.m[0][0], mat.m[1][0], mat.m[2][0]),
        Vec3F::new(mat.m[0][1], mat.m[1][1], mat.m[2][1]),
        Vec3F::new(mat.m[0][2], mat.m[1][2], mat.m[2][2]),
    ];
    let mut q_cols = [Vec3F::ZERO; 3];
    let mut r = [[0.0f64; 3]; 3];
    for j in 0..3 {
        for i in 0..j {
            let dot = q_cols[i].dot(cols[j]);
            r[i][j] = dot;
            cols[j] = cols[j].sub(q_cols[i].scale(dot));
        }
        let norm = cols[j].length();
        r[j][j] = norm;
        q_cols[j] = if norm > 1e-12 {
            cols[j].scale(1.0 / norm)
        } else {
            fallback_orthonormal(q_cols, j)
        };
    }
    let q = [
        [q_cols[0].x, q_cols[1].x, q_cols[2].x],
        [q_cols[0].y, q_cols[1].y, q_cols[2].y],
        [q_cols[0].z, q_cols[1].z, q_cols[2].z],
    ];
    Qr3x3 { q, r }
}

fn fallback_orthonormal(prev: [Vec3F; 3], idx: usize) -> Vec3F {
    let basis = [Vec3F::UNIT_X, Vec3F::UNIT_Y, Vec3F::UNIT_Z];
    for cand in basis {
        let mut v = cand;
        for p in &prev[..idx] {
            v = v.sub(p.scale(p.dot(v)));
        }
        let len = v.length();
        if len > 1e-6 {
            return v.scale(1.0 / len);
        }
    }
    Vec3F::UNIT_Z
}

fn mul_3x3(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    out
}

/// Computes the 3x3 normal matrix `(M_3x3^{-1})^T` for lighting normals under non-uniform scaling.
pub fn normal_matrix_3x3(mat: &Mat4F) -> Option<[[f64; 3]; 3]> {
    let m = [
        [mat.m[0][0], mat.m[0][1], mat.m[0][2]],
        [mat.m[1][0], mat.m[1][1], mat.m[1][2]],
        [mat.m[2][0], mat.m[2][1], mat.m[2][2]],
    ];
    let inv = Projective2F { m }.inverse()?.m;
    Some([
        [inv[0][0], inv[1][0], inv[2][0]],
        [inv[0][1], inv[1][1], inv[2][1]],
        [inv[0][2], inv[1][2], inv[2][2]],
    ])
}
