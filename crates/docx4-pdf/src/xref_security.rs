//! PDF 1.5+ Compressed Cross-Reference Streams (`/Type /XRef` with PNG Up Predictor 12),
//! Object Streams (`/Type /ObjStm`), Incremental Update (`%%EOF` delta) writer, and
//! ISO 32000-1 Standard Security Handler (pure-Rust MD5, RC4-128, AES-128-CBC).

use std::fmt::Write as _;

use docx4_opc::zlib_ffi;

use crate::security_xref::{pack_object_stream, PdfPermissionFlags, XrefEntry};

/// Encryption algorithm selection for PDF Standard Security Handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfCipherMode {
    Rc4_128,
    Aes128Cbc,
}

/// PDF document encryption configuration wired into `PdfExportOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfSecurityConfig {
    pub user_password: String,
    pub owner_password: String,
    pub permissions: PdfPermissionFlags,
    pub cipher: PdfCipherMode,
}

impl PdfSecurityConfig {
    /// Creates an AES-128-CBC security configuration with explicit passwords and permissions.
    pub fn aes128(
        user_password: impl Into<String>,
        owner_password: impl Into<String>,
        permissions: PdfPermissionFlags,
    ) -> Self {
        Self {
            user_password: user_password.into(),
            owner_password: owner_password.into(),
            permissions,
            cipher: PdfCipherMode::Aes128Cbc,
        }
    }

    /// Creates an RC4-128 security configuration with explicit passwords and permissions.
    pub fn rc4_128(
        user_password: impl Into<String>,
        owner_password: impl Into<String>,
        permissions: PdfPermissionFlags,
    ) -> Self {
        Self {
            user_password: user_password.into(),
            owner_password: owner_password.into(),
            permissions,
            cipher: PdfCipherMode::Rc4_128,
        }
    }
}

/// Compiled ISO 32000-1 encryption state containing `/Encrypt` dict bytes and file key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledPdfSecurity {
    pub file_key: [u8; 16],
    pub owner_entry: [u8; 32],
    pub user_entry: [u8; 32],
    pub permission_int: i32,
    pub cipher: PdfCipherMode,
    pub encrypt_dict_bytes: Vec<u8>,
}

const PDF_PASSWORD_PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

impl CompiledPdfSecurity {
    /// Derives `/O`, `/U`, file key, and `/Encrypt` dictionary per ISO 32000-1 §7.6.3.
    pub fn build(cfg: &PdfSecurityConfig, doc_id: [u8; 16]) -> Self {
        let p_int = cfg.permissions.to_pdf_p_integer();
        let owner_entry = compute_owner_entry(&cfg.owner_password, &cfg.user_password);
        let file_key = compute_file_key_r3(&cfg.user_password, &owner_entry, p_int, doc_id);
        let user_entry = compute_user_entry_r3(&file_key, doc_id);
        let encrypt_dict_bytes = format_encrypt_dict(cfg.cipher, &owner_entry, &user_entry, p_int);
        Self {
            file_key,
            owner_entry,
            user_entry,
            permission_int: p_int,
            cipher: cfg.cipher,
            encrypt_dict_bytes,
        }
    }

    /// Derives the per-object 16-byte key for `(obj_id, gen)` per Algorithm 1.
    pub(crate) fn object_key(&self, obj_id: u32, generation: u16) -> [u8; 16] {
        let mut msg = Vec::with_capacity(25);
        msg.extend_from_slice(&self.file_key);
        msg.push((obj_id & 0xFF) as u8);
        msg.push(((obj_id >> 8) & 0xFF) as u8);
        msg.push(((obj_id >> 16) & 0xFF) as u8);
        msg.push((generation & 0xFF) as u8);
        msg.push(((generation >> 8) & 0xFF) as u8);
        if self.cipher == PdfCipherMode::Aes128Cbc {
            msg.extend_from_slice(b"sAlT");
        }
        md5_digest(&msg)
    }

    /// Encrypts a string or stream payload for `(obj_id, generation)`.
    pub fn encrypt_payload(&self, obj_id: u32, generation: u16, plaintext: &[u8]) -> Vec<u8> {
        let key = self.object_key(obj_id, generation);
        match self.cipher {
            PdfCipherMode::Rc4_128 => rc4_crypt(&key, plaintext),
            PdfCipherMode::Aes128Cbc => {
                let iv = derive_deterministic_iv(&key, obj_id, generation);
                let mut out = Vec::with_capacity(16 + plaintext.len() + 16);
                out.extend_from_slice(&iv);
                out.extend_from_slice(&aes128_cbc_encrypt(&key, &iv, plaintext));
                out
            }
        }
    }

