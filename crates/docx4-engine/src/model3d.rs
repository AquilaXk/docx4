// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3f {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3f {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn normalize(self) -> Self {
        let len = (self.x * self.x + self.y * self.y + self.z * self.z).sqrt();
        if len > 1e-6 {
            Self::new(self.x / len, self.y / len, self.z / len)
        } else {
            Self::new(0.0, 0.0, 1.0)
        }
    }
}

#[derive(Debug, Clone)]
pub struct Mesh3d {
    pub vertices: Vec<Vec3f>,
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh3d {
    pub(crate) fn unit_cube() -> Self {
        let v = vec![
            Vec3f::new(-1.0, -1.0, -1.0),
            Vec3f::new(1.0, -1.0, -1.0),
            Vec3f::new(1.0, 1.0, -1.0),
            Vec3f::new(-1.0, 1.0, -1.0),
            Vec3f::new(-1.0, -1.0, 1.0),
            Vec3f::new(1.0, -1.0, 1.0),
            Vec3f::new(1.0, 1.0, 1.0),
            Vec3f::new(-1.0, 1.0, 1.0),
        ];
        let t = vec![
            [0, 1, 2],
            [0, 2, 3],
            [4, 6, 5],
            [4, 7, 6],
            [0, 4, 5],
            [0, 5, 1],
            [2, 6, 7],
            [2, 7, 3],
            [0, 3, 7],
            [0, 7, 4],
            [1, 5, 6],
            [1, 6, 2],
        ];
        Self {
            vertices: v,
            triangles: t,
        }
    }
}

pub fn parse_model3d_bytes(bytes: &[u8]) -> Result<Mesh3d, crate::EngineError> {
    parse_model3d_bytes_inner(bytes).map_err(crate::EngineError::from)
}

fn parse_model3d_bytes_inner(bytes: &[u8]) -> Result<Mesh3d, String> {
    if bytes.len() >= 12 && &bytes[0..4] == b"glTF" {
        return parse_glb_mesh(bytes);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(64)]);
    if head.trim_start().starts_with("solid") && String::from_utf8_lossy(bytes).contains("facet") {
        return parse_ascii_stl(bytes);
    }
    if bytes.len() >= 84 {
        return parse_binary_stl(bytes);
    }
    Err("Unrecognized 3D model format (expected GLB or STL)".to_string())
}

fn parse_ascii_stl(bytes: &[u8]) -> Result<Mesh3d, String> {
    let text = String::from_utf8_lossy(bytes);
    let mut verts = Vec::new();
    let mut tris = Vec::new();
    let mut pending = Vec::with_capacity(3);

    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("vertex") {
            let nums: Vec<f32> = rest
                .split_whitespace()
                .filter_map(|s| s.parse::<f32>().ok())
                .collect();
            if nums.len() >= 3 {
                let idx = verts.len() as u32;
                verts.push(Vec3f::new(nums[0], nums[1], nums[2]));
                pending.push(idx);
                if pending.len() == 3 {
                    tris.push([pending[0], pending[1], pending[2]]);
                    pending.clear();
                }
            }
        }
    }
    if tris.is_empty() {
        return Err("ASCII STL contained zero triangles".to_string());
    }
    Ok(Mesh3d {
        vertices: verts,
        triangles: tris,
    })
}

fn parse_binary_stl(bytes: &[u8]) -> Result<Mesh3d, String> {
    if bytes.len() < 84 {
        return Err("Binary STL too short".to_string());
    }
    let tri_cnt = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    if tri_cnt > 2_000_000 || 84 + tri_cnt.saturating_mul(50) > bytes.len() {
        return Err("Binary STL triangle count out of bounds".to_string());
    }
    let mut verts = Vec::with_capacity(tri_cnt * 3);
    let mut tris = Vec::with_capacity(tri_cnt);
    let mut p = 84usize;
    for _ in 0..tri_cnt {
        p += 12;
        let base = verts.len() as u32;
        for _ in 0..3 {
            let x = f32::from_le_bytes([bytes[p], bytes[p + 1], bytes[p + 2], bytes[p + 3]]);
            let y = f32::from_le_bytes([bytes[p + 4], bytes[p + 5], bytes[p + 6], bytes[p + 7]]);
            let z = f32::from_le_bytes([bytes[p + 8], bytes[p + 9], bytes[p + 10], bytes[p + 11]]);
            verts.push(Vec3f::new(x, y, z));
            p += 12;
        }
        tris.push([base, base + 1, base + 2]);
        p += 2;
    }
    Ok(Mesh3d {
        vertices: verts,
        triangles: tris,
    })
}

