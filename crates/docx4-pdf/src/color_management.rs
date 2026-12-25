//! PDF Color Management: Full ICC v2.1 sRGB Profile Builder (10 required tags with 256-entry
//! `curv` transfer LUT), `/OutputIntents` (`/GTS_PDFA1`, `/GTS_PDFX`), CIE XYZ/Lab/CMYK
//! color conversions, `/CalRGB`, `/Lab`, `/Separation`, and `/DeviceN` compilers.

use std::fmt::Write as _;

use crate::colorspace_halftone::PdfColorSpaceSpec;

/// Standard PDF OutputIntent subtype per ISO 19005-2 and ISO 15930-7.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputIntentSubtype {
    PdfA1,
    PdfX,
    PdfE1,
}

impl OutputIntentSubtype {
    /// Returns the PDF `/S` name for this output intent.
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::PdfA1 => "/GTS_PDFA1",
            Self::PdfX => "/GTS_PDFX",
            Self::PdfE1 => "/ISO_PDFE1",
        }
    }
}

/// OutputIntent configuration compiled into a `/Catalog /OutputIntents` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfOutputIntentSpec {
    pub subtype: OutputIntentSubtype,
    pub condition_identifier: String,
    pub registry_name: String,
    pub info: String,
}

impl PdfOutputIntentSpec {
    /// Standard sRGB IEC61966-2.1 output intent for PDF/A-2b and PDF/A-2u.
    pub(crate) fn srgb_pdfa() -> Self {
        Self {
            subtype: OutputIntentSubtype::PdfA1,
            condition_identifier: String::from("sRGB IEC61966-2.1"),
            registry_name: String::from("http://www.color.org"),
            info: String::from("sRGB IEC61966-2.1"),
        }
    }

    /// Standard sRGB output intent for PDF/X workflows.
    pub fn srgb_pdfx() -> Self {
        Self {
            subtype: OutputIntentSubtype::PdfX,
            condition_identifier: String::from("sRGB IEC61966-2.1"),
            registry_name: String::from("http://www.color.org"),
            info: String::from("sRGB IEC61966-2.1"),
        }
    }

    /// Formats the `/OutputIntent` dictionary referencing `profile_obj_id`.
    pub fn to_pdf_dict_bytes(&self, profile_obj_id: u32) -> Vec<u8> {
        format!(
            "<< /Type /OutputIntent /S {} /OutputConditionIdentifier ({}) /RegistryName ({}) /Info ({}) /DestOutputProfile {} 0 R >>",
            self.subtype.pdf_name(),
            self.condition_identifier,
            self.registry_name,
            self.info,
            profile_obj_id
        )
        .into_bytes()
    }
}

/// Builds a complete ICC v2.1 sRGB IEC61966-2.1 profile containing all 10 required tags:
/// `desc`, `cprt`, `wtpt`, `bkpt`, `rXYZ`, `gXYZ`, `bXYZ`, `rTRC`, `gTRC`, `bTRC`.
pub fn build_full_srgb_icc_v2_profile() -> Vec<u8> {
    let trc = build_srgb_curv_256_tag();
    let tags: [([u8; 4], Vec<u8>); 10] = [
        (*b"desc", build_icc_desc_tag("sRGB IEC61966-2.1")),
        (*b"cprt", build_icc_text_tag("Pure-Rust sRGB Profile")),
        (*b"wtpt", build_icc_xyz_tag(0.9642, 1.0000, 0.8249)),
        (*b"bkpt", build_icc_xyz_tag(0.0, 0.0, 0.0)),
        (*b"rXYZ", build_icc_xyz_tag(0.43607, 0.22249, 0.01392)),
        (*b"gXYZ", build_icc_xyz_tag(0.38515, 0.71687, 0.09708)),
        (*b"bXYZ", build_icc_xyz_tag(0.14307, 0.06061, 0.71410)),
        (*b"rTRC", trc.clone()),
        (*b"gTRC", trc.clone()),
        (*b"bTRC", trc),
    ];
    assemble_icc_v2_profile(&tags)
}