    /// Decrypts a string or stream payload for `(obj_id, generation)`.
    pub fn decrypt_payload(
        &self,
        obj_id: u32,
        generation: u16,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, crate::PdfError> {
        self.decrypt_payload_inner(obj_id, generation, ciphertext)
            .map_err(crate::PdfError::from)
    }

    fn decrypt_payload_inner(
        &self,
        obj_id: u32,
        generation: u16,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, String> {
        let key = self.object_key(obj_id, generation);
        match self.cipher {
            PdfCipherMode::Rc4_128 => Ok(rc4_crypt(&key, ciphertext)),
            PdfCipherMode::Aes128Cbc => {
                if ciphertext.len() < 32 || !ciphertext.len().is_multiple_of(16) {
                    return Err(String::from("invalid AES-128-CBC ciphertext length"));
                }
                let mut iv = [0u8; 16];
                iv.copy_from_slice(&ciphertext[..16]);
                aes128_cbc_decrypt(&key, &iv, &ciphertext[16..]).map_err(String::from)
            }
        }
    }
}

fn format_encrypt_dict(
    cipher: PdfCipherMode,
    owner: &[u8; 32],
    user: &[u8; 32],
    p_int: i32,
) -> Vec<u8> {
    let o_hex = bytes_to_hex(owner);
    let u_hex = bytes_to_hex(user);
    match cipher {
        PdfCipherMode::Rc4_128 => format!(
            "<< /Filter /Standard /V 2 /R 3 /Length 128 /P {} /O <{}> /U <{}> >>",
            p_int, o_hex, u_hex
        )
        .into_bytes(),
        PdfCipherMode::Aes128Cbc => format!(
            "<< /Filter /Standard /V 4 /R 4 /Length 128 /CF << /StdCF << /Type /CryptFilter /CFM /AESV2 /AuthEvent /DocOpen /Length 16 >> >> /StmF /StdCF /StrF /StdCF /P {} /O <{}> /U <{}> >>",
            p_int, o_hex, u_hex
        )
        .into_bytes(),
    }
}

fn pad_password(pw: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    let bytes = pw.as_bytes();
    let take = bytes.len().min(32);
    out[..take].copy_from_slice(&bytes[..take]);
    out[take..].copy_from_slice(&PDF_PASSWORD_PAD[..32 - take]);
    out
}

fn compute_owner_entry(owner_pw: &str, user_pw: &str) -> [u8; 32] {
    let seed = if owner_pw.is_empty() {
        user_pw
    } else {
        owner_pw
    };
    let mut hash = md5_digest(&pad_password(seed));
    for _ in 0..50 {
        hash = md5_digest(&hash);
    }
    let mut data = pad_password(user_pw);
    for i in 0..20u8 {
        let mut iter_key = [0u8; 16];
        for (k, &b) in hash.iter().enumerate() {
            iter_key[k] = b ^ i;
        }
        let enc = rc4_crypt(&iter_key, &data);
        data.copy_from_slice(&enc);
    }
    data
}

fn compute_file_key_r3(
    user_pw: &str,
    owner_entry: &[u8; 32],
    p_int: i32,
    doc_id: [u8; 16],
) -> [u8; 16] {
    let mut buf = Vec::with_capacity(84);
    buf.extend_from_slice(&pad_password(user_pw));
    buf.extend_from_slice(owner_entry);
    buf.extend_from_slice(&p_int.to_le_bytes());
    buf.extend_from_slice(&doc_id);
    let mut hash = md5_digest(&buf);
    for _ in 0..50 {
        hash = md5_digest(&hash);
    }
    hash
}

fn compute_user_entry_r3(file_key: &[u8; 16], doc_id: [u8; 16]) -> [u8; 32] {
    let mut msg = Vec::with_capacity(48);
    msg.extend_from_slice(&PDF_PASSWORD_PAD);
    msg.extend_from_slice(&doc_id);
    let mut block = md5_digest(&msg);
    for i in 0..20u8 {
        let mut iter_key = [0u8; 16];
        for (k, &b) in file_key.iter().enumerate() {
            iter_key[k] = b ^ i;
        }
        let enc = rc4_crypt(&iter_key, &block);
        block.copy_from_slice(&enc);
    }
    let mut out = [0u8; 32];
    out[..16].copy_from_slice(&block);
    out[16..].copy_from_slice(&PDF_PASSWORD_PAD[..16]);
    out
}

fn derive_deterministic_iv(key: &[u8; 16], obj_id: u32, generation: u16) -> [u8; 16] {
    let mut seed = Vec::with_capacity(22);
    seed.extend_from_slice(key);
    seed.extend_from_slice(&obj_id.to_be_bytes());
    seed.extend_from_slice(&generation.to_be_bytes());
    md5_digest(&seed)
}

/// Applies PNG Up predictor (`/Predictor 12`) to fixed-width `row_width` rows.
pub fn encode_png_up_predictor(raw: &[u8], row_width: usize) -> Vec<u8> {
    if row_width == 0 || raw.is_empty() {
        return Vec::new();
    }
    let rows = raw.len().div_ceil(row_width);
    let mut out = Vec::with_capacity(rows * (row_width + 1));
    let mut prev = vec![0u8; row_width];
    for r in 0..rows {
        out.push(2u8);
        let base = r * row_width;
        for (c, prev_byte) in prev.iter_mut().enumerate() {
            let cur = raw.get(base + c).copied().unwrap_or(0);
            out.push(cur.wrapping_sub(*prev_byte));
            *prev_byte = cur;
        }
    }
    out
}

/// Decodes PNG predictor (`/Predictor 10..15`, including Up 12) filtered rows back to raw bytes.
pub fn decode_png_predictor_rows(
    filtered: &[u8],
    row_width: usize,
) -> Result<Vec<u8>, crate::PdfError> {
    decode_png_predictor_rows_inner(filtered, row_width).map_err(crate::PdfError::from)
}

fn decode_png_predictor_rows_inner(filtered: &[u8], row_width: usize) -> Result<Vec<u8>, String> {
    if row_width == 0 {
        return Err(String::from("PNG predictor row_width cannot be 0"));
    }
    let stride = row_width + 1;
    if !filtered.len().is_multiple_of(stride) {
        return Err(String::from(
            "PNG predictor stream length not aligned to columns+1",
        ));
    }
    let rows = filtered.len() / stride;
    let mut out = Vec::with_capacity(rows * row_width);
    let mut prev = vec![0u8; row_width];
    for r in 0..rows {
        let row = &filtered[r * stride..(r + 1) * stride];
        let filter = row[0];
        let mut cur = vec![0u8; row_width];
        for c in 0..row_width {
            let x = row[c + 1];
            let a = if c > 0 { cur[c - 1] } else { 0 };
            let b = prev[c];
            let d = if c > 0 { prev[c - 1] } else { 0 };
            cur[c] = match filter {
                0 => x,
                1 => x.wrapping_add(a),
                2 => x.wrapping_add(b),
                3 => x.wrapping_add((((a as u16) + (b as u16)) / 2) as u8),
                4 => x.wrapping_add(paeth_byte(a, b, d)),
                _ => return Err(format!("unsupported PNG predictor filter {}", filter)),
            };
        }
        out.extend_from_slice(&cur);
        prev = cur;
    }
    Ok(out)
}

fn paeth_byte(a: u8, b: u8, c: u8) -> u8 {
    let p = (a as i32) + (b as i32) - (c as i32);
    let pa = (p - (a as i32)).abs();
    let pb = (p - (b as i32)).abs();
    let pc = (p - (c as i32)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Builds a PDF 1.5+ `/Type /XRef` stream encoded with PNG Up Predictor (`/Predictor 12`).
#[allow(clippy::too_many_arguments)]
pub fn build_predictor12_xref_stream(
    entries: &[XrefEntry],
    root_id: u32,
    info_id: Option<u32>,
    encrypt_id: Option<u32>,
    prev_xref_offset: Option<usize>,
    doc_id: [u8; 16],
    compress: bool,
) -> Result<Vec<u8>, crate::PdfError> {
    build_predictor12_xref_stream_inner(
        entries,
        root_id,
        info_id,
        encrypt_id,
        prev_xref_offset,
        doc_id,
        compress,
    )
    .map_err(crate::PdfError::from)
}

fn build_predictor12_xref_stream_inner(
    entries: &[XrefEntry],
    root_id: u32,
    info_id: Option<u32>,
    encrypt_id: Option<u32>,
    prev_xref_offset: Option<usize>,
    doc_id: [u8; 16],
    compress: bool,
) -> Result<Vec<u8>, String> {
    let mut raw = Vec::with_capacity(entries.len() * 7);
    for &e in entries {
        encode_xref_row(&mut raw, e);
    }
    let (payload, filter_clause) = if compress {
        let predicted = encode_png_up_predictor(&raw, 7);
        (
            zlib_ffi::deflate_zlib(&predicted, 6)?,
            " /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >>",
        )
    } else {
        (raw, "")
    };
    let hdr = format_xref_stream_header(
        entries.len(),
        root_id,
        info_id,
        encrypt_id,
        prev_xref_offset,
        doc_id,
        payload.len(),
        filter_clause,
    );
    let mut out = Vec::with_capacity(hdr.len() + payload.len() + 16);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(b"\nendstream");
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn format_xref_stream_header(
    size: usize,
    root_id: u32,
    info_id: Option<u32>,
    encrypt_id: Option<u32>,
    prev_xref_offset: Option<usize>,
    doc_id: [u8; 16],
    payload_len: usize,
    filter_clause: &str,
) -> String {
    let id_hex = bytes_to_hex(&doc_id);
    let mut extra = String::new();
    if let Some(iid) = info_id {
        let _ = write!(extra, " /Info {} 0 R", iid);
    }
    if let Some(eid) = encrypt_id {
        let _ = write!(extra, " /Encrypt {} 0 R", eid);
    }
    if let Some(prev) = prev_xref_offset {
        let _ = write!(extra, " /Prev {}", prev);
    }
    format!(
        "<< /Type /XRef /Size {} /W [1 4 2] /Root {} 0 R{} /ID [<{}> <{}>] /Length {}{} >>\nstream\n",
        size, root_id, extra, id_hex, id_hex, payload_len, filter_clause
    )
}

fn encode_xref_row(out: &mut Vec<u8>, e: XrefEntry) {
    match e {
        XrefEntry::Free {
            next_free_obj,
            generation,
        } => {
            out.push(0);
            out.extend_from_slice(&next_free_obj.to_be_bytes());
            out.extend_from_slice(&generation.to_be_bytes());
        }
        XrefEntry::InUse {
            byte_offset,
            generation,
        } => {
            out.push(1);
            out.extend_from_slice(&(byte_offset as u32).to_be_bytes());
            out.extend_from_slice(&generation.to_be_bytes());
        }
        XrefEntry::Compressed {
            obj_stm_id,
            index_in_stm,
        } => {
            out.push(2);
            out.extend_from_slice(&obj_stm_id.to_be_bytes());
            out.extend_from_slice(&index_in_stm.to_be_bytes());
        }
    }
}

/// Decodes `/W [w0 w1 w2]` cross-reference stream rows into `XrefEntry` records.
pub fn decode_xref_stream_entries(
    raw: &[u8],
    w: [usize; 3],
) -> Result<Vec<XrefEntry>, crate::PdfError> {
    decode_xref_stream_entries_inner(raw, w).map_err(crate::PdfError::from)
}

fn decode_xref_stream_entries_inner(raw: &[u8], w: [usize; 3]) -> Result<Vec<XrefEntry>, String> {
    let row_len = w[0] + w[1] + w[2];
    if row_len == 0 || !raw.len().is_multiple_of(row_len) {
        return Err(String::from("malformed /XRef stream row alignment"));
    }
    let count = raw.len() / row_len;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = i * row_len;
        let f0 = if w[0] == 0 {
            1u64
        } else {
            read_be_u64(&raw[base..base + w[0]])
        };
        let f1 = read_be_u64(&raw[base + w[0]..base + w[0] + w[1]]);
        let f2 = read_be_u64(&raw[base + w[0] + w[1]..base + row_len]);
        let entry = match f0 {
            0 => XrefEntry::Free {
                next_free_obj: f1 as u32,
                generation: f2 as u16,
            },
            1 => XrefEntry::InUse {
                byte_offset: f1,
                generation: f2 as u16,
            },
            2 => XrefEntry::Compressed {
                obj_stm_id: f1 as u32,
                index_in_stm: f2 as u16,
            },
            _ => XrefEntry::Free {
                next_free_obj: 0,
                generation: 65535,
            },
        };
        out.push(entry);
    }
    Ok(out)
}

fn read_be_u64(bytes: &[u8]) -> u64 {
    let mut acc = 0u64;
    for &b in bytes {
        acc = (acc << 8) | (b as u64);
    }
    acc
}

/// Unpacks an `/ObjStm` stream payload into `(object_id, body_bytes)` entries.
pub fn unpack_object_stream(
    payload: &[u8],
    n: usize,
    first: usize,
) -> Result<Vec<(u32, Vec<u8>)>, crate::PdfError> {
    unpack_object_stream_inner(payload, n, first).map_err(crate::PdfError::from)
}

fn unpack_object_stream_inner(
    payload: &[u8],
    n: usize,
    first: usize,
) -> Result<Vec<(u32, Vec<u8>)>, String> {
    if first > payload.len() {
        return Err(String::from("/ObjStm /First exceeds payload length"));
    }
    let header_str = String::from_utf8_lossy(&payload[..first]);
    let nums: Vec<usize> = header_str
        .split_whitespace()
        .filter_map(|t| t.parse::<usize>().ok())
        .collect();
    if nums.len() < n * 2 {
        return Err(String::from("/ObjStm header contains fewer pairs than /N"));
    }
    let body = &payload[first..];
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let oid = nums[i * 2] as u32;
        let rel_start = nums[i * 2 + 1];
        let rel_end = if i + 1 < n {
            nums[(i + 1) * 2 + 1]
        } else {
            body.len()
        };
        if rel_start > rel_end || rel_end > body.len() {
            return Err(String::from("/ObjStm object slice out of bounds"));
        }
        out.push((oid, body[rel_start..rel_end].trim_ascii().to_vec()));
    }
    Ok(out)
}

/// Writes a full PDF 1.7 document using compressed `/ObjStm` batches and a `/Type /XRef` stream.
pub(crate) fn finalize_pdf_with_compressed_xref(
    objects: &[Vec<u8>],
    root_id: u32,
    info_id: Option<u32>,
    encrypt_id: Option<u32>,
    doc_id: [u8; 16],
    compress: bool,
) -> Result<Vec<u8>, crate::PdfError> {
    finalize_pdf_with_compressed_xref_inner(objects, root_id, info_id, encrypt_id, doc_id, compress)
        .map_err(crate::PdfError::from)
}

fn finalize_pdf_with_compressed_xref_inner(
    objects: &[Vec<u8>],
    root_id: u32,
    info_id: Option<u32>,
    encrypt_id: Option<u32>,
    doc_id: [u8; 16],
    compress: bool,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(16_384);
    out.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
    let free = XrefEntry::Free {
        next_free_obj: 0,
        generation: 65535,
    };
    let mut entries = vec![free; objects.len() + 1];
    let packable = write_uncompressed_objects(&mut out, objects, root_id, encrypt_id, &mut entries);
    let next_oid = write_object_stream_batches(
        &mut out,
        &packable,
        (objects.len() + 1) as u32,
        compress,
        &mut entries,
    )?;
    let xref_offset = out.len();
    entries.push(XrefEntry::InUse {
        byte_offset: xref_offset as u64,
        generation: 0,
    });
    let xref_body = build_predictor12_xref_stream(
        &entries, root_id, info_id, encrypt_id, None, doc_id, compress,
    )?;
    write_indirect_object(&mut out, next_oid, &xref_body);
    let tail = format!("startxref\n{}\n%%EOF\n", xref_offset);
    out.extend_from_slice(tail.as_bytes());
    Ok(out)
}

fn write_uncompressed_objects<'a>(
    out: &mut Vec<u8>,
    objects: &'a [Vec<u8>],
    root_id: u32,
    encrypt_id: Option<u32>,
    entries: &mut [XrefEntry],
) -> Vec<(u32, &'a [u8])> {
    let mut packable = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        let oid = (i + 1) as u32;
        let is_eligible = oid != root_id
            && Some(oid) != encrypt_id
            && !body.windows(7).any(|w| w == b"stream\n")
            && !body.is_empty();
        if is_eligible {
            packable.push((oid, body.as_slice()));
        } else {
            let off = out.len() as u64;
            write_indirect_object(out, oid, body);
            entries[oid as usize] = XrefEntry::InUse {
                byte_offset: off,
                generation: 0,
            };
        }
    }
    packable
}

fn write_object_stream_batches(
    out: &mut Vec<u8>,
    packable: &[(u32, &[u8])],
    mut next_oid: u32,
    compress: bool,
    entries: &mut Vec<XrefEntry>,
) -> Result<u32, String> {
    for chunk in packable.chunks(64) {
        let stm_id = next_oid;
        next_oid += 1;
        let stm_body = pack_object_stream(chunk, compress)?;
        let off = out.len() as u64;
        write_indirect_object(out, stm_id, &stm_body);
        entries.push(XrefEntry::InUse {
            byte_offset: off,
            generation: 0,
        });
        for (slot, &(oid, _)) in chunk.iter().enumerate() {
            entries[oid as usize] = XrefEntry::Compressed {
                obj_stm_id: stm_id,
                index_in_stm: slot as u16,
            };
        }
    }
    Ok(next_oid)
}

fn write_indirect_object(out: &mut Vec<u8>, oid: u32, body: &[u8]) {
    let hdr = format!("{} 0 obj\n", oid);
    out.extend_from_slice(hdr.as_bytes());
    out.extend_from_slice(body);
    out.extend_from_slice(b"\nendobj\n");
}

/// Appends an ISO 32000-1 incremental update (`%%EOF` delta) onto an existing PDF buffer.
pub fn append_incremental_update(
    base_pdf: &[u8],
    updated_objects: &[(u32, Vec<u8>)],
    root_id: u32,
    info_id: Option<u32>,
) -> Result<Vec<u8>, crate::PdfError> {
    let prev_xref = find_last_startxref(base_pdf)
        .ok_or_else(|| crate::PdfError::from("base PDF missing startxref offset"))?;
    let mut out = base_pdf.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let mut max_oid = root_id.max(info_id.unwrap_or(0));
    let mut offsets: Vec<(u32, usize)> = Vec::with_capacity(updated_objects.len());
    for (oid, body) in updated_objects {
        max_oid = max_oid.max(*oid);
        offsets.push((*oid, out.len()));
        write_indirect_object(&mut out, *oid, body);
    }
    offsets.sort_by_key(|&(oid, _)| oid);
    let new_xref_off = out.len();
    out.extend_from_slice(b"xref\n");
    for (oid, off) in offsets {
        let sec = format!("{} 1\n{:010} 00000 n \n", oid, off);
        out.extend_from_slice(sec.as_bytes());
    }
    let info_clause = match info_id {
        Some(i) => format!(" /Info {} 0 R", i),
        None => String::new(),
    };
    let trailer = format!(
        "trailer\n<< /Size {} /Root {} 0 R{} /Prev {} >>\nstartxref\n{}\n%%EOF\n",
        max_oid + 1,
        root_id,
        info_clause,
        prev_xref,
        new_xref_off
    );
    out.extend_from_slice(trailer.as_bytes());
    Ok(out)
}

/// Extracts the byte offset following the final `startxref` marker in a PDF byte buffer.
pub fn find_last_startxref(pdf: &[u8]) -> Option<usize> {
    let needle = b"startxref";
    let pos = pdf.windows(needle.len()).rposition(|w| w == needle)?;
    let tail = String::from_utf8_lossy(&pdf[pos + needle.len()..]);
    tail.split_whitespace().next()?.parse::<usize>().ok()
}

/// Pure-Rust RFC 1321 MD5 message digest.
pub fn md5_digest(input: &[u8]) -> [u8; 16] {
    let mut state: [u32; 4] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476];
    let mut padded = input.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&((input.len() as u64) * 8).to_le_bytes());
    for block in padded.as_chunks::<64>().0 {
        md5_compress(&mut state, block);
    }
    let mut out = [0u8; 16];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn md5_compress(state: &mut [u32; 4], block: &[u8]) {
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xD76A_A478,
        0xE8C7_B756,
        0x2420_70DB,
        0xC1BD_CEEE,
        0xF57C_0FAF,
        0x4787_C62A,
        0xA830_4613,
        0xFD46_9501,
        0x6980_98D8,
        0x8B44_F7AF,
        0xFFFF_5BB1,
        0x895C_D7BE,
        0x6B90_1122,
        0xFD98_7193,
        0xA679_438E,
        0x49B4_0821,
        0xF61E_2562,
        0xC040_B340,
        0x265E_5A51,
        0xE9B6_C7AA,
        0xD62F_105D,
        0x0244_1453,
        0xD8A1_E681,
        0xE7D3_FBC8,
        0x21E1_CDE6,
        0xC337_07D6,
        0xF4D5_0D87,
        0x455A_14ED,
        0xA9E3_E905,
        0xFCEF_A3F8,
        0x676F_02D9,
        0x8D2A_4C8A,
        0xFFFA_3942,
        0x8771_F681,
        0x6D9D_6122,
        0xFDE5_380C,
        0xA4BE_EA44,
        0x4BDE_CFA9,
        0xF6BB_4B60,
        0xBEBF_BC70,
        0x289B_7EC6,
        0xEAA1_27FA,
        0xD4EF_3085,
        0x0488_1D05,
        0xD9D4_D039,
        0xE6DB_99E5,
        0x1FA2_7CF8,
        0xC4AC_5665,
        0xF429_2244,
        0x432A_FF97,
        0xAB94_23A7,
        0xFC93_A039,
        0x655B_59C3,
        0x8F0C_CC92,
        0xFFEF_F47D,
        0x8584_5DD1,
        0x6FA8_7E4F,
        0xFE2C_E6E0,
        0xA301_4314,
        0x4E08_11A1,
        0xF753_7E82,
        0xBD3A_F235,
        0x2AD7_D2BB,
        0xEB86_D391,
    ];
    let mut m = [0u32; 16];
    for i in 0..16 {
        m[i] = u32::from_le_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }
    let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);
    for i in 0..64 {
        let (f, g) = match i {
            0..=15 => ((b & c) | ((!b) & d), i),
            16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
            32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
            _ => (c ^ (b | (!d)), (7 * i) % 16),
        };
        let tmp = d;
        d = c;
        c = b;
        b = b.wrapping_add(
            a.wrapping_add(f)
                .wrapping_add(K[i])
                .wrapping_add(m[g])
                .rotate_left(SHIFTS[i]),
        );
        a = tmp;
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
}

