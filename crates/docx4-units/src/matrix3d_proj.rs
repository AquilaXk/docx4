// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::bezier_clip::Point2F;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3F {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3F {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const UNIT_X: Self = Self {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    pub const UNIT_Y: Self = Self {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    pub const UNIT_Z: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
            z: self.z + rhs.z,
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
            z: self.z - rhs.z,
        }
    }

    pub fn scale(self, s: f64) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    pub fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    pub fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y * rhs.z - self.z * rhs.y,
            y: self.z * rhs.x - self.x * rhs.z,
            z: self.x * rhs.y - self.y * rhs.x,
        }
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn normalized(self) -> Self {
        let len = self.length();
        if len <= 1e-12 {
            Self::ZERO
        } else {
            self.scale(1.0 / len)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4F {
    pub m: [[f64; 4]; 4],
}

impl Default for Mat4F {
    fn default() -> Self {
        Self::identity()
    }
}

impl Mat4F {
    pub const fn identity() -> Self {
        Self {
            m: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn translation(tx: f64, ty: f64, tz: f64) -> Self {
        let mut out = Self::identity();
        out.m[0][3] = tx;
        out.m[1][3] = ty;
        out.m[2][3] = tz;
        out
    }

    pub fn scaling(sx: f64, sy: f64, sz: f64) -> Self {
        let mut out = Self::identity();
        out.m[0][0] = sx;
        out.m[1][1] = sy;
        out.m[2][2] = sz;
        out
    }

    pub fn rotation_x(rad: f64) -> Self {
        let (s, c) = rad.sin_cos();
        let mut out = Self::identity();
        out.m[1][1] = c;
        out.m[1][2] = -s;
        out.m[2][1] = s;
        out.m[2][2] = c;
        out
    }

    pub fn rotation_y(rad: f64) -> Self {
        let (s, c) = rad.sin_cos();
        let mut out = Self::identity();
        out.m[0][0] = c;
        out.m[0][2] = s;
        out.m[2][0] = -s;
        out.m[2][2] = c;
        out
    }

    pub fn rotation_z(rad: f64) -> Self {
        let (s, c) = rad.sin_cos();
        let mut out = Self::identity();
        out.m[0][0] = c;
        out.m[0][1] = -s;
        out.m[1][0] = s;
        out.m[1][1] = c;
        out
    }

    pub fn rotation_axis_angle(axis: Vec3F, rad: f64) -> Self {
        let u = axis.normalized();
        let (s, c) = rad.sin_cos();
        let t = 1.0 - c;
        let mut out = Self::identity();
        out.m[0][0] = t * u.x * u.x + c;
        out.m[0][1] = t * u.x * u.y - s * u.z;
        out.m[0][2] = t * u.x * u.z + s * u.y;
        out.m[1][0] = t * u.x * u.y + s * u.z;
        out.m[1][1] = t * u.y * u.y + c;
        out.m[1][2] = t * u.y * u.z - s * u.x;
        out.m[2][0] = t * u.x * u.z - s * u.y;
        out.m[2][1] = t * u.y * u.z + s * u.x;
        out.m[2][2] = t * u.z * u.z + c;
        out
    }

    pub fn look_at_rh(eye: Vec3F, target: Vec3F, up: Vec3F) -> Self {
        let f = target.sub(eye).normalized();
        let r = f.cross(up).normalized();
        let u = r.cross(f);
        let mut out = Self::identity();
        out.m[0][0] = r.x;
        out.m[0][1] = r.y;
        out.m[0][2] = r.z;
        out.m[0][3] = -r.dot(eye);
        out.m[1][0] = u.x;
        out.m[1][1] = u.y;
        out.m[1][2] = u.z;
        out.m[1][3] = -u.dot(eye);
        out.m[2][0] = -f.x;
        out.m[2][1] = -f.y;
        out.m[2][2] = -f.z;
        out.m[2][3] = f.dot(eye);
        out
    }

    pub fn perspective_fov_rh(fov_y_rad: f64, aspect: f64, z_near: f64, z_far: f64) -> Self {
        let f = 1.0 / (fov_y_rad * 0.5).tan().max(1e-6);
        let dz = (z_near - z_far).min(-1e-6);
        let mut out = Self { m: [[0.0; 4]; 4] };
        out.m[0][0] = f / aspect.max(1e-6);
        out.m[1][1] = f;
        out.m[2][2] = (z_far + z_near) / dz;
        out.m[2][3] = (2.0 * z_far * z_near) / dz;
        out.m[3][2] = -1.0;
        out
    }

    pub fn orthographic_rh(
        left: f64,
        right: f64,
        bottom: f64,
        top: f64,
        near: f64,
        far: f64,
    ) -> Self {
        let rl = (right - left).max(1e-6);
        let tb = (top - bottom).max(1e-6);
        let fn_d = (far - near).max(1e-6);
        let mut out = Self::identity();
        out.m[0][0] = 2.0 / rl;
        out.m[1][1] = 2.0 / tb;
        out.m[2][2] = -2.0 / fn_d;
        out.m[0][3] = -(right + left) / rl;
        out.m[1][3] = -(top + bottom) / tb;
        out.m[2][3] = -(far + near) / fn_d;
        out
    }

    pub fn mul(&self, rhs: &Self) -> Self {
        let mut res = [[0.0; 4]; 4];
        for (r, res_row) in res.iter_mut().enumerate() {
            for (c, cell) in res_row.iter_mut().enumerate() {
                *cell = self.m[r][0] * rhs.m[0][c]
                    + self.m[r][1] * rhs.m[1][c]
                    + self.m[r][2] * rhs.m[2][c]
                    + self.m[r][3] * rhs.m[3][c];
            }
        }
        Self { m: res }
    }

    pub fn transform_point(&self, p: Vec3F) -> (Vec3F, f64) {
        let x = self.m[0][0] * p.x + self.m[0][1] * p.y + self.m[0][2] * p.z + self.m[0][3];
        let y = self.m[1][0] * p.x + self.m[1][1] * p.y + self.m[1][2] * p.z + self.m[1][3];
        let z = self.m[2][0] * p.x + self.m[2][1] * p.y + self.m[2][2] * p.z + self.m[2][3];
        let w = self.m[3][0] * p.x + self.m[3][1] * p.y + self.m[3][2] * p.z + self.m[3][3];
        if w.abs() <= 1e-12 {
            (Vec3F::new(x, y, z), w)
        } else {
            (Vec3F::new(x / w, y / w, z / w), w)
        }
    }

    pub fn transform_direction(&self, d: Vec3F) -> Vec3F {
        Vec3F {
            x: self.m[0][0] * d.x + self.m[0][1] * d.y + self.m[0][2] * d.z,
            y: self.m[1][0] * d.x + self.m[1][1] * d.y + self.m[1][2] * d.z,
            z: self.m[2][0] * d.x + self.m[2][1] * d.y + self.m[2][2] * d.z,
        }
    }

    pub fn determinant_3x3(&self) -> f64 {
        let a = self.m[0][0];
        let b = self.m[0][1];
        let c = self.m[0][2];
        let d = self.m[1][0];
        let e = self.m[1][1];
        let f = self.m[1][2];
        let g = self.m[2][0];
        let h = self.m[2][1];
        let i = self.m[2][2];
        a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraRig3D {
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub rev_deg: f64,
    pub fov_deg: f64,
    pub orthographic: bool,
    pub zoom: f64,
}

impl Default for CameraRig3D {
    fn default() -> Self {
        Self {
            lat_deg: 0.0,
            lon_deg: 0.0,
            rev_deg: 0.0,
            fov_deg: 45.0,
            orthographic: true,
            zoom: 1.0,
        }
    }
}

impl CameraRig3D {
    pub fn from_ooxml_preset(preset: &str) -> Self {
        match preset {
            "isometricTopUp" => Self {
                lat_deg: 35.264,
                lon_deg: 45.0,
                rev_deg: 0.0,
                fov_deg: 0.0,
                orthographic: true,
                zoom: 1.0,
            },
            "isometricRightUp" => Self {
                lat_deg: 35.264,
                lon_deg: -45.0,
                rev_deg: 0.0,
                fov_deg: 0.0,
                orthographic: true,
                zoom: 1.0,
            },
            "perspectiveFront" => Self {
                lat_deg: 0.0,
                lon_deg: 0.0,
                rev_deg: 0.0,
                fov_deg: 45.0,
                orthographic: false,
                zoom: 1.0,
            },
            "perspectiveHeroicExtremeLeft" => Self {
                lat_deg: 15.0,
                lon_deg: 32.0,
                rev_deg: 0.0,
                fov_deg: 80.0,
                orthographic: false,
                zoom: 1.0,
            },
            "obliqueTopRight" => Self {
                lat_deg: 22.0,
                lon_deg: -22.0,
                rev_deg: 0.0,
                fov_deg: 0.0,
                orthographic: true,
                zoom: 1.0,
            },
            _ => Self::default(),
        }
    }

    pub(crate) fn build_view_matrix(&self) -> Mat4F {
        let rx = Mat4F::rotation_x(self.lat_deg.to_radians());
        let ry = Mat4F::rotation_y(self.lon_deg.to_radians());
        let rz = Mat4F::rotation_z(self.rev_deg.to_radians());
        let s = Mat4F::scaling(
            self.zoom.max(0.05),
            self.zoom.max(0.05),
            self.zoom.max(0.05),
        );
        rz.mul(&rx).mul(&ry).mul(&s)
    }

    pub fn project_to_viewport(
        &self,
        pt: Vec3F,
        viewport_center: Point2F,
        viewport_scale: f64,
        camera_distance: f64,
    ) -> (Point2F, f64) {
        let view = self.build_view_matrix();
        let (v, _) = view.transform_point(pt);
        if self.orthographic || self.fov_deg <= 1e-3 {
            (
                Point2F::new(
                    viewport_center.x + v.x * viewport_scale,
                    viewport_center.y - v.y * viewport_scale,
                ),
                v.z,
            )
        } else {
            let dist = camera_distance.max(1.0);
            let denom = (dist - v.z).max(0.1);
            let persp = dist / denom;
            (
                Point2F::new(
                    viewport_center.x + v.x * persp * viewport_scale,
                    viewport_center.y - v.y * persp * viewport_scale,
                ),
                v.z,
            )
        }
    }
}

pub fn compute_blinn_phong_intensity(
    surface_normal: Vec3F,
    light_dir: Vec3F,
    view_dir: Vec3F,
    ambient: f64,
    diffuse_weight: f64,
    specular_weight: f64,
    shininess: f64,
) -> f64 {
    let n = surface_normal.normalized();
    let l = light_dir.normalized();
    let v = view_dir.normalized();
    let n_dot_l = n.dot(l).max(0.0);
    let half_vec = l.add(v).normalized();
    let spec = if n_dot_l > 0.0 {
        n.dot(half_vec).max(0.0).powf(shininess.max(1.0))
    } else {
        0.0
    };
    (ambient + diffuse_weight * n_dot_l + specular_weight * spec).clamp(0.0, 2.0)
}

pub fn shade_rgb_by_intensity(rgb: (u8, u8, u8), intensity: f64) -> (u8, u8, u8) {
    let map_ch = |c: u8| -> u8 {
        let cf = (c as f64) / 255.0;
        let out = if intensity <= 1.0 {
            cf * intensity.max(0.0)
        } else {
            cf + (1.0 - cf) * (intensity - 1.0).min(1.0)
        };
        (out * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (map_ch(rgb.0), map_ch(rgb.1), map_ch(rgb.2))
}