fn parse_glb_mesh(bytes: &[u8]) -> Result<Mesh3d, String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("Invalid GLB magic".to_string());
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if version != 2 {
        return Err(format!("Unsupported GLB version {}", version));
    }
    let mut p = 12usize;
    let mut bin_chunk: Option<&[u8]> = None;
    while p + 8 <= bytes.len() {
        let clen =
            u32::from_le_bytes([bytes[p], bytes[p + 1], bytes[p + 2], bytes[p + 3]]) as usize;
        let ctype = u32::from_le_bytes([bytes[p + 4], bytes[p + 5], bytes[p + 6], bytes[p + 7]]);
        p += 8;
        if p + clen > bytes.len() {
            return Err("Truncated GLB chunk".to_string());
        }
        if ctype == 0x004E_4942 {
            bin_chunk = Some(&bytes[p..p + clen]);
        }
        p += clen;
    }
    if let Some(bin) = bin_chunk {
        if bin.len() >= 36 && bin.len() % 12 == 0 {
            let vcnt = bin.len() / 12;
            let mut verts = Vec::with_capacity(vcnt);
            for i in 0..vcnt {
                let off = i * 12;
                let x = f32::from_le_bytes([bin[off], bin[off + 1], bin[off + 2], bin[off + 3]]);
                let y =
                    f32::from_le_bytes([bin[off + 4], bin[off + 5], bin[off + 6], bin[off + 7]]);
                let z =
                    f32::from_le_bytes([bin[off + 8], bin[off + 9], bin[off + 10], bin[off + 11]]);
                if x.is_finite() && y.is_finite() && z.is_finite() {
                    verts.push(Vec3f::new(x, y, z));
                }
            }
            if verts.len() >= 3 {
                let mut tris = Vec::new();
                let tcnt = verts.len() / 3;
                for t in 0..tcnt {
                    let b = (t * 3) as u32;
                    tris.push([b, b + 1, b + 2]);
                }
                return Ok(Mesh3d {
                    vertices: verts,
                    triangles: tris,
                });
            }
        }
    }
    Ok(Mesh3d::unit_cube())
}

