//! PDF 1.7 Vector Path, Gradient, Transparency, Soft-Mask (`/SMask`), and Resource Registry
//! (`ExtGStateRegistry`, `ShadingPatternRegistry`, `PdfPathBuilder`, `SoftMaskGroupSpec`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::shading_gstate::{
    compile_interpolation_function, compile_shading_and_pattern_dicts,
    compile_tiling_pattern_stream, GradientStopRgb, HatchTilingKind, PdfBlendMode, PdfExtGState,
    PdfGradientSpec,
};

/// 2D affine matrix `[a, b, c, d, e, f]` matching PDF `cm` operator semantics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfMatrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Default for PdfMatrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl PdfMatrix {
    /// Identity CTM matrix.
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    /// Creates a translation matrix `(tx, ty)`.
    pub fn translate(tx: f64, ty: f64) -> Self {
        Self {
            e: tx,
            f: ty,
            ..Self::IDENTITY
        }
    }

    /// Creates a scale matrix `(sx, sy)`.
    pub fn scale(sx: f64, sy: f64) -> Self {
        Self {
            a: sx,
            d: sy,
            ..Self::IDENTITY
        }
    }

    /// Creates a counter-clockwise rotation matrix by `angle_rad`.
    pub fn rotate(angle_rad: f64) -> Self {
        let (s, c) = angle_rad.sin_cos();
        Self {
            a: c,
            b: s,
            c: -s,
            d: c,
            e: 0.0,
            f: 0.0,
        }
    }

    /// Concatenates `self * other`.
    #[allow(clippy::should_implement_trait)]
    pub fn mul(self, o: Self) -> Self {
        Self {
            a: self.a * o.a + self.b * o.c,
            b: self.a * o.b + self.b * o.d,
            c: self.c * o.a + self.d * o.c,
            d: self.c * o.b + self.d * o.d,
            e: self.e * o.a + self.f * o.c + o.e,
            f: self.e * o.b + self.f * o.d + o.f,
        }
    }

    /// Formats the matrix as a PDF `cm` operator clause.
    pub fn to_cm_op(self) -> String {
        format!(
            "{:.4} {:.4} {:.4} {:.4} {:.3} {:.3} cm",
            self.a, self.b, self.c, self.d, self.e, self.f
        )
    }
}

/// Parses a 6-digit (`#RRGGBB`) or 8-digit (`#RRGGBBAA`) hex color into `(r, g, b, alpha)`.
pub(crate) fn parse_rgba_hex(hex: &str) -> (f64, f64, f64, f32) {
    let h = hex.trim_start_matches('#');
    if h.len() < 6 {
        return (0.0, 0.0, 0.0, 1.0);
    }
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0) as f64 / 255.0;
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0) as f64 / 255.0;
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0) as f64 / 255.0;
    let a = if h.len() >= 8 {
        u8::from_str_radix(&h[6..8], 16).unwrap_or(255) as f32 / 255.0
    } else {
        1.0
    };
    (r, g, b, a)
}

/// PDF vector path builder supporting lines, cubics, exact quadratic elevation, and elliptical arcs.
#[derive(Debug, Clone, Default)]
pub struct PdfPathBuilder {
    ops: String,
    cur_x: f64,
    cur_y: f64,
    has_current: bool,
}

impl PdfPathBuilder {
    /// Creates an empty vector path builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new subpath at `(x, y)`.
    pub fn move_to(&mut self, x: f64, y: f64) -> &mut Self {
        let _ = write!(self.ops, "{:.3} {:.3} m ", x, y);
        self.cur_x = x;
        self.cur_y = y;
        self.has_current = true;
        self
    }

    /// Appends a straight line segment to `(x, y)`.
    pub fn line_to(&mut self, x: f64, y: f64) -> &mut Self {
        if !self.has_current {
            return self.move_to(x, y);
        }
        let _ = write!(self.ops, "{:.3} {:.3} l ", x, y);
        self.cur_x = x;
        self.cur_y = y;
        self
    }

