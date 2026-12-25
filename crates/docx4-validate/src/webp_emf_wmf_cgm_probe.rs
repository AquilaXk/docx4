use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorOrWebpProbe {
    pub format: &'static str,
    pub width: u32,
    pub height: u32,
    pub record_or_chunk_count: usize,
    pub lossless_or_alpha: bool,
    pub clean_eof: bool,
}

pub fn probe_webp_riff_stream(bytes: &[u8]) -> Result<VectorOrWebpProbe, &'static str> {
    if bytes.len() < 20 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err("missing RIFF....WEBP header");
    }
    let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if riff_size + 8 > bytes.len() {
        return Err("WEBP RIFF size exceeds buffer");
    }

    let mut pos = 12usize;
    let mut chunks = 0usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut lossless_or_alpha = false;

    while pos + 8 <= bytes.len() {
        let fourcc = &bytes[pos..pos + 4];
        let csz = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        if pos + 8 + csz > bytes.len() {
            return Err("WEBP subchunk truncated");
        }
        let data = &bytes[pos + 8..pos + 8 + csz];
        chunks += 1;

        match fourcc {
            b"VP8X" => {
                if data.len() < 10 {
                    return Err("WEBP VP8X chunk shorter than 10 bytes");
                }
                if (data[0] & 0x10) != 0 {
                    lossless_or_alpha = true;
                }
                let w = u32::from_le_bytes([data[4], data[5], data[6], 0]) + 1;
                let h = u32::from_le_bytes([data[7], data[8], data[9], 0]) + 1;
                width = w;
                height = h;
            }
            b"VP8 " => {
                if data.len() < 10 {
                    return Err("WEBP VP8 lossy frame shorter than 10 bytes");
                }
                if data[3] != 0x9D || data[4] != 0x01 || data[5] != 0x2A {
                    return Err("WEBP VP8 missing 9D 01 2A keyframe start code");
                }
                if width == 0 {
                    width = (u16::from_le_bytes([data[6], data[7]]) & 0x3FFF) as u32;
                    height = (u16::from_le_bytes([data[8], data[9]]) & 0x3FFF) as u32;
                }
            }
            b"VP8L" => {
                if data.len() < 5 || data[0] != 0x2F {
                    return Err("WEBP VP8L missing 0x2F signature byte");
                }
                lossless_or_alpha = true;
                if width == 0 {
                    let bits = u32::from_le_bytes([data[1], data[2], data[3], data[4]]);
                    width = (bits & 0x3FFF) + 1;
                    height = ((bits >> 14) & 0x3FFF) + 1;
                }
            }
            b"ALPH" => lossless_or_alpha = true,
            _ => {}
        }

        let padded = csz + (csz & 1);
        pos = pos.saturating_add(8).saturating_add(padded);
    }

    if width == 0 || height == 0 {
        return Err("WEBP stream contained no valid VP8/VP8L/VP8X dimensions");
    }

    Ok(VectorOrWebpProbe {
        format: "webp",
        width,
        height,
        record_or_chunk_count: chunks,
        lossless_or_alpha,
        clean_eof: true,
    })
}

pub fn probe_emf_metafile_stream(bytes: &[u8]) -> Result<VectorOrWebpProbe, &'static str> {
    if bytes.len() < 88 {
        return Err("EMF header shorter than 88 bytes");
    }
    let rec_type = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let hdr_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let sig = &bytes[40..44];
    if rec_type != 1
        || sig != b" EMF"
        || hdr_size < 88
        || !hdr_size.is_multiple_of(4)
        || hdr_size > bytes.len()
    {
        return Err("invalid EMF EMR_HEADER record or ' EMF' signature");
    }

    let left = i32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let top = i32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let right = i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let bottom = i32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    let width = (right - left).unsigned_abs().max(1);
    let height = (bottom - top).unsigned_abs().max(1);

    let mut pos = 0usize;
    let mut records = 0usize;
    let mut seen_eof = false;
    let mut has_emf_plus = false;

    while pos + 8 <= bytes.len() {
        let rtype =
            u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        let rsize = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        if rsize < 8 || !rsize.is_multiple_of(4) || pos + rsize > bytes.len() {
            return Err("EMF record unaligned or truncated");
        }
        records += 1;
        if rtype == 70 && rsize >= 16 && &bytes[pos + 12..pos + 16] == b"EMF+" {
            has_emf_plus = true;
        }
        if rtype == 14 {
            seen_eof = true;
            break;
        }
        pos += rsize;
    }

    if !seen_eof {
        return Err("EMF missing EMR_EOF (type 14) terminator");
    }

    Ok(VectorOrWebpProbe {
        format: "emf",
        width,
        height,
        record_or_chunk_count: records,
        lossless_or_alpha: has_emf_plus,
        clean_eof: seen_eof,
    })
}