/// Pure-Rust RC4 symmetric stream cipher.
pub fn rc4_crypt(key: &[u8], data: &[u8]) -> Vec<u8> {
    if key.is_empty() {
        return data.to_vec();
    }
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j: u8 = 0;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let mut out = Vec::with_capacity(data.len());
    let (mut i, mut j) = (0u8, 0u8);
    for &b in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        let k = s[s[i as usize].wrapping_add(s[j as usize]) as usize];
        out.push(b ^ k);
    }
    out
}

/// Pure-Rust FIPS-197 AES-128-CBC encryption with PKCS#7 padding.
pub fn aes128_cbc_encrypt(key: &[u8; 16], iv: &[u8; 16], plaintext: &[u8]) -> Vec<u8> {
    let rk = aes128_key_expand(key);
    let pad = 16 - (plaintext.len() % 16);
    let mut padded = Vec::with_capacity(plaintext.len() + pad);
    padded.extend_from_slice(plaintext);
    padded.resize(plaintext.len() + pad, pad as u8);
    let mut out = Vec::with_capacity(padded.len());
    let mut prev = *iv;
    for blk in padded.as_chunks::<16>().0 {
        let mut x = [0u8; 16];
        for i in 0..16 {
            x[i] = blk[i] ^ prev[i];
        }
        let enc = aes128_encrypt_block(&x, &rk);
        out.extend_from_slice(&enc);
        prev = enc;
    }
    out
}