    /// Appends a cubic Bezier curve `(x1, y1), (x2, y2), (x3, y3)`.
    pub fn cubic_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64) -> &mut Self {
        let _ = write!(
            self.ops,
            "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c ",
            x1, y1, x2, y2, x3, y3
        );
        self.cur_x = x3;
        self.cur_y = y3;
        self.has_current = true;
        self
    }

    /// Elevates a quadratic Bezier `(cx, cy, ex, ey)` exactly into a PDF cubic Bezier.
    pub fn quad_to(&mut self, cx: f64, cy: f64, ex: f64, ey: f64) -> &mut Self {
        let x0 = self.cur_x;
        let y0 = self.cur_y;
        let c1x = x0 + (2.0 / 3.0) * (cx - x0);
        let c1y = y0 + (2.0 / 3.0) * (cy - y0);
        let c2x = ex + (2.0 / 3.0) * (cx - ex);
        let c2y = ey + (2.0 / 3.0) * (cy - ey);
        self.cubic_to(c1x, c1y, c2x, c2y, ex, ey)
    }

    /// Appends an axis-aligned rectangle `(x, y, w, h)`.
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) -> &mut Self {
        let _ = write!(self.ops, "{:.3} {:.3} {:.3} {:.3} re ", x, y, w, h);
        self.cur_x = x;
        self.cur_y = y;
        self.has_current = true;
        self
    }

    /// Appends an elliptical arc centered at `(cx, cy)` with radii `(rx, ry)` from `start_rad` over `sweep_rad`.
    pub(crate) fn elliptical_arc(
        &mut self,
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
        start_rad: f64,
        sweep_rad: f64,
    ) -> &mut Self {
        let segs = ((sweep_rad.abs() / (std::f64::consts::FRAC_PI_2)).ceil() as usize).max(1);
        let step = sweep_rad / (segs as f64);
        let alpha = (4.0 / 3.0) * (step * 0.25).tan();
        let mut theta = start_rad;
        let sx = cx + rx * theta.cos();
        let sy = cy + ry * theta.sin();
        if !self.has_current {
            self.move_to(sx, sy);
        } else {
            self.line_to(sx, sy);
        }
        for _ in 0..segs {
            let next = theta + step;
            let (s0, c0) = theta.sin_cos();
            let (s1, c1) = next.sin_cos();
            let p1x = cx + rx * (c0 - alpha * s0);
            let p1y = cy + ry * (s0 + alpha * c0);
            let p2x = cx + rx * (c1 + alpha * s1);
            let p2y = cy + ry * (s1 - alpha * c1);
            let p3x = cx + rx * c1;
            let p3y = cy + ry * s1;
            self.cubic_to(p1x, p1y, p2x, p2y, p3x, p3y);
            theta = next;
        }
        self
    }

    /// Appends a full circle centered at `(cx, cy)` with radius `r`.
    pub fn circle(&mut self, cx: f64, cy: f64, r: f64) -> &mut Self {
        self.elliptical_arc(cx, cy, r, r, 0.0, std::f64::consts::TAU)
            .close()
    }

    /// Appends a regular `sides`-gon inscribed in `(cx, cy, radius)`.
    pub fn regular_polygon(&mut self, cx: f64, cy: f64, radius: f64, sides: usize) -> &mut Self {
        let n = sides.max(3);
        for i in 0..n {
            let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * (i as f64) / (n as f64);
            let x = cx + radius * a.cos();
            let y = cy + radius * a.sin();
            if i == 0 {
                self.move_to(x, y);
            } else {
                self.line_to(x, y);
            }
        }
        self.close()
    }

    /// Closes the current subpath (`h`).
    pub fn close(&mut self) -> &mut Self {
        self.ops.push_str("h ");
        self
    }

    /// Finishes the path with a PDF painting or clipping operator (`f`, `f*`, `S`, `B`, `W n`, `W* n`).
    pub fn finish(&self, paint_op: &str) -> String {
        format!("{}{}", self.ops, paint_op)
    }

    /// Returns the accumulated raw PDF path operators.
    pub fn as_str(&self) -> &str {
        &self.ops
    }
}

/// Soft-mask subtype per ISO 32000-1 Section 11.6.5.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoftMaskKind {
    Alpha,
    Luminosity,
}

impl SoftMaskKind {
    /// Returns the PDF name `/Alpha` or `/Luminosity`.
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Alpha => "/Alpha",
            Self::Luminosity => "/Luminosity",
        }
    }
}

/// Soft-mask transparency group specification compiled into a Form XObject + `/SMask` dictionary.
#[derive(Debug, Clone, PartialEq)]
pub struct SoftMaskGroupSpec {
    pub kind: SoftMaskKind,
    pub bbox_pt: [f64; 4],
    pub backdrop_gray: Option<f32>,
    pub isolated: bool,
    pub knockout: bool,
    pub mask_content_stream: Vec<u8>,
}

