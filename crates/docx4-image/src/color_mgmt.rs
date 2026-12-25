// SPDX-License-Identifier: MIT OR Apache-2.0
//! Color management pipeline: IEC 61966-2-1 sRGB/linear transfer functions, premultiplied alpha,
//! CMYK/YCbCr/CIE XYZ/CIE Lab conversions, DeltaE, and ICC v2/v4 binary profile parser.

use crate::{DecodedImage, ImageDecodeError};

/// YCbCr matrix standard for luma/chroma conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YCbCrMatrix {
    Bt601Full,
    Bt709Full,
}

/// CIE Lab perceptual color coordinates (`L* in [0, 100]`, `a*, b*`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CieLab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

/// CIE XYZ tristimulus values (D65 normalized whitepoint `Y = 1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CieXyz {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Converts a normalized sRGB channel (`0.0..=1.0`) to linear light (IEC 61966-2-1 EOTF).
#[inline]
pub fn srgb_to_linear_f32(c: f32) -> f32 {
    let v = c.clamp(0.0, 1.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts an 8-bit sRGB channel to linear light (`0.0..=1.0`).
#[inline]
pub fn srgb_u8_to_linear_f32(v: u8) -> f32 {
    srgb_to_linear_f32((v as f32) / 255.0)
}

/// Converts a linear-light channel (`0.0..=1.0`) to sRGB (IEC 61966-2-1 OETF).
#[inline]
pub fn linear_to_srgb_f32(c: f32) -> f32 {
    let v = c.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Converts a linear-light channel (`0.0..=1.0`) to quantized 8-bit sRGB.
#[inline]
pub fn linear_f32_to_srgb_u8(c: f32) -> u8 {
    (linear_to_srgb_f32(c) * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Blends straight sRGB `src` over `dst` in physically linear light and re-encodes to sRGB.
pub fn blend_linear_over_rgba8(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let sa = (src[3] as f32) / 255.0;
    let da = (dst[3] as f32) / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        return [0, 0, 0, 0];
    }
    let blend_ch = |sc: u8, dc: u8| -> u8 {
        let sl = srgb_u8_to_linear_f32(sc);
        let dl = srgb_u8_to_linear_f32(dc);
        let lin = (sl * sa + dl * da * (1.0 - sa)) / out_a;
        linear_f32_to_srgb_u8(lin)
    };
    [
        blend_ch(src[0], dst[0]),
        blend_ch(src[1], dst[1]),
        blend_ch(src[2], dst[2]),
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Converts straight RGBA8 pixels in-place to premultiplied RGBA8.
pub fn premultiply_rgba8_in_place(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a == 255 {
            continue;
        }
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
}

/// Converts premultiplied RGBA8 pixels in-place back to straight RGBA8.
pub fn unpremultiply_rgba8_in_place(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a == 255 || a == 0 {
            continue;
        }
        px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
        px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
        px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
    }
}

/// Converts 8-bit RGB to normalized CMYK (`[c, m, y, k]` in `0.0..=1.0`).
pub fn rgb_to_cmyk(rgb: [u8; 3]) -> [f32; 4] {
    let r = (rgb[0] as f32) / 255.0;
    let g = (rgb[1] as f32) / 255.0;
    let b = (rgb[2] as f32) / 255.0;
    let k = 1.0 - r.max(g).max(b);
    if k >= 1.0 - 1e-6 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = 1.0 / (1.0 - k);
    [
        ((1.0 - r - k) * inv).clamp(0.0, 1.0),
        ((1.0 - g - k) * inv).clamp(0.0, 1.0),
        ((1.0 - b - k) * inv).clamp(0.0, 1.0),
        k.clamp(0.0, 1.0),
    ]
}

/// Converts normalized CMYK (`[c, m, y, k]` in `0.0..=1.0`) to 8-bit RGB.
pub fn cmyk_to_rgb(cmyk: [f32; 4]) -> [u8; 3] {
    let inv_k = 1.0 - cmyk[3].clamp(0.0, 1.0);
    let r = (1.0 - cmyk[0].clamp(0.0, 1.0)) * inv_k;
    let g = (1.0 - cmyk[1].clamp(0.0, 1.0)) * inv_k;
    let b = (1.0 - cmyk[2].clamp(0.0, 1.0)) * inv_k;
    [
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Converts 8-bit RGB to full-range YCbCr using BT.601 or BT.709 coefficients.
pub fn rgb_to_ycbcr(rgb: [u8; 3], matrix: YCbCrMatrix) -> [u8; 3] {
    let r = rgb[0] as f32;
    let g = rgb[1] as f32;
    let b = rgb[2] as f32;
    let (kr, kb) = match matrix {
        YCbCrMatrix::Bt601Full => (0.299f32, 0.114f32),
        YCbCrMatrix::Bt709Full => (0.2126f32, 0.0722f32),
    };
    let kg = 1.0 - kr - kb;
    let y = kr * r + kg * g + kb * b;
    let cb = 128.0 + 0.5 * (b - y) / (1.0 - kb);
    let cr = 128.0 + 0.5 * (r - y) / (1.0 - kr);
    [
        y.round().clamp(0.0, 255.0) as u8,
        cb.round().clamp(0.0, 255.0) as u8,
        cr.round().clamp(0.0, 255.0) as u8,
    ]
}

/// Converts full-range YCbCr to 8-bit RGB using BT.601 or BT.709 coefficients.
pub fn ycbcr_to_rgb(ycc: [u8; 3], matrix: YCbCrMatrix) -> [u8; 3] {
    let y = ycc[0] as f32;
    let cb = (ycc[1] as f32) - 128.0;
    let cr = (ycc[2] as f32) - 128.0;
    let (kr, kb) = match matrix {
        YCbCrMatrix::Bt601Full => (0.299f32, 0.114f32),
        YCbCrMatrix::Bt709Full => (0.2126f32, 0.0722f32),
    };
    let kg = 1.0 - kr - kb;
    let r = y + 2.0 * (1.0 - kr) * cr;
    let b = y + 2.0 * (1.0 - kb) * cb;
    let g = y - (2.0 * kr * (1.0 - kr) * cr + 2.0 * kb * (1.0 - kb) * cb) / kg;
    [
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
    ]
}

/// Converts sRGB8 to D65 CIE XYZ tristimulus coordinates.
pub fn srgb_to_xyz(rgb: [u8; 3]) -> CieXyz {
    let r = srgb_u8_to_linear_f32(rgb[0]);
    let g = srgb_u8_to_linear_f32(rgb[1]);
    let b = srgb_u8_to_linear_f32(rgb[2]);
    CieXyz {
        x: 0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b,
        y: 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b,
        z: 0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b,
    }
}

/// Converts D65 CIE XYZ tristimulus coordinates to sRGB8.
pub fn xyz_to_srgb(xyz: CieXyz) -> [u8; 3] {
    let r = 3.240_454_2 * xyz.x - 1.537_138_5 * xyz.y - 0.498_531_4 * xyz.z;
    let g = -0.969_266 * xyz.x + 1.876_010_8 * xyz.y + 0.041_556_0 * xyz.z;
    let b = 0.055_643_4 * xyz.x - 0.204_025_9 * xyz.y + 1.057_225_2 * xyz.z;
    [
        linear_f32_to_srgb_u8(r),
        linear_f32_to_srgb_u8(g),
        linear_f32_to_srgb_u8(b),
    ]
}

const D65_XN: f32 = 0.950_47;
const D65_YN: f32 = 1.000_00;
const D65_ZN: f32 = 1.088_83;

/// Converts sRGB8 to CIE 1976 `L*a*b*` (D65 reference white).
pub fn srgb_to_lab(rgb: [u8; 3]) -> CieLab {
    let xyz = srgb_to_xyz(rgb);
    let fx = lab_f(xyz.x / D65_XN);
    let fy = lab_f(xyz.y / D65_YN);
    let fz = lab_f(xyz.z / D65_ZN);
    CieLab {
        l: 116.0 * fy - 16.0,
        a: 500.0 * (fx - fy),
        b: 200.0 * (fy - fz),
    }
}

/// Converts CIE `L*a*b*` (D65 reference white) back to sRGB8.
pub fn lab_to_srgb(lab: CieLab) -> [u8; 3] {
    let fy = (lab.l + 16.0) / 116.0;
    let fx = fy + lab.a / 500.0;
    let fz = fy - lab.b / 200.0;
    let xyz = CieXyz {
        x: D65_XN * lab_f_inv(fx),
        y: D65_YN * lab_f_inv(fy),
        z: D65_ZN * lab_f_inv(fz),
    };
    xyz_to_srgb(xyz)
}

/// Computes CIE76 perceptual color distance `DeltaE*ab`.
pub fn delta_e76(a: CieLab, b: CieLab) -> f32 {
    let dl = a.l - b.l;
    let da = a.a - b.a;
    let db = a.b - b.b;
    (dl * dl + da * da + db * db).sqrt()
}

fn lab_f(t: f32) -> f32 {
    const EPSILON: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;
    if t > EPSILON {
        t.cbrt()
    } else {
        (KAPPA * t + 16.0) / 116.0
    }
}

fn lab_f_inv(t: f32) -> f32 {
    const DELTA: f32 = 6.0 / 29.0;
    if t > DELTA {
        t * t * t
    } else {
        3.0 * DELTA * DELTA * (t - 4.0 / 29.0)
    }
}

/// Parsed ICC v2/v4 profile metadata and matrix/TRC color primaries.
#[derive(Debug, Clone, PartialEq)]
pub struct IccProfileSummary {
    pub profile_size: u32,
    pub version_major: u8,
    pub version_minor: u8,
    pub device_class: [u8; 4],
    pub color_space: [u8; 4],
    pub pcs: [u8; 4],
    pub rendering_intent: u32,
    pub white_point: Option<CieXyz>,
    pub red_primary: Option<CieXyz>,
    pub green_primary: Option<CieXyz>,
    pub blue_primary: Option<CieXyz>,
    pub red_gamma: Option<f32>,
    pub green_gamma: Option<f32>,
    pub blue_gamma: Option<f32>,
    pub tag_count: u32,
}

const MAX_ICC_TAGS: u32 = 1024;

/// Parses an ICC binary color profile header and extracts matrix/TRC tags with Fail-Closed bounds.
pub fn parse_icc_profile(bytes: &[u8]) -> Result<IccProfileSummary, ImageDecodeError> {
    if bytes.len() < 132 {
        return Err(ImageDecodeError::TruncatedData);
    }
    if &bytes[36..40] != b"acsp" {
        return Err(ImageDecodeError::InvalidHeader(
            "missing ICC 'acsp' signature",
        ));
    }
    let profile_size = read_be_u32(bytes, 0);
    if (profile_size as usize) > bytes.len() || profile_size < 132 {
        return Err(ImageDecodeError::InvalidHeader("ICC profile_size mismatch"));
    }
    let tag_count = read_be_u32(bytes, 128);
    if tag_count > MAX_ICC_TAGS || 132 + (tag_count as usize) * 12 > bytes.len() {
        return Err(ImageDecodeError::InvalidHeader(
            "ICC tag table out of bounds",
        ));
    }
    let mut summary = IccProfileSummary {
        profile_size,
        version_major: bytes[8],
        version_minor: bytes[9] >> 4,
        device_class: [bytes[12], bytes[13], bytes[14], bytes[15]],
        color_space: [bytes[16], bytes[17], bytes[18], bytes[19]],
        pcs: [bytes[20], bytes[21], bytes[22], bytes[23]],
        rendering_intent: read_be_u32(bytes, 64),
        white_point: None,
        red_primary: None,
        green_primary: None,
        blue_primary: None,
        red_gamma: None,
        green_gamma: None,
        blue_gamma: None,
        tag_count,
    };
    populate_icc_tags(bytes, tag_count, &mut summary)?;
    Ok(summary)
}

fn populate_icc_tags(
    bytes: &[u8],
    tag_count: u32,
    summary: &mut IccProfileSummary,
) -> Result<(), ImageDecodeError> {
    for i in 0..(tag_count as usize) {
        let entry = 132 + i * 12;
        let sig = &bytes[entry..entry + 4];
        let off = read_be_u32(bytes, entry + 4) as usize;
        let sz = read_be_u32(bytes, entry + 8) as usize;
        let end = off.checked_add(sz).ok_or(ImageDecodeError::TruncatedData)?;
        if end > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        let slice = &bytes[off..end];
        match sig {
            b"wtpt" => summary.white_point = parse_icc_xyz_tag(slice),
            b"rXYZ" => summary.red_primary = parse_icc_xyz_tag(slice),
            b"gXYZ" => summary.green_primary = parse_icc_xyz_tag(slice),
            b"bXYZ" => summary.blue_primary = parse_icc_xyz_tag(slice),
            b"rTRC" => summary.red_gamma = parse_icc_trc_gamma(slice),
            b"gTRC" => summary.green_gamma = parse_icc_trc_gamma(slice),
            b"bTRC" => summary.blue_gamma = parse_icc_trc_gamma(slice),
            _ => {}
        }
    }
    Ok(())
}

fn parse_icc_xyz_tag(slice: &[u8]) -> Option<CieXyz> {
    if slice.len() < 20 || &slice[0..4] != b"XYZ " {
        return None;
    }
    let s15f16 = |o: usize| -> f32 {
        (i32::from_be_bytes([slice[o], slice[o + 1], slice[o + 2], slice[o + 3]]) as f32) / 65536.0
    };
    Some(CieXyz {
        x: s15f16(8),
        y: s15f16(12),
        z: s15f16(16),
    })
}

fn parse_icc_trc_gamma(slice: &[u8]) -> Option<f32> {
    if slice.len() < 12 {
        return None;
    }
    if &slice[0..4] == b"curv" {
        let count = read_be_u32(slice, 8);
        if count == 0 {
            return Some(1.0);
        }
        if count == 1 && slice.len() >= 14 {
            let u8f8 = u16::from_be_bytes([slice[12], slice[13]]);
            return Some((u8f8 as f32) / 256.0);
        }
    } else if &slice[0..4] == b"para" && slice.len() >= 16 {
        let g = i32::from_be_bytes([slice[12], slice[13], slice[14], slice[15]]);
        return Some((g as f32) / 65536.0);
    }
    None
}

/// Applies Bradford chromatic adaptation from D50 PCS (ICC standard) to D65 sRGB whitepoint.
pub fn adapt_d50_to_d65(xyz: CieXyz) -> CieXyz {
    CieXyz {
        x: 0.955_576_6 * xyz.x - 0.023_039_3 * xyz.y + 0.063_163_6 * xyz.z,
        y: -0.028_289_5 * xyz.x + 1.009_941_6 * xyz.y + 0.021_007_7 * xyz.z,
        z: 0.012_298_2 * xyz.x - 0.020_483_0 * xyz.y + 1.329_909_8 * xyz.z,
    }
}

/// Applies an ICC matrix/TRC profile summary to transform an RGBA8 image into D65 sRGB8.
pub fn apply_icc_matrix_to_srgb(img: &DecodedImage, profile: &IccProfileSummary) -> DecodedImage {
    let (Some(rp), Some(gp), Some(bp)) = (
        profile.red_primary,
        profile.green_primary,
        profile.blue_primary,
    ) else {
        return img.clone();
    };
    let rg = profile.red_gamma.unwrap_or(2.2).clamp(0.1, 10.0);
    let gg = profile.green_gamma.unwrap_or(2.2).clamp(0.1, 10.0);
    let bg = profile.blue_gamma.unwrap_or(2.2).clamp(0.1, 10.0);
    let mut out = img.rgba.clone();
    for px in out.as_chunks_mut::<4>().0 {
        let r = ((px[0] as f32) / 255.0).powf(rg);
        let g = ((px[1] as f32) / 255.0).powf(gg);
        let b = ((px[2] as f32) / 255.0).powf(bg);
        let d50 = CieXyz {
            x: rp.x * r + gp.x * g + bp.x * b,
            y: rp.y * r + gp.y * g + bp.y * b,
            z: rp.z * r + gp.z * g + bp.z * b,
        };
        let srgb = xyz_to_srgb(adapt_d50_to_d65(d50));
        px[0] = srgb[0];
        px[1] = srgb[1];
        px[2] = srgb[2];
    }
    DecodedImage {
        width: img.width,
        height: img.height,
        rgba: out,
    }
}

#[inline]
fn read_be_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}