/// Pure-Rust FIPS-197 AES-128-CBC decryption with PKCS#7 unpadding verification.
pub fn aes128_cbc_decrypt(
    key: &[u8; 16],
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, crate::PdfError> {
    aes128_cbc_decrypt_inner(key, iv, ciphertext).map_err(crate::PdfError::from)
}

fn aes128_cbc_decrypt_inner(
    key: &[u8; 16],
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, String> {
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(16) {
        return Err(String::from("AES-128-CBC ciphertext not 16-byte aligned"));
    }
    let rk = aes128_key_expand(key);
    let mut out = Vec::with_capacity(ciphertext.len());
    let mut prev = *iv;
    for blk in ciphertext.as_chunks::<16>().0 {
        let mut c = [0u8; 16];
        c.copy_from_slice(blk);
        let dec = aes128_decrypt_block(&c, &rk);
        for i in 0..16 {
            out.push(dec[i] ^ prev[i]);
        }
        prev = c;
    }
    let pad = *out
        .last()
        .ok_or_else(|| String::from("empty AES plaintext"))? as usize;
    if pad == 0 || pad > 16 || pad > out.len() {
        return Err(String::from("invalid PKCS#7 padding length"));
    }
    if !out[out.len() - pad..].iter().all(|&b| b as usize == pad) {
        return Err(String::from("corrupted PKCS#7 padding bytes"));
    }
    out.truncate(out.len() - pad);
    Ok(out)
}

#[inline]
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1B;
        }
        b >>= 1;
    }
    p
}