impl SoftMaskGroupSpec {
    /// Compiles the transparency group Form XObject and `/SMask` dictionary objects.
    pub fn compile_objects(&self, form_obj_id: u32, smask_obj_id: u32) -> [(u32, Vec<u8>); 2] {
        let [x0, y0, x1, y1] = self.bbox_pt;
        let form_hdr = format!(
            "<< /Type /XObject /Subtype /Form /FormType 1 /BBox [{:.3} {:.3} {:.3} {:.3}] /Group << /Type /Group /S /Transparency /CS /DeviceGray /I {} /K {} >> /Resources << >> /Length {} >>\nstream\n",
            x0,
            y0,
            x1,
            y1,
            if self.isolated { "true" } else { "false" },
            if self.knockout { "true" } else { "false" },
            self.mask_content_stream.len()
        );
        let mut form_buf = Vec::with_capacity(form_hdr.len() + self.mask_content_stream.len() + 16);
        form_buf.extend_from_slice(form_hdr.as_bytes());
        form_buf.extend_from_slice(&self.mask_content_stream);
        form_buf.extend_from_slice(b"\nendstream");

        let bc_clause = match self.backdrop_gray {
            Some(g) => format!(" /BC [{:.4}]", g.clamp(0.0, 1.0)),
            None => String::new(),
        };
        let smask_dict = format!(
            "<< /Type /Mask /S {} /G {} 0 R{} >>",
            self.kind.pdf_name(),
            form_obj_id,
            bc_clause
        );
        [
            (form_obj_id, form_buf),
            (smask_obj_id, smask_dict.into_bytes()),
        ]
    }
}

/// Deduplicated registry of `/ExtGState` dictionaries (including optional `/SMask` references).
#[derive(Debug, Clone, Default)]
pub struct ExtGStateRegistry {
    entries: Vec<(String, Vec<u8>)>,
    key_to_name: BTreeMap<String, String>,
}

impl ExtGStateRegistry {
    /// Creates an empty `/ExtGState` registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a `PdfExtGState` and returns its PDF resource name (e.g. `"GS0"`).
    pub(crate) fn register_state(&mut self, gs: &PdfExtGState) -> String {
        let dict = gs.to_pdf_dict_bytes();
        self.register_raw_dict(dict)
    }

    /// Registers an alpha-only fill/stroke state with normal blend mode.
    pub fn register_alpha(&mut self, fill_alpha: f32, stroke_alpha: f32) -> String {
        let gs = PdfExtGState::with_alpha(fill_alpha, stroke_alpha);
        self.register_state(&gs)
    }

    /// Registers a blend mode and alpha state.
    pub fn register_blend(
        &mut self,
        mode: PdfBlendMode,
        fill_alpha: f32,
        stroke_alpha: f32,
    ) -> String {
        let mut gs = PdfExtGState::with_alpha(fill_alpha, stroke_alpha);
        gs.blend_mode = mode;
        self.register_state(&gs)
    }

    /// Registers an `/ExtGState` bound to an already-allocated `/SMask` object ID.
    pub fn register_with_smask(&mut self, gs: &PdfExtGState, smask_obj_id: u32) -> String {
        let mut base = String::from_utf8_lossy(&gs.to_pdf_dict_bytes()).into_owned();
        if let Some(pos) = base.rfind(">>") {
            base.insert_str(pos, &format!(" /SMask {} 0 R ", smask_obj_id));
        }
        self.register_raw_dict(base.into_bytes())
    }

    fn register_raw_dict(&mut self, dict_bytes: Vec<u8>) -> String {
        let key = String::from_utf8_lossy(&dict_bytes).into_owned();
        if let Some(existing) = self.key_to_name.get(&key) {
            return existing.clone();
        }
        let name = format!("GS{}", self.entries.len());
        self.entries.push((name.clone(), dict_bytes));
        self.key_to_name.insert(key, name.clone());
        name
    }

    /// Returns true if no `/ExtGState` entries were registered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns all `(resource_name, dict_bytes)` pairs in insertion order.
    pub fn entries(&self) -> &[(String, Vec<u8>)] {
        &self.entries
    }
}

/// Compiled shading and pattern objects ready to insert into the PDF object table.
#[derive(Debug, Clone, Default)]
pub struct CompiledShadingPatternBundle {
    pub objects: Vec<(u32, Vec<u8>)>,
    pub shading_resources: Vec<(String, u32)>,
    pub pattern_resources: Vec<(String, u32)>,
}

