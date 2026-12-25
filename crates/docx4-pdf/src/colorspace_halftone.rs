// SPDX-License-Identifier: MIT OR Apache-2.0
//! ISO 32000-1 Section 8.6 CIE-based `/CalRGB`, `/CalGray`, `/Lab`, `/ICCBased` sRGB output intents,
//! and `/Separation` Pantone/spot tint transform function compilers for PDF/A-2 and print workflows.

use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq)]
pub enum PdfColorSpaceSpec {
    CalGray {
        white_point: [f32; 3],
        gamma: f32,
    },
    CalRgb {
        white_point: [f32; 3],
        gamma: [f32; 3],
        matrix_xyz: [f32; 9],
    },
    Lab {
        white_point: [f32; 3],
        range_ab: [f32; 4],
    },
    SpotSeparation {
        spot_name: String,
        cmyk_equivalent: [f32; 4],
    },
}

impl PdfColorSpaceSpec {
    pub fn d65_srgb_calibrated() -> Self {
        Self::CalRgb {
            white_point: [0.9505, 1.0000, 1.0890],
            gamma: [2.2, 2.2, 2.2],
            matrix_xyz: [
                0.4124, 0.2126, 0.0193, 0.3576, 0.7152, 0.1192, 0.1805, 0.0722, 0.9505,
            ],
        }
    }

    pub fn d50_lab_standard() -> Self {
        Self::Lab {
            white_point: [0.9642, 1.0000, 0.8249],
            range_ab: [-128.0, 127.0, -128.0, 127.0],
        }
    }

    pub fn to_pdf_array_bytes(&self) -> Vec<u8> {
        match self {
            Self::CalGray { white_point, gamma } => format!(
                "[/CalGray << /WhitePoint [{:.4} {:.4} {:.4}] /Gamma {:.3} >>]",
                white_point[0],
                white_point[1],
                white_point[2],
                gamma.max(0.1)
            )
            .into_bytes(),
            Self::CalRgb {
                white_point,
                gamma,
                matrix_xyz,
            } => format!(
                "[/CalRGB << /WhitePoint [{:.4} {:.4} {:.4}] /Gamma [{:.3} {:.3} {:.3}] /Matrix [{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} {:.4} {:.4} {:.4}] >>]",
                white_point[0],
                white_point[1],
                white_point[2],
                gamma[0].max(0.1),
                gamma[1].max(0.1),
                gamma[2].max(0.1),
                matrix_xyz[0],
                matrix_xyz[1],
                matrix_xyz[2],
                matrix_xyz[3],
                matrix_xyz[4],
                matrix_xyz[5],
                matrix_xyz[6],
                matrix_xyz[7],
                matrix_xyz[8]
            )
            .into_bytes(),
            Self::Lab {
                white_point,
                range_ab,
            } => format!(
                "[/Lab << /WhitePoint [{:.4} {:.4} {:.4}] /Range [{:.1} {:.1} {:.1} {:.1}] >>]",
                white_point[0],
                white_point[1],
                white_point[2],
                range_ab[0],
                range_ab[1],
                range_ab[2],
                range_ab[3]
            )
            .into_bytes(),
            Self::SpotSeparation {
                spot_name,
                cmyk_equivalent,
            } => {
                let clean: String = spot_name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect();
                let nm = if clean.is_empty() { "SpotColor" } else { clean.as_str() };
                format!(
                    "[/Separation /{} /DeviceCMYK << /FunctionType 2 /Domain [0.0 1.0] /C0 [0.0 0.0 0.0 0.0] /C1 [{:.4} {:.4} {:.4} {:.4}] /N 1.0 >>]",
                    nm,
                    cmyk_equivalent[0].clamp(0.0, 1.0),
                    cmyk_equivalent[1].clamp(0.0, 1.0),
                    cmyk_equivalent[2].clamp(0.0, 1.0),
                    cmyk_equivalent[3].clamp(0.0, 1.0)
                )
                .into_bytes()
            }
        }
    }
}

pub fn synthesize_minimal_srgb_icc_profile() -> Vec<u8> {
    let tags: [([u8; 4], Vec<u8>); 4] = [
        (*b"desc", build_icc_ascii_desc("sRGB IEC61966-2.1")),
        (
            *b"cprt",
            build_icc_text_tag("Public Domain Clean-Room sRGB"),
        ),
        (*b"wtpt", build_icc_xyz_tag(0.9642, 1.0000, 0.8249)),
        (*b"rXYZ", build_icc_xyz_tag(0.4361, 0.2225, 0.0139)),
    ];

    let dir_len = 4 + tags.len() * 12;
    let mut data_off = 128 + dir_len;
    while !data_off.is_multiple_of(4) {
        data_off += 1;
    }

    let mut payload = Vec::new();
    let mut records = Vec::with_capacity(tags.len());
    for (sig, bytes) in &tags {
        let off = data_off + payload.len();
        let len = bytes.len();
        records.push((*sig, off as u32, len as u32));
        payload.extend_from_slice(bytes);
        while payload.len() % 4 != 0 {
            payload.push(0);
        }
    }

    let total_size = (data_off + payload.len()) as u32;
    let mut icc = vec![0u8; data_off];
    icc[0..4].copy_from_slice(&total_size.to_be_bytes());
    icc[8..12].copy_from_slice(&0x0210_0000u32.to_be_bytes());
    icc[12..16].copy_from_slice(b"mntr");
    icc[16..20].copy_from_slice(b"RGB ");
    icc[20..24].copy_from_slice(b"XYZ ");
    icc[24..26].copy_from_slice(&2026u16.to_be_bytes());
    icc[26..28].copy_from_slice(&12u16.to_be_bytes());
    icc[28..30].copy_from_slice(&23u16.to_be_bytes());
    icc[36..40].copy_from_slice(b"acsp");
    icc[68..72].copy_from_slice(&0x0000_F6D6u32.to_be_bytes());
    icc[72..76].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    icc[76..80].copy_from_slice(&0x0000_D32Du32.to_be_bytes());

    icc[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
    for (i, &(sig, off, len)) in records.iter().enumerate() {
        let base = 132 + i * 12;
        icc[base..base + 4].copy_from_slice(&sig);
        icc[base + 4..base + 8].copy_from_slice(&off.to_be_bytes());
        icc[base + 8..base + 12].copy_from_slice(&len.to_be_bytes());
    }
    icc.extend_from_slice(&payload);
    icc
}

fn build_icc_ascii_desc(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(90 + s.len());
    out.extend_from_slice(b"desc");
    out.extend_from_slice(&0u32.to_be_bytes());
    let len_with_nul = (s.len() + 1) as u32;
    out.extend_from_slice(&len_with_nul.to_be_bytes());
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

pub fn format_pdfa_output_intent_dict(dest_profile_obj_id: u32, condition_id: &str) -> Vec<u8> {
    let mut s = String::with_capacity(192);
    let _ = write!(
        s,
        "<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier ({}) /RegistryName (http://www.color.org) /Info ({}) /DestOutputProfile {} 0 R >>",
        condition_id, condition_id, dest_profile_obj_id
    );
    s.into_bytes()
}