#[inline]
fn aes_sbox(x: u8) -> u8 {
    let inv = gf_inv(x);
    inv ^ inv.rotate_left(1) ^ inv.rotate_left(2) ^ inv.rotate_left(3) ^ inv.rotate_left(4) ^ 0x63
}

#[inline]
fn aes_inv_sbox(y: u8) -> u8 {
    let t = y.rotate_left(1) ^ y.rotate_left(3) ^ y.rotate_left(6) ^ 0x05;
    gf_inv(t)
}

fn gf_inv(x: u8) -> u8 {
    if x == 0 {
        return 0;
    }
    let mut r = 1u8;
    let mut b = x;
    let mut exp = 254u8;
    while exp > 0 {
        if (exp & 1) != 0 {
            r = gf_mul(r, b);
        }
        b = gf_mul(b, b);
        exp >>= 1;
    }
    r
}

fn aes128_key_expand(key: &[u8; 16]) -> [[u8; 16]; 11] {
    let mut rk = [[0u8; 16]; 11];
    rk[0] = *key;
    let mut rcon = 1u8;
    for r in 1..=10 {
        let prev = rk[r - 1];
        let mut t = [
            aes_sbox(prev[13]) ^ rcon,
            aes_sbox(prev[14]),
            aes_sbox(prev[15]),
            aes_sbox(prev[12]),
        ];
        rcon = gf_mul(rcon, 2);
        for c in 0..4 {
            for k in 0..4 {
                rk[r][c * 4 + k] = prev[c * 4 + k] ^ t[k];
            }
            t.copy_from_slice(&rk[r][c * 4..c * 4 + 4]);
        }
    }
    rk
}