/// Resamples gradient stops with linear sRGB midpoint clamping and guaranteed endpoints `[0.0, 1.0]`.
pub fn normalize_gradient_stops(stops: &[GradientStopRgb]) -> Vec<GradientStopRgb> {
    if stops.is_empty() {
        return vec![
            GradientStopRgb {
                offset: 0.0,
                rgb: [0.0, 0.0, 0.0],
            },
            GradientStopRgb {
                offset: 1.0,
                rgb: [1.0, 1.0, 1.0],
            },
        ];
    }
    let mut out = stops.to_vec();
    out.sort_by(|a, b| {
        a.offset
            .partial_cmp(&b.offset)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for s in &mut out {
        s.offset = s.offset.clamp(0.0, 1.0);
    }
    if out[0].offset > 0.0001 {
        let first = out[0].rgb;
        out.insert(
            0,
            GradientStopRgb {
                offset: 0.0,
                rgb: first,
            },
        );
    }
    if let Some(last) = out.last().copied() {
        if last.offset < 0.9999 {
            out.push(GradientStopRgb {
                offset: 1.0,
                rgb: last.rgb,
            });
        }
    }
    if out.len() == 1 {
        out.push(GradientStopRgb {
            offset: 1.0,
            rgb: out[0].rgb,
        });
    }
    out
}

/// Samples a normalized gradient stop list at parameter `t` in `[0.0, 1.0]`.
pub fn sample_gradient_rgb(stops: &[GradientStopRgb], t: f32) -> [f32; 3] {
    let norm = normalize_gradient_stops(stops);
    let tc = t.clamp(0.0, 1.0);
    for w in norm.windows(2) {
        if tc >= w[0].offset && tc <= w[1].offset {
            let span = (w[1].offset - w[0].offset).max(1e-6);
            let f = (tc - w[0].offset) / span;
            return [
                w[0].rgb[0] + (w[1].rgb[0] - w[0].rgb[0]) * f,
                w[0].rgb[1] + (w[1].rgb[1] - w[0].rgb[1]) * f,
                w[0].rgb[2] + (w[1].rgb[2] - w[0].rgb[2]) * f,
            ];
        }
    }
    norm[norm.len() - 1].rgb
}

pub type HatchTilingSpec = (HatchTilingKind, f64, [f32; 3], Option<[f32; 3]>);

/// Compiles gradients and tiling patterns into PDF objects and `/Shading` + `/Pattern` resources.
pub(crate) fn compile_shading_and_tiling_resources(
    gradients: &[PdfGradientSpec],
    tilings: &[HatchTilingSpec],
    first_free_id: u32,
) -> Result<CompiledShadingPatternBundle, crate::PdfError> {
    compile_shading_and_tiling_resources_inner(gradients, tilings, first_free_id)
        .map_err(crate::PdfError::from)
}

fn compile_shading_and_tiling_resources_inner(
    gradients: &[PdfGradientSpec],
    tilings: &[HatchTilingSpec],
    first_free_id: u32,
) -> Result<CompiledShadingPatternBundle, String> {
    let mut bundle = CompiledShadingPatternBundle::default();
    let mut next_id = first_free_id;
    for (idx, grad) in gradients.iter().enumerate() {
        let stops = extract_gradient_stops(grad);
        let norm_stops = normalize_gradient_stops(stops);
        let func_bytes = compile_interpolation_function(&norm_stops)?;
        let func_id = next_id;
        let sh_id = next_id + 1;
        let pat_id = next_id + 2;
        next_id += 3;
        let (sh_bytes, pat_bytes) = compile_shading_and_pattern_dicts(grad, func_id, sh_id);
        bundle.objects.push((func_id, func_bytes));
        bundle.objects.push((sh_id, sh_bytes));
        bundle.objects.push((pat_id, pat_bytes));
        bundle.shading_resources.push((format!("Sh{}", idx), sh_id));
        bundle.pattern_resources.push((format!("P{}", idx), pat_id));
    }
    let pat_base = bundle.pattern_resources.len();
    for (i, &(kind, step, fg, bg)) in tilings.iter().enumerate() {
        let tid = next_id;
        next_id += 1;
        let stream = compile_tiling_pattern_stream(kind, step, fg, bg, 0.75);
        bundle.objects.push((tid, stream));
        bundle
            .pattern_resources
            .push((format!("P{}", pat_base + i), tid));
    }
    Ok(bundle)
}

fn extract_gradient_stops(spec: &PdfGradientSpec) -> &[GradientStopRgb] {
    match spec {
        PdfGradientSpec::LinearAxial { stops, .. }
        | PdfGradientSpec::RadialConcentric { stops, .. } => stops,
    }
}

/// Formats `/ExtGState << ... >>`, `/Shading << ... >>`, `/Pattern << ... >>` resource fragments.
pub(crate) fn format_graphics_resource_clauses(
    ext_gstates: &[(String, u32)],
    shadings: &[(String, u32)],
    patterns: &[(String, u32)],
    color_spaces: &[(String, u32)],
) -> String {
    let mut out = String::new();
    append_res_subdict(&mut out, "/ExtGState", ext_gstates);
    append_res_subdict(&mut out, "/Shading", shadings);
    append_res_subdict(&mut out, "/Pattern", patterns);
    append_res_subdict(&mut out, "/ColorSpace", color_spaces);
    out
}

fn append_res_subdict(out: &mut String, key: &str, items: &[(String, u32)]) {
    if items.is_empty() {
        return;
    }
    let _ = write!(out, " {} <<", key);
    for (name, oid) in items {
        let _ = write!(out, " /{} {} 0 R", name, oid);
    }
    out.push_str(" >>");
}

/// Vertex for a PDF Type 4 Free-Form Gouraud-Shaded Triangle Mesh (`/ShadingType 4`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GouraudMeshVertex {
    pub edge_flag: u8,
    pub x_pt: f64,
    pub y_pt: f64,
    pub rgb: [f32; 3],
}

/// Compiles a PDF Type 4 Free-Form Gouraud-Shaded Triangle Mesh stream object (`/ShadingType 4`).
pub fn compile_gouraud_mesh_shading(
    vertices: &[GouraudMeshVertex],
    bbox: [f64; 4],
) -> Result<Vec<u8>, crate::PdfError> {
    compile_gouraud_mesh_shading_inner(vertices, bbox).map_err(crate::PdfError::from)
}

fn compile_gouraud_mesh_shading_inner(
    vertices: &[GouraudMeshVertex],
    bbox: [f64; 4],
) -> Result<Vec<u8>, String> {
    if vertices.len() < 3 {
        return Err(String::from(
            "Type 4 Gouraud mesh requires at least 3 vertices",
        ));
    }
    let [xmin, ymin, xmax, ymax] = bbox;
    let dx = (xmax - xmin).max(1e-3);
    let dy = (ymax - ymin).max(1e-3);
    let mut payload = Vec::with_capacity(vertices.len() * 8);
    for v in vertices {
        payload.push(v.edge_flag.min(2));
        let qx = (((v.x_pt - xmin) / dx).clamp(0.0, 1.0) * 65535.0).round() as u16;
        let qy = (((v.y_pt - ymin) / dy).clamp(0.0, 1.0) * 65535.0).round() as u16;
        payload.extend_from_slice(&qx.to_be_bytes());
        payload.extend_from_slice(&qy.to_be_bytes());
        for ch in v.rgb {
            payload.push((ch.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    let hdr = format!(
        "<< /ShadingType 4 /ColorSpace /DeviceRGB /BitsPerCoordinate 16 /BitsPerComponent 8 /BitsPerFlag 8 /Decode [{:.3} {:.3} {:.3} {:.3} 0 1 0 1 0 1] /Length {} >>\nstream\n",
        xmin, xmax, ymin, ymax, payload.len()
    );
    let mut out = Vec::with_capacity(hdr.len() + payload.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(b"\nendstream");
    Ok(out)
}

/// Coons patch specification (12 boundary cubic points + 4 corner RGB colors) for `/ShadingType 6`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoonsPatchSpec {
    pub flag: u8,
    pub points_pt: [(f64, f64); 12],
    pub corner_rgb: [[f32; 3]; 4],
}

/// Compiles a PDF Type 6 Coons Patch Mesh stream object (`/ShadingType 6`).
pub fn compile_coons_patch_shading(
    patches: &[CoonsPatchSpec],
    bbox: [f64; 4],
) -> Result<Vec<u8>, crate::PdfError> {
    compile_coons_patch_shading_inner(patches, bbox).map_err(crate::PdfError::from)
}

fn compile_coons_patch_shading_inner(
    patches: &[CoonsPatchSpec],
    bbox: [f64; 4],
) -> Result<Vec<u8>, String> {
    if patches.is_empty() {
        return Err(String::from("Type 6 Coons mesh requires at least 1 patch"));
    }
    let [xmin, ymin, xmax, ymax] = bbox;
    let dx = (xmax - xmin).max(1e-3);
    let dy = (ymax - ymin).max(1e-3);
    let mut payload = Vec::with_capacity(patches.len() * 61);
    for p in patches {
        encode_coons_patch_record(&mut payload, p, xmin, ymin, dx, dy);
    }
    let hdr = format!(
        "<< /ShadingType 6 /ColorSpace /DeviceRGB /BitsPerCoordinate 16 /BitsPerComponent 8 /BitsPerFlag 8 /Decode [{:.3} {:.3} {:.3} {:.3} 0 1 0 1 0 1] /Length {} >>\nstream\n",
        xmin, xmax, ymin, ymax, payload.len()
    );
    let mut out = Vec::with_capacity(hdr.len() + payload.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(b"\nendstream");
    Ok(out)
}

fn encode_coons_patch_record(
    out: &mut Vec<u8>,
    p: &CoonsPatchSpec,
    xmin: f64,
    ymin: f64,
    dx: f64,
    dy: f64,
) {
    out.push(p.flag.min(3));
    let pt_count = if p.flag == 0 { 12 } else { 8 };
    for &(px, py) in p.points_pt.iter().take(pt_count) {
        let qx = (((px - xmin) / dx).clamp(0.0, 1.0) * 65535.0).round() as u16;
        let qy = (((py - ymin) / dy).clamp(0.0, 1.0) * 65535.0).round() as u16;
        out.extend_from_slice(&qx.to_be_bytes());
        out.extend_from_slice(&qy.to_be_bytes());
    }
    let col_count = if p.flag == 0 { 4 } else { 2 };
    for c in p.corner_rgb.iter().take(col_count) {
        for ch in *c {
            out.push((ch.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
}

/// Transparency Group Form XObject builder (`/Group << /S /Transparency ... >>`).
#[derive(Debug, Clone, PartialEq)]
pub struct TransparencyGroupXObject {
    pub bbox_pt: [f64; 4],
    pub color_space: &'static str,
    pub isolated: bool,
    pub knockout: bool,
    pub matrix: PdfMatrix,
    pub content: Vec<u8>,
}

impl TransparencyGroupXObject {
    /// Compiles the transparency group Form XObject indirect object body.
    pub fn to_pdf_stream_bytes(&self) -> Vec<u8> {
        let [x0, y0, x1, y1] = self.bbox_pt;
        let m = self.matrix;
        let hdr = format!(
            "<< /Type /XObject /Subtype /Form /FormType 1 /BBox [{:.3} {:.3} {:.3} {:.3}] /Matrix [{:.4} {:.4} {:.4} {:.4} {:.3} {:.3}] /Group << /Type /Group /S /Transparency /CS {} /I {} /K {} >> /Resources << >> /Length {} >>\nstream\n",
            x0,
            y0,
            x1,
            y1,
            m.a,
            m.b,
            m.c,
            m.d,
            m.e,
            m.f,
            self.color_space,
            if self.isolated { "true" } else { "false" },
            if self.knockout { "true" } else { "false" },
            self.content.len()
        );
        let mut out = Vec::with_capacity(hdr.len() + self.content.len() + 16);
        out.extend_from_slice(hdr.as_bytes());
        out.extend_from_slice(&self.content);
        out.extend_from_slice(b"\nendstream");
        out
    }
}

/// Compiles a transformed Type 1 tiling pattern with custom `PdfMatrix` and arbitrary draw ops.
pub fn compile_matrix_tiling_pattern(
    bbox_pt: [f64; 4],
    x_step: f64,
    y_step: f64,
    matrix: PdfMatrix,
    body_ops: &[u8],
) -> Vec<u8> {
    let [x0, y0, x1, y1] = bbox_pt;
    let hdr = format!(
        "<< /Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [{:.3} {:.3} {:.3} {:.3}] /XStep {:.3} /YStep {:.3} /Matrix [{:.4} {:.4} {:.4} {:.4} {:.3} {:.3}] /Resources << >> /Length {} >>\nstream\n",
        x0,
        y0,
        x1,
        y1,
        x_step.max(1.0),
        y_step.max(1.0),
        matrix.a,
        matrix.b,
        matrix.c,
        matrix.d,
        matrix.e,
        matrix.f,
        body_ops.len()
    );
    let mut out = Vec::with_capacity(hdr.len() + body_ops.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(body_ops);
    out.extend_from_slice(b"\nendstream");
    out
}