pub fn probe_wmf_metafile_stream(bytes: &[u8]) -> Result<VectorOrWebpProbe, &'static str> {
    if bytes.len() < 18 {
        return Err("WMF stream shorter than 18 bytes");
    }
    let mut offset = 0usize;
    let mut width = 1000u32;
    let mut height = 1000u32;

    if bytes.len() >= 22 && bytes[0..4] == [0xD7, 0xCD, 0xC6, 0x9A] {
        let mut xor_sum = 0u16;
        for i in 0..10 {
            let word = u16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]);
            xor_sum ^= word;
        }
        let stored = u16::from_le_bytes([bytes[20], bytes[21]]);
        if xor_sum != stored {
            return Err("WMF Aldus placeable header 16-bit XOR checksum mismatch");
        }
        let left = i16::from_le_bytes([bytes[6], bytes[7]]) as i32;
        let top = i16::from_le_bytes([bytes[8], bytes[9]]) as i32;
        let right = i16::from_le_bytes([bytes[10], bytes[11]]) as i32;
        let bottom = i16::from_le_bytes([bytes[12], bytes[13]]) as i32;
        width = (right - left).unsigned_abs().max(1);
        height = (bottom - top).unsigned_abs().max(1);
        offset = 22;
    }

    if offset + 18 > bytes.len() {
        return Err("WMF standard header truncated");
    }
    let mt_type = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
    let mt_hdr_words = u16::from_le_bytes([bytes[offset + 2], bytes[offset + 3]]);
    if !matches!(mt_type, 1 | 2) || mt_hdr_words != 9 {
        return Err("invalid WMF mtType or mtHeaderSize != 9 words");
    }

    let mut pos = offset + 18;
    let mut records = 0usize;
    let mut seen_eof = false;
    while pos + 6 <= bytes.len() {
        let size_words =
            u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize;
        let func = u16::from_le_bytes([bytes[pos + 4], bytes[pos + 5]]);
        if size_words < 3 {
            return Err("WMF record size < 3 16-bit words");
        }
        let size_bytes = size_words * 2;
        if pos + size_bytes > bytes.len() {
            return Err("WMF record exceeds stream length");
        }
        records += 1;
        if func == 0x0000 {
            seen_eof = true;
            break;
        }
        pos += size_bytes;
    }

    Ok(VectorOrWebpProbe {
        format: "wmf",
        width,
        height,
        record_or_chunk_count: records,
        lossless_or_alpha: false,
        clean_eof: seen_eof,
    })
}

pub fn probe_binary_cgm_stream(bytes: &[u8]) -> Result<VectorOrWebpProbe, &'static str> {
    if bytes.len() < 4 {
        return Err("CGM stream shorter than 4 bytes");
    }
    let first_word = u16::from_be_bytes([bytes[0], bytes[1]]);
    let elem_class = (first_word >> 12) & 0x0F;
    let elem_id = (first_word >> 5) & 0x7F;
    if elem_class != 0 || elem_id != 1 {
        return Err("Binary CGM does not start with Class 0 ID 1 (BEGIN METAFILE)");
    }

    let mut pos = 0usize;
    let mut commands = 0usize;
    let mut seen_end_metafile = false;

    while pos + 2 <= bytes.len() {
        let hdr = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]);
        let cls = (hdr >> 12) & 0x0F;
        let eid = (hdr >> 5) & 0x7F;
        let short_len = (hdr & 0x1F) as usize;
        pos += 2;

        let param_len = if short_len < 31 {
            short_len
        } else {
            let mut total = 0usize;
            loop {
                if pos + 2 > bytes.len() {
                    return Err("truncated Binary CGM long-form partition header");
                }
                let part = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]);
                pos += 2;
                let plen = (part & 0x7FFF) as usize;
                total = total.saturating_add(plen);
                if (part & 0x8000) == 0 {
                    break;
                }
            }
            total
        };

        let padded = param_len + (param_len & 1);
        if pos + padded > bytes.len() {
            return Err("Binary CGM command payload truncated");
        }
        pos += padded;
        commands += 1;

        if cls == 0 && eid == 2 {
            seen_end_metafile = true;
            break;
        }
    }

    if !seen_end_metafile {
        return Err("Binary CGM missing Class 0 ID 2 (END METAFILE)");
    }

    Ok(VectorOrWebpProbe {
        format: "cgm",
        width: 1024,
        height: 1024,
        record_or_chunk_count: commands,
        lossless_or_alpha: true,
        clean_eof: seen_end_metafile,
    })
}

pub(crate) fn validate_package_vector_and_webp_streams(
    pkg: &OpcPackage,
    rep: &mut ValidationReport,
) -> Vec<(String, VectorOrWebpProbe)> {
    let mut out = Vec::new();
    for (part_name, payload) in &pkg.entries {
        let lower = part_name.to_ascii_lowercase();
        let bytes = payload.bytes();
        let res = if lower.ends_with(".webp") {
            Some(probe_webp_riff_stream(bytes))
        } else if lower.ends_with(".emf") {
            Some(probe_emf_metafile_stream(bytes))
        } else if lower.ends_with(".wmf") {
            Some(probe_wmf_metafile_stream(bytes))
        } else if lower.ends_with(".cgm") {
            Some(probe_binary_cgm_stream(bytes))
        } else {
            None
        };

        if let Some(outcome) = res {
            match outcome {
                Ok(p) => {
                    if !p.clean_eof {
                        rep.push(
                            "VECTOR_STREAM_MISSING_EOF",
                            WordConformanceTier::Warning,
                            Some(part_name.clone()),
                            format!("{} metafile '{}' missing EOF record", p.format, part_name),
                        );
                    }
                    out.push((part_name.clone(), p));
                }
                Err(reason) => {
                    rep.push(
                        "VECTOR_OR_WEBP_CORRUPT",
                        WordConformanceTier::ContentLoss,
                        Some(part_name.clone()),
                        format!("corrupt vector/WebP part '{}': {}", part_name, reason),
                    );
                }
            }
        }
    }
    out
}