fn aes128_encrypt_block(input: &[u8; 16], rk: &[[u8; 16]; 11]) -> [u8; 16] {
    let mut s = *input;
    add_round_key(&mut s, &rk[0]);
    for round_key in &rk[1..10] {
        for b in &mut s {
            *b = aes_sbox(*b);
        }
        shift_rows(&mut s);
        mix_columns(&mut s);
        add_round_key(&mut s, round_key);
    }
    for b in &mut s {
        *b = aes_sbox(*b);
    }
    shift_rows(&mut s);
    add_round_key(&mut s, &rk[10]);
    s
}

fn aes128_decrypt_block(input: &[u8; 16], rk: &[[u8; 16]; 11]) -> [u8; 16] {
    let mut s = *input;
    add_round_key(&mut s, &rk[10]);
    for round_key in rk[1..10].iter().rev() {
        inv_shift_rows(&mut s);
        for b in &mut s {
            *b = aes_inv_sbox(*b);
        }
        add_round_key(&mut s, round_key);
        inv_mix_columns(&mut s);
    }
    inv_shift_rows(&mut s);
    for b in &mut s {
        *b = aes_inv_sbox(*b);
    }
    add_round_key(&mut s, &rk[0]);
    s
}

#[inline]
fn add_round_key(s: &mut [u8; 16], rk: &[u8; 16]) {
    for i in 0..16 {
        s[i] ^= rk[i];
    }
}

