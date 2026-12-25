// SPDX-License-Identifier: MIT OR Apache-2.0
//! ISO 32000-1 Section 7.5.8 Cross-Reference Streams (`/Type /XRef`), Object Streams (`/Type /ObjStm`),
//! `/ID` file-identifier fingerprint generator, and `/P` access permission bitset encoder.

use std::fmt::Write as _;

use docx4_opc::zlib_ffi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfPermissionFlags {
    pub allow_print: bool,
    pub allow_modify_contents: bool,
    pub allow_copy_extract: bool,
    pub allow_modify_annotations: bool,
    pub allow_fill_forms: bool,
    pub allow_accessibility_extract: bool,
    pub allow_assemble_document: bool,
    pub allow_high_quality_print: bool,
}

impl Default for PdfPermissionFlags {
    fn default() -> Self {
        Self {
            allow_print: true,
            allow_modify_contents: true,
            allow_copy_extract: true,
            allow_modify_annotations: true,
            allow_fill_forms: true,
            allow_accessibility_extract: true,
            allow_assemble_document: true,
            allow_high_quality_print: true,
        }
    }
}

impl PdfPermissionFlags {
    pub fn read_only_print_allowed() -> Self {
        Self {
            allow_print: true,
            allow_modify_contents: false,
            allow_copy_extract: true,
            allow_modify_annotations: false,
            allow_fill_forms: false,
            allow_accessibility_extract: true,
            allow_assemble_document: false,
            allow_high_quality_print: true,
        }
    }

    pub fn forms_only() -> Self {
        Self {
            allow_print: true,
            allow_modify_contents: false,
            allow_copy_extract: false,
            allow_modify_annotations: false,
            allow_fill_forms: true,
            allow_accessibility_extract: true,
            allow_assemble_document: false,
            allow_high_quality_print: true,
        }
    }

    pub fn to_pdf_p_integer(self) -> i32 {
        let mut bits: u32 = 0xFFFF_F0C0;
        if self.allow_print {
            bits |= 1 << 2;
        }
        if self.allow_modify_contents {
            bits |= 1 << 3;
        }
        if self.allow_copy_extract {
            bits |= 1 << 4;
        }
        if self.allow_modify_annotations {
            bits |= 1 << 5;
        }
        if self.allow_fill_forms {
            bits |= 1 << 8;
        }
        if self.allow_accessibility_extract {
            bits |= 1 << 9;
        }
        if self.allow_assemble_document {
            bits |= 1 << 10;
        }
        if self.allow_high_quality_print {
            bits |= 1 << 11;
        }
        bits as i32
    }