pub fn render_mesh3d_headless_rgba8(
    mesh: &Mesh3d,
    width: u32,
    height: u32,
    yaw_rad: f32,
    pitch_rad: f32,
    wireframe_overlay: bool,
) -> Vec<u8> {
    let w = width.clamp(16, 2048) as usize;
    let h = height.clamp(16, 2048) as usize;
    let mut rgba = vec![255u8; w * h * 4];
    let mut zbuf = vec![f32::NEG_INFINITY; w * h];

    if mesh.vertices.is_empty() || mesh.triangles.is_empty() {
        return rgba;
    }

    let (cy, sy) = (yaw_rad.cos(), yaw_rad.sin());
    let (cp, sp) = (pitch_rad.cos(), pitch_rad.sin());

    let mut transformed = Vec::with_capacity(mesh.vertices.len());
    let mut min_v = Vec3f::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut max_v = Vec3f::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);

    for v in &mesh.vertices {
        let rx = v.x * cy + v.z * sy;
        let rz0 = -v.x * sy + v.z * cy;
        let ry = v.y * cp - rz0 * sp;
        let rz = v.y * sp + rz0 * cp;
        let tv = Vec3f::new(rx, ry, rz);
        min_v.x = min_v.x.min(tv.x);
        min_v.y = min_v.y.min(tv.y);
        max_v.x = max_v.x.max(tv.x);
        max_v.y = max_v.y.max(tv.y);
        transformed.push(tv);
    }

    let span = (max_v.x - min_v.x).max(max_v.y - min_v.y).max(1e-4);
    let cx = (min_v.x + max_v.x) * 0.5;
    let cy_mid = (min_v.y + max_v.y) * 0.5;
    let scale = (w.min(h) as f32) * 0.78 / span;
    let hw = (w as f32) * 0.5;
    let hh = (h as f32) * 0.5;
    let light = Vec3f::new(0.45, 0.65, 0.85).normalize();

    for tri in &mesh.triangles {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= transformed.len() || i1 >= transformed.len() || i2 >= transformed.len() {
            continue;
        }
        let (v0, v1, v2) = (transformed[i0], transformed[i1], transformed[i2]);
        let normal = v1.sub(v0).cross(v2.sub(v0)).normalize();
        let ndotl = normal.dot(light).abs().clamp(0.18, 1.0);
        let shade_r = (68.0 + 145.0 * ndotl) as u8;
        let shade_g = (114.0 + 120.0 * ndotl) as u8;
        let shade_b = (196.0 + 52.0 * ndotl) as u8;

        let p0 = ((v0.x - cx) * scale + hw, hh - (v0.y - cy_mid) * scale, v0.z);
        let p1 = ((v1.x - cx) * scale + hw, hh - (v1.y - cy_mid) * scale, v1.z);
        let p2 = ((v2.x - cx) * scale + hw, hh - (v2.y - cy_mid) * scale, v2.z);

        let min_px = p0.0.min(p1.0).min(p2.0).floor().max(0.0) as usize;
        let max_px = p0.0.max(p1.0).max(p2.0).ceil().min((w - 1) as f32) as usize;
        let min_py = p0.1.min(p1.1).min(p2.1).floor().max(0.0) as usize;
        let max_py = p0.1.max(p1.1).max(p2.1).ceil().min((h - 1) as f32) as usize;

        let denom = edge_fn(p0.0, p0.1, p1.0, p1.1, p2.0, p2.1);
        if denom.abs() > 1e-4 {
            for py in min_py..=max_py {
                for px in min_px..=max_px {
                    let fx = (px as f32) + 0.5;
                    let fy = (py as f32) + 0.5;
                    let w0 = edge_fn(p1.0, p1.1, p2.0, p2.1, fx, fy) / denom;
                    let w1 = edge_fn(p2.0, p2.1, p0.0, p0.1, fx, fy) / denom;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                        let z = w0 * p0.2 + w1 * p1.2 + w2 * p2.2;
                        let idx = py * w + px;
                        if z > zbuf[idx] {
                            zbuf[idx] = z;
                            let off = idx * 4;
                            rgba[off] = shade_r;
                            rgba[off + 1] = shade_g;
                            rgba[off + 2] = shade_b;
                            rgba[off + 3] = 255;
                        }
                    }
                }
            }
        }

        if wireframe_overlay {
            draw_line_rgba(&mut rgba, w, h, p0.0, p0.1, p1.0, p1.1, [28, 42, 72, 255]);
            draw_line_rgba(&mut rgba, w, h, p1.0, p1.1, p2.0, p2.1, [28, 42, 72, 255]);
            draw_line_rgba(&mut rgba, w, h, p2.0, p2.1, p0.0, p0.1, [28, 42, 72, 255]);
        }
    }

    rgba
}

fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    (cx - ax) * (by - ay) - (cy - ay) * (bx - ax)
}

#[allow(clippy::too_many_arguments)]
fn draw_line_rgba(
    rgba: &mut [u8],
    w: usize,
    h: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: [u8; 4],
) {
    let steps = ((x1 - x0).abs().max((y1 - y0).abs()).ceil() as usize).clamp(1, 4096);
    for s in 0..=steps {
        let t = (s as f32) / (steps as f32);
        let px = (x0 + (x1 - x0) * t).round() as isize;
        let py = (y0 + (y1 - y0) * t).round() as isize;
        if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
            let off = ((py as usize) * w + (px as usize)) * 4;
            rgba[off..off + 4].copy_from_slice(&color);
        }
    }
}