fn assemble_icc_v2_profile(tags: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let dir_len = 4 + tags.len() * 12;
    let data_off = (128 + dir_len + 3) & !3;
    let mut payload = Vec::new();
    let mut records = Vec::with_capacity(tags.len());
    for (sig, bytes) in tags {
        let off = (data_off + payload.len()) as u32;
        records.push((*sig, off, bytes.len() as u32));
        payload.extend_from_slice(bytes);
        while payload.len() % 4 != 0 {
            payload.push(0);
        }
    }
    let total_size = (data_off + payload.len()) as u32;
    let mut icc = build_icc_v2_header(total_size, data_off);
    icc[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
    for (i, &(sig, off, len)) in records.iter().enumerate() {
        let p = 132 + i * 12;
        icc[p..p + 4].copy_from_slice(&sig);
        icc[p + 4..p + 8].copy_from_slice(&off.to_be_bytes());
        icc[p + 8..p + 12].copy_from_slice(&len.to_be_bytes());
    }
    icc.extend_from_slice(&payload);
    icc
}

fn build_icc_v2_header(total_size: u32, prefix_len: usize) -> Vec<u8> {
    let mut icc = vec![0u8; prefix_len];
    icc[0..4].copy_from_slice(&total_size.to_be_bytes());
    icc[8..12].copy_from_slice(&0x0210_0000u32.to_be_bytes());
    icc[12..16].copy_from_slice(b"mntr");
    icc[16..20].copy_from_slice(b"RGB ");
    icc[20..24].copy_from_slice(b"XYZ ");
    icc[24..26].copy_from_slice(&2026u16.to_be_bytes());
    icc[26..28].copy_from_slice(&12u16.to_be_bytes());
    icc[28..30].copy_from_slice(&25u16.to_be_bytes());
    icc[36..40].copy_from_slice(b"acsp");
    icc[40..44].copy_from_slice(b"APPL");
    icc[68..72].copy_from_slice(&0x0000_F6D6u32.to_be_bytes());
    icc[72..76].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    icc[76..80].copy_from_slice(&0x0000_D32Du32.to_be_bytes());
    icc
}

fn build_srgb_curv_256_tag() -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + 256 * 2);
    out.extend_from_slice(b"curv");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&256u32.to_be_bytes());
    for i in 0..256u32 {
        let s = (i as f64) / 255.0;
        let lin = srgb_channel_to_linear(s);
        let q = (lin * 65535.0).round().clamp(0.0, 65535.0) as u16;
        out.extend_from_slice(&q.to_be_bytes());
    }
    out
}

fn build_icc_desc_tag(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(90 + s.len());
    out.extend_from_slice(b"desc");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&((s.len() + 1) as u32).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
    out.push(0);
    out.extend_from_slice(&[0u8; 79]);
    out
}

fn build_icc_text_tag(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(9 + s.len());
    out.extend_from_slice(b"text");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(s.as_bytes());
    out.push(0);
    out
}

fn build_icc_xyz_tag(x: f64, y: f64, z: f64) -> Vec<u8> {
    let to_s15f16 = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    let mut out = Vec::with_capacity(20);
    out.extend_from_slice(b"XYZ ");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&to_s15f16(x));
    out.extend_from_slice(&to_s15f16(y));
    out.extend_from_slice(&to_s15f16(z));
    out
}

/// Validates structural invariants of an ICC v2/v4 profile buffer.
pub fn validate_icc_profile(icc: &[u8]) -> Result<usize, crate::PdfError> {
    validate_icc_profile_inner(icc).map_err(crate::PdfError::from)
}

fn validate_icc_profile_inner(icc: &[u8]) -> Result<usize, String> {
    if icc.len() < 132 {
        return Err(String::from("ICC profile shorter than 132-byte header"));
    }
    let declared_size = u32::from_be_bytes([icc[0], icc[1], icc[2], icc[3]]) as usize;
    if declared_size != icc.len() {
        return Err(format!(
            "ICC profile size mismatch: header {} vs actual {}",
            declared_size,
            icc.len()
        ));
    }
    if &icc[36..40] != b"acsp" {
        return Err(String::from("ICC profile missing 'acsp' magic signature"));
    }
    let tag_count = u32::from_be_bytes([icc[128], icc[129], icc[130], icc[131]]) as usize;
    if 132 + tag_count * 12 > icc.len() {
        return Err(String::from("ICC tag table truncated"));
    }
    for i in 0..tag_count {
        let p = 132 + i * 12;
        let off = u32::from_be_bytes([icc[p + 4], icc[p + 5], icc[p + 6], icc[p + 7]]) as usize;
        let len = u32::from_be_bytes([icc[p + 8], icc[p + 9], icc[p + 10], icc[p + 11]]) as usize;
        if off.checked_add(len).map(|e| e > icc.len()).unwrap_or(true) {
            return Err(String::from("ICC tag payload exceeds profile bounds"));
        }
    }
    Ok(tag_count)
}