fn shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    s[1] = t[5];
    s[5] = t[9];
    s[9] = t[13];
    s[13] = t[1];
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    s[3] = t[15];
    s[7] = t[3];
    s[11] = t[7];
    s[15] = t[11];
}

fn inv_shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    s[1] = t[13];
    s[5] = t[1];
    s[9] = t[5];
    s[13] = t[9];
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    s[3] = t[7];
    s[7] = t[11];
    s[11] = t[15];
    s[15] = t[3];
}

fn mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let i = c * 4;
        let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
        s[i] = gf_mul(a0, 2) ^ gf_mul(a1, 3) ^ a2 ^ a3;
        s[i + 1] = a0 ^ gf_mul(a1, 2) ^ gf_mul(a2, 3) ^ a3;
        s[i + 2] = a0 ^ a1 ^ gf_mul(a2, 2) ^ gf_mul(a3, 3);
        s[i + 3] = gf_mul(a0, 3) ^ a1 ^ a2 ^ gf_mul(a3, 2);
    }
}

fn inv_mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let i = c * 4;
        let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
        s[i] = gf_mul(a0, 14) ^ gf_mul(a1, 11) ^ gf_mul(a2, 13) ^ gf_mul(a3, 9);
        s[i + 1] = gf_mul(a0, 9) ^ gf_mul(a1, 14) ^ gf_mul(a2, 11) ^ gf_mul(a3, 13);
        s[i + 2] = gf_mul(a0, 13) ^ gf_mul(a1, 9) ^ gf_mul(a2, 14) ^ gf_mul(a3, 11);
        s[i + 3] = gf_mul(a0, 11) ^ gf_mul(a1, 13) ^ gf_mul(a2, 9) ^ gf_mul(a3, 14);
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(s, "{:02X}", b);
    }
    s
}

/// Verifies whether `candidate_user_pw` matches a compiled PDF security handler `/U` entry.
pub fn verify_user_password(
    sec: &CompiledPdfSecurity,
    candidate_user_pw: &str,
    doc_id: [u8; 16],
) -> bool {
    let key = compute_file_key_r3(
        candidate_user_pw,
        &sec.owner_entry,
        sec.permission_int,
        doc_id,
    );
    let expected_u = compute_user_entry_r3(&key, doc_id);
    expected_u[..16] == sec.user_entry[..16]
}