    pub fn from_pdf_p_integer(raw: i32) -> Self {
        let b = raw as u32;
        Self {
            allow_print: (b & (1 << 2)) != 0,
            allow_modify_contents: (b & (1 << 3)) != 0,
            allow_copy_extract: (b & (1 << 4)) != 0,
            allow_modify_annotations: (b & (1 << 5)) != 0,
            allow_fill_forms: (b & (1 << 8)) != 0,
            allow_accessibility_extract: (b & (1 << 9)) != 0,
            allow_assemble_document: (b & (1 << 10)) != 0,
            allow_high_quality_print: (b & (1 << 11)) != 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XrefEntry {
    Free { next_free_obj: u32, generation: u16 },
    InUse { byte_offset: u64, generation: u16 },
    Compressed { obj_stm_id: u32, index_in_stm: u16 },
}

pub fn build_compressed_xref_stream(
    entries: &[XrefEntry],
    root_id: u32,
    info_id: Option<u32>,
    doc_id_16: [u8; 16],
    compress: bool,
) -> Result<Vec<u8>, crate::PdfError> {
    build_compressed_xref_stream_inner(entries, root_id, info_id, doc_id_16, compress)
        .map_err(crate::PdfError::from)
}

fn build_compressed_xref_stream_inner(
    entries: &[XrefEntry],
    root_id: u32,
    info_id: Option<u32>,
    doc_id_16: [u8; 16],
    compress: bool,
) -> Result<Vec<u8>, String> {
    let mut raw = Vec::with_capacity(entries.len() * 7);
    for e in entries {
        match *e {
            XrefEntry::Free {
                next_free_obj,
                generation,
            } => {
                raw.push(0u8);
                raw.extend_from_slice(&(next_free_obj as u64).to_be_bytes()[4..8]);
                raw.extend_from_slice(&generation.to_be_bytes());
            }
            XrefEntry::InUse {
                byte_offset,
                generation,
            } => {
                raw.push(1u8);
                raw.extend_from_slice(&byte_offset.to_be_bytes()[4..8]);
                raw.extend_from_slice(&generation.to_be_bytes());
            }
            XrefEntry::Compressed {
                obj_stm_id,
                index_in_stm,
            } => {
                raw.push(2u8);
                raw.extend_from_slice(&(obj_stm_id as u64).to_be_bytes()[4..8]);
                raw.extend_from_slice(&index_in_stm.to_be_bytes());
            }
        }
    }

    let (payload, filter) = if compress && raw.len() > 32 {
        (zlib_ffi::deflate_zlib(&raw, 6)?, " /Filter /FlateDecode")
    } else {
        (raw, "")
    };

    let mut id_hex = String::with_capacity(32);
    for b in doc_id_16 {
        let _ = write!(id_hex, "{:02X}", b);
    }
    let info_clause = match info_id {
        Some(iid) => format!(" /Info {} 0 R", iid),
        None => String::new(),
    };

    let hdr = format!(
        "<< /Type /XRef /Size {} /W [1 4 2] /Root {} 0 R{} /ID [<{}> <{}>] /Length {}{} >>\nstream\n",
        entries.len(),
        root_id,
        info_clause,
        id_hex,
        id_hex,
        payload.len(),
        filter
    );
    let mut out = Vec::with_capacity(hdr.len() + payload.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(b"\nendstream");
    Ok(out)
}

pub fn pack_object_stream(
    objects: &[(u32, &[u8])],
    compress: bool,
) -> Result<Vec<u8>, crate::PdfError> {
    let mut index_header = String::new();
    let mut body = Vec::new();
    for &(oid, data) in objects {
        if !index_header.is_empty() {
            index_header.push(' ');
        }
        let rel_off = body.len();
        let _ = write!(index_header, "{} {}", oid, rel_off);
        body.extend_from_slice(data);
        body.push(b'\n');
    }
    index_header.push('\n');
    let first_offset = index_header.len();
    let mut combined = Vec::with_capacity(first_offset + body.len());
    combined.extend_from_slice(index_header.as_bytes());
    combined.extend_from_slice(&body);

    let (payload, filter) = if compress && combined.len() > 48 {
        (
            zlib_ffi::deflate_zlib(&combined, 6)
                .map_err(|e| crate::PdfError::from(e.to_string()))?,
            " /Filter /FlateDecode",
        )
    } else {
        (combined, "")
    };

    let hdr = format!(
        "<< /Type /ObjStm /N {} /First {} /Length {}{} >>\nstream\n",
        objects.len(),
        first_offset,
        payload.len(),
        filter
    );
    let mut out = Vec::with_capacity(hdr.len() + payload.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(b"\nendstream");
    Ok(out)
}

pub fn compute_deterministic_pdf_id(
    title: Option<&str>,
    page_count: usize,
    payload_len: usize,
) -> [u8; 16] {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x9e37_79b9_7f4a_7c15;
    if let Some(t) = title {
        for b in t.bytes() {
            h1 ^= b as u64;
            h1 = h1.wrapping_mul(0x0100_0000_01b3);
            h2 = h2.rotate_left(7) ^ (b as u64);
        }
    }
    for v in [page_count as u64, payload_len as u64] {
        h1 ^= v;
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = h2.wrapping_add(v.wrapping_mul(0x517c_c1b7_2722_0a95));
    }
    let mut out = [0u8; 16];
    out[0..8].copy_from_slice(&h1.to_be_bytes());
    out[8..16].copy_from_slice(&h2.to_be_bytes());
    out
}