/// Converts a single sRGB channel `[0.0, 1.0]` to linear light `[0.0, 1.0]`.
#[inline]
pub(crate) fn srgb_channel_to_linear(c: f64) -> f64 {
    let v = c.clamp(0.0, 1.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a single linear light channel `[0.0, 1.0]` back to sRGB `[0.0, 1.0]`.
#[inline]
pub(crate) fn linear_channel_to_srgb(c: f64) -> f64 {
    let v = c.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Converts sRGB `[r, g, b]` to CIE XYZ (D65 illuminant).
pub(crate) fn srgb_to_xyz_d65(rgb: [f64; 3]) -> [f64; 3] {
    let r = srgb_channel_to_linear(rgb[0]);
    let g = srgb_channel_to_linear(rgb[1]);
    let b = srgb_channel_to_linear(rgb[2]);
    [
        0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b,
        0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b,
        0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b,
    ]
}

/// Adapts CIE XYZ from D65 to D50 using the Bradford chromatic adaptation matrix.
pub(crate) fn xyz_d65_to_d50_bradford(xyz: [f64; 3]) -> [f64; 3] {
    [
        1.047_811_2 * xyz[0] + 0.022_886_6 * xyz[1] - 0.050_127_0 * xyz[2],
        0.029_542_4 * xyz[0] + 0.990_484_4 * xyz[1] - 0.017_049_1 * xyz[2],
        -0.009_234_5 * xyz[0] + 0.015_043_6 * xyz[1] + 0.752_131_6 * xyz[2],
    ]
}

/// Converts CIE XYZ (D50) to CIE `L*a*b*`.
pub(crate) fn xyz_d50_to_lab(xyz: [f64; 3]) -> [f64; 3] {
    let f = |t: f64| {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + (16.0 / 116.0)
        }
    };
    let fx = f(xyz[0] / 0.9642);
    let fy = f(xyz[1] / 1.0000);
    let fz = f(xyz[2] / 0.8249);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Converts sRGB `[r, g, b]` to CIE `L*a*b*` (D50).
pub fn srgb_to_lab_d50(rgb: [f64; 3]) -> [f64; 3] {
    xyz_d50_to_lab(xyz_d65_to_d50_bradford(srgb_to_xyz_d65(rgb)))
}

/// Converts sRGB `[r, g, b]` to DeviceCMYK `[c, m, y, k]` with configurable GCR strength `[0.0, 1.0]`.
pub fn srgb_to_cmyk_gcr(rgb: [f64; 3], gcr_strength: f64) -> [f64; 4] {
    let c0 = 1.0 - rgb[0].clamp(0.0, 1.0);
    let m0 = 1.0 - rgb[1].clamp(0.0, 1.0);
    let y0 = 1.0 - rgb[2].clamp(0.0, 1.0);
    let min_cmy = c0.min(m0).min(y0);
    let k = min_cmy * gcr_strength.clamp(0.0, 1.0);
    if k >= 0.9999 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let denom = 1.0 - k;
    [
        ((c0 - k) / denom).clamp(0.0, 1.0),
        ((m0 - k) / denom).clamp(0.0, 1.0),
        ((y0 - k) / denom).clamp(0.0, 1.0),
        k.clamp(0.0, 1.0),
    ]
}

/// Builds a PDF `/ICCBased` color space array referencing an ICC profile stream object ID.
pub fn format_icc_based_cs_array(profile_obj_id: u32) -> Vec<u8> {
    format!("[/ICCBased {} 0 R]", profile_obj_id).into_bytes()
}

/// Builds a `/DeviceN` multi-ink spot color space with a Type 4 PostScript tint transform.
pub fn compile_devicen_spot_colorspace(
    inks: &[(&str, [f32; 4])],
) -> Result<Vec<u8>, crate::PdfError> {
    if inks.is_empty() || inks.len() > 8 {
        return Err(crate::PdfError::from("DeviceN requires 1..=8 spot inks"));
    }
    let mut names = String::from("[");
    let mut domain = String::from("[");
    for (i, (raw_name, _)) in inks.iter().enumerate() {
        if i > 0 {
            names.push(' ');
            domain.push(' ');
        }
        let clean: String = raw_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let nm = if clean.is_empty() {
            "Ink"
        } else {
            clean.as_str()
        };
        let _ = write!(names, "/{}", nm);
        domain.push_str("0.0 1.0");
    }
    names.push(']');
    domain.push(']');

    let ps = build_devicen_ps_tint_function(inks);
    let func_stream = format!(
        "<< /FunctionType 4 /Domain {} /Range [0.0 1.0 0.0 1.0 0.0 1.0 0.0 1.0] /Length {} >>\nstream\n{}\nendstream",
        domain,
        ps.len(),
        ps
    );
    Ok(format!("[/DeviceN {} /DeviceCMYK {}]", names, func_stream).into_bytes())
}

fn build_devicen_ps_tint_function(inks: &[(&str, [f32; 4])]) -> String {
    let mut ps = String::from("{ ");
    let n = inks.len();
    for ch in 0..4 {
        ps.push_str("0.0 ");
        for (i, &(_, cmyk)) in inks.iter().enumerate() {
            let stack_depth = n - i + ch;
            let _ = write!(
                ps,
                "{} index {:.4} mul add ",
                stack_depth,
                cmyk[ch].clamp(0.0, 1.0)
            );
        }
        ps.push_str("dup 1.0 gt { pop 1.0 } if ");
    }
    let _ = write!(ps, "{} 4 roll ", n + 4);
    for _ in 0..n {
        ps.push_str("pop ");
    }
    ps.push('}');
    ps
}

pub type CompiledColorSpaces = (Vec<(u32, Vec<u8>)>, Vec<(String, u32)>);

/// Compiles custom `PdfColorSpaceSpec` entries into indirect objects and `/ColorSpace` map entries.
pub(crate) fn compile_custom_color_spaces(
    specs: &[(String, PdfColorSpaceSpec)],
    first_free_id: u32,
) -> CompiledColorSpaces {
    let mut objects = Vec::with_capacity(specs.len());
    let mut resources = Vec::with_capacity(specs.len());
    for (i, (name, spec)) in specs.iter().enumerate() {
        let oid = first_free_id + (i as u32);
        let clean: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let res_name = if clean.is_empty() {
            format!("CS{}", i)
        } else {
            clean
        };
        objects.push((oid, spec.to_pdf_array_bytes()));
        resources.push((res_name, oid));
    }
    (objects, resources)
}

/// Adapts CIE XYZ from D50 back to D65 using the inverse Bradford matrix.
pub(crate) fn xyz_d50_to_d65_bradford(xyz: [f64; 3]) -> [f64; 3] {
    [
        0.955_576_6 * xyz[0] - 0.023_039_3 * xyz[1] + 0.063_163_6 * xyz[2],
        -0.028_289_5 * xyz[0] + 1.009_941_6 * xyz[1] + 0.021_007_7 * xyz[2],
        0.012_298_2 * xyz[0] - 0.020_483_0 * xyz[1] + 1.329_909_8 * xyz[2],
    ]
}

/// Converts CIE XYZ (D65) back to clamped sRGB `[r, g, b]`.
pub(crate) fn xyz_d65_to_srgb(xyz: [f64; 3]) -> [f64; 3] {
    let r = 3.240_454_2 * xyz[0] - 1.537_138_5 * xyz[1] - 0.498_531_4 * xyz[2];
    let g = -0.969_266_0 * xyz[0] + 1.876_010_8 * xyz[1] + 0.041_556_0 * xyz[2];
    let b = 0.055_643_4 * xyz[0] - 0.204_025_9 * xyz[1] + 1.057_225_2 * xyz[2];
    [
        linear_channel_to_srgb(r),
        linear_channel_to_srgb(g),
        linear_channel_to_srgb(b),
    ]
}

/// Converts CIE `L*a*b*` (D50) back to CIE XYZ (D50).
pub(crate) fn lab_to_xyz_d50(lab: [f64; 3]) -> [f64; 3] {
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    let inv = |f: f64| {
        if f > 0.206_893 {
            f * f * f
        } else {
            (f - 16.0 / 116.0) / 7.787
        }
    };
    [inv(fx) * 0.9642, inv(fy) * 1.0000, inv(fz) * 0.8249]
}

/// Converts CIE `L*a*b*` (D50) back to sRGB `[r, g, b]`.
pub fn lab_d50_to_srgb(lab: [f64; 3]) -> [f64; 3] {
    xyz_d65_to_srgb(xyz_d50_to_d65_bradford(lab_to_xyz_d50(lab)))
}

/// Computes CIE76 perceptual color difference `Delta E*ab` between two `L*a*b*` triples.
pub fn delta_e76(lab1: [f64; 3], lab2: [f64; 3]) -> f64 {
    let dl = lab1[0] - lab2[0];
    let da = lab1[1] - lab2[1];
    let db = lab1[2] - lab2[2];
    (dl * dl + da * da + db * db).sqrt()
}

/// Computes CIEDE2000 perceptual color difference between two CIE `L*a*b*` colors.
pub fn delta_e2000(lab1: [f64; 3], lab2: [f64; 3]) -> f64 {
    let (l1, a1, b1) = (lab1[0], lab1[1], lab1[2]);
    let (l2, a2, b2) = (lab2[0], lab2[1], lab2[2]);
    let c1 = (a1 * a1 + b1 * b1).sqrt();
    let c2 = (a2 * a2 + b2 * b2).sqrt();
    let c_bar = 0.5 * (c1 + c2);
    let c_bar7 = c_bar.powi(7);
    let g = 0.5 * (1.0 - (c_bar7 / (c_bar7 + 25.0f64.powi(7))).sqrt());
    let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
    let (c1p, c2p) = ((a1p * a1p + b1 * b1).sqrt(), (a2p * a2p + b2 * b2).sqrt());
    let (h1p, h2p) = (atan2_deg(b1, a1p), atan2_deg(b2, a2p));
    let dlp = l2 - l1;
    let dcp = c2p - c1p;
    let dhp = compute_ciede_dhp(c1p, c2p, h1p, h2p);
    let d_big_hp = 2.0 * (c1p * c2p).sqrt() * (dhp * 0.5).to_radians().sin();
    let lp_bar = 0.5 * (l1 + l2);
    let cp_bar = 0.5 * (c1p + c2p);
    let hp_bar = compute_ciede_hp_bar(c1p, c2p, h1p, h2p);
    finish_ciede2000(dlp, dcp, d_big_hp, lp_bar, cp_bar, hp_bar)
}

fn atan2_deg(y: f64, x: f64) -> f64 {
    if y.abs() < 1e-12 && x.abs() < 1e-12 {
        return 0.0;
    }
    let deg = y.atan2(x).to_degrees();
    if deg < 0.0 {
        deg + 360.0
    } else {
        deg
    }
}

fn compute_ciede_dhp(c1p: f64, c2p: f64, h1p: f64, h2p: f64) -> f64 {
    if c1p * c2p < 1e-12 {
        return 0.0;
    }
    let d = h2p - h1p;
    if d.abs() <= 180.0 {
        d
    } else if d > 180.0 {
        d - 360.0
    } else {
        d + 360.0
    }
}

fn compute_ciede_hp_bar(c1p: f64, c2p: f64, h1p: f64, h2p: f64) -> f64 {
    if c1p * c2p < 1e-12 {
        return h1p + h2p;
    }
    let diff = (h1p - h2p).abs();
    if diff <= 180.0 {
        0.5 * (h1p + h2p)
    } else if h1p + h2p < 360.0 {
        0.5 * (h1p + h2p + 360.0)
    } else {
        0.5 * (h1p + h2p - 360.0)
    }
}

fn finish_ciede2000(
    dlp: f64,
    dcp: f64,
    d_big_hp: f64,
    lp_bar: f64,
    cp_bar: f64,
    hp_bar: f64,
) -> f64 {
    let t = 1.0 - 0.17 * (hp_bar - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hp_bar).to_radians().cos()
        + 0.32 * (3.0 * hp_bar + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hp_bar - 63.0).to_radians().cos();
    let d_theta = 30.0 * (-((hp_bar - 275.0) / 25.0).powi(2)).exp();
    let cp7 = cp_bar.powi(7);
    let rc = 2.0 * (cp7 / (cp7 + 25.0f64.powi(7))).sqrt();
    let lp_m50 = (lp_bar - 50.0).powi(2);
    let sl = 1.0 + (0.015 * lp_m50) / (20.0 + lp_m50).sqrt();
    let sc = 1.0 + 0.045 * cp_bar;
    let sh = 1.0 + 0.015 * cp_bar * t;
    let rt = -(2.0 * d_theta).to_radians().sin() * rc;
    let tl = dlp / sl;
    let tc = dcp / sc;
    let th = d_big_hp / sh;
    (tl * tl + tc * tc + th * th + rt * tc * th).max(0.0).sqrt()
}

/// Summary extracted by parsing an ICC v2/v4 profile binary header and tag table.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedIccProfileSummary {
    pub profile_size: u32,
    pub color_space: [u8; 4],
    pub pcs: [u8; 4],
    pub tag_signatures: Vec<[u8; 4]>,
    pub description: Option<String>,
    pub white_point_xyz: Option<[f64; 3]>,
}

/// Parses an ICC profile header, tag directory, `desc` ASCII string, and `wtpt` XYZ triple.
pub fn parse_icc_profile_summary(icc: &[u8]) -> Result<ParsedIccProfileSummary, crate::PdfError> {
    parse_icc_profile_summary_inner(icc).map_err(crate::PdfError::from)
}

fn parse_icc_profile_summary_inner(icc: &[u8]) -> Result<ParsedIccProfileSummary, String> {
    let tag_cnt = validate_icc_profile(icc)?;
    let profile_size = u32::from_be_bytes([icc[0], icc[1], icc[2], icc[3]]);
    let color_space = [icc[16], icc[17], icc[18], icc[19]];
    let pcs = [icc[20], icc[21], icc[22], icc[23]];
    let mut tag_signatures = Vec::with_capacity(tag_cnt);
    let mut description = None;
    let mut white_point_xyz = None;
    for i in 0..tag_cnt {
        let p = 132 + i * 12;
        let sig = [icc[p], icc[p + 1], icc[p + 2], icc[p + 3]];
        let off = u32::from_be_bytes([icc[p + 4], icc[p + 5], icc[p + 6], icc[p + 7]]) as usize;
        let len = u32::from_be_bytes([icc[p + 8], icc[p + 9], icc[p + 10], icc[p + 11]]) as usize;
        tag_signatures.push(sig);
        if &sig == b"desc" && len >= 12 {
            description = parse_icc_desc_ascii(&icc[off..off + len]);
        } else if &sig == b"wtpt" && len >= 20 {
            white_point_xyz = parse_icc_xyz_slice(&icc[off..off + len]);
        }
    }
    Ok(ParsedIccProfileSummary {
        profile_size,
        color_space,
        pcs,
        tag_signatures,
        description,
        white_point_xyz,
    })
}

fn parse_icc_desc_ascii(tag: &[u8]) -> Option<String> {
    if tag.len() < 12 || &tag[0..4] != b"desc" {
        return None;
    }
    let slen = u32::from_be_bytes([tag[8], tag[9], tag[10], tag[11]]) as usize;
    if slen == 0 || 12 + slen > tag.len() {
        return None;
    }
    let raw = &tag[12..12 + slen];
    let trimmed = raw.strip_suffix(&[0]).unwrap_or(raw);
    Some(String::from_utf8_lossy(trimmed).into_owned())
}

fn parse_icc_xyz_slice(tag: &[u8]) -> Option<[f64; 3]> {
    if tag.len() < 20 || &tag[0..4] != b"XYZ " {
        return None;
    }
    let rd = |o: usize| {
        i32::from_be_bytes([tag[o], tag[o + 1], tag[o + 2], tag[o + 3]]) as f64 / 65536.0
    };
    Some([rd(8), rd(12), rd(16)])
}

/// Compiles a PDF `/Indexed` RGB lookup palette color space (`[/Indexed /DeviceRGB hival <hex>]`).
pub fn compile_indexed_rgb_colorspace(palette: &[[u8; 3]]) -> Result<Vec<u8>, crate::PdfError> {
    compile_indexed_rgb_colorspace_inner(palette).map_err(crate::PdfError::from)
}

fn compile_indexed_rgb_colorspace_inner(palette: &[[u8; 3]]) -> Result<Vec<u8>, String> {
    if palette.is_empty() || palette.len() > 256 {
        return Err(String::from(
            "Indexed palette must contain 1..=256 RGB entries",
        ));
    }
    let mut hex = String::with_capacity(palette.len() * 6);
    for &[r, g, b] in palette {
        let _ = write!(hex, "{:02X}{:02X}{:02X}", r, g, b);
    }
    Ok(format!("[/Indexed /DeviceRGB {} <{}>]", palette.len() - 1, hex).into_bytes())
}