/// Recovers the padded user password from `/O` using `candidate_owner_pw` and verifies `/U`.
pub fn verify_owner_password(
    sec: &CompiledPdfSecurity,
    candidate_owner_pw: &str,
    doc_id: [u8; 16],
) -> bool {
    let mut hash = md5_digest(&pad_password(candidate_owner_pw));
    for _ in 0..50 {
        hash = md5_digest(&hash);
    }
    let mut data = sec.owner_entry;
    for i in (0..20u8).rev() {
        let mut iter_key = [0u8; 16];
        for (k, &b) in hash.iter().enumerate() {
            iter_key[k] = b ^ i;
        }
        let dec = rc4_crypt(&iter_key, &data);
        data.copy_from_slice(&dec);
    }
    let mut buf = Vec::with_capacity(84);
    buf.extend_from_slice(&data);
    buf.extend_from_slice(&sec.owner_entry);
    buf.extend_from_slice(&sec.permission_int.to_le_bytes());
    buf.extend_from_slice(&doc_id);
    let mut fkey = md5_digest(&buf);
    for _ in 0..50 {
        fkey = md5_digest(&fkey);
    }
    let expected_u = compute_user_entry_r3(&fkey, doc_id);
    expected_u[..16] == sec.user_entry[..16]
}

/// Pure-Rust FIPS 180-4 SHA-256 cryptographic hash digest.
pub fn sha256_digest(input: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6A09_E667,
        0xBB67_AE85,
        0x3C6E_F372,
        0xA54F_F53A,
        0x510E_527F,
        0x9B05_688C,
        0x1F83_D9AB,
        0x5BE0_CD19,
    ];
    let mut padded = input.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&((input.len() as u64) * 8).to_be_bytes());
    for block in padded.as_chunks::<64>().0 {
        sha256_compress(&mut h, block);
    }
    let mut out = [0u8; 32];
    for (i, w) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
    }
    out
}

fn sha256_compress(h: &mut [u32; 8], block: &[u8]) {
    const K: [u32; 64] = [
        0x428A_2F98,
        0x7137_4491,
        0xB5C0_FBCF,
        0xE9B5_DBA5,
        0x3956_C25B,
        0x59F1_11F1,
        0x923F_82A4,
        0xAB1C_5ED5,
        0xD807_AA98,
        0x1283_5B01,
        0x2431_85BE,
        0x550C_7DC3,
        0x72BE_5D74,
        0x80DE_B1FE,
        0x9BDC_06A7,
        0xC19B_F174,
        0xE49B_69C1,
        0xEFBE_4786,
        0x0FC1_9DC6,
        0x240C_A1CC,
        0x2DE9_2C6F,
        0x4A74_84AA,
        0x5CB0_A9DC,
        0x76F9_88DA,
        0x983E_5152,
        0xA831_C66D,
        0xB003_27C8,
        0xBF59_7FC7,
        0xC6E0_0BF3,
        0xD5A7_9147,
        0x06CA_6351,
        0x1429_2967,
        0x27B7_0A85,
        0x2E1B_2138,
        0x4D2C_6DFC,
        0x5338_0D13,
        0x650A_7354,
        0x766A_0ABB,
        0x81C2_C92E,
        0x9272_2C85,
        0xA2BF_E8A1,
        0xA81A_664B,
        0xC24B_8B70,
        0xC76C_51A3,
        0xD192_E819,
        0xD699_0624,
        0xF40E_3585,
        0x106A_A070,
        0x19A4_C116,
        0x1E37_6C08,
        0x2748_774C,
        0x34B0_BCB5,
        0x391C_0CB3,
        0x4ED8_AA4A,
        0x5B9C_CA4F,
        0x682E_6FF3,
        0x748F_82EE,
        0x78A5_636F,
        0x84C8_7814,
        0x8CC7_0208,
        0x90BE_FFFA,
        0xA450_6CEB,
        0xBEF9_A3F7,
        0xC671_78F2,
    ];
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hv] = *h;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = hv
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        hv = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    let acc = [a, b, c, d, e, f, g, hv];
    for i in 0..8 {
        h[i] = h[i].wrapping_add(acc[i]);
    }
}

/// Encrypts the raw stream bytes inside an indirect stream object body using `sec`.
pub fn encrypt_pdf_indirect_stream(
    sec: &CompiledPdfSecurity,
    obj_id: u32,
    obj_body: &[u8],
) -> Option<Vec<u8>> {
    let s_pos = obj_body.windows(7).position(|w| w == b"stream\n")?;
    let start = s_pos + 7;
    let e_rel = obj_body[start..]
        .windows(10)
        .position(|w| w == b"\nendstream")?;
    let encrypted = sec.encrypt_payload(obj_id, 0, &obj_body[start..start + e_rel]);
    let dict_str = String::from_utf8_lossy(&obj_body[..s_pos]);
    let updated_dict = replace_pdf_length(&dict_str, encrypted.len());
    let mut out = Vec::with_capacity(updated_dict.len() + encrypted.len() + 20);
    out.extend_from_slice(updated_dict.as_bytes());
    out.extend_from_slice(b"stream\n");
    out.extend_from_slice(&encrypted);
    out.extend_from_slice(b"\nendstream");
    Some(out)
}

fn replace_pdf_length(dict: &str, new_len: usize) -> String {
    let Some(pos) = dict.find("/Length ") else {
        return dict.to_string();
    };
    let after = &dict[pos + 8..];
    let digits_len = after.bytes().take_while(|b| b.is_ascii_digit()).count();
    format!(
        "{}/Length {}{}",
        &dict[..pos],
        new_len,
        &after[digits_len..]
    )
}
