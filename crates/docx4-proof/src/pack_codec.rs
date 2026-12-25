// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fail-closed binary & text dictionary pack codec with magic header, version tag, dual
//! CRC32-IEEE + FNV-1a-64 integrity checksums, and delta dictionary patch encoding/decoding
//! (`Add`, `Remove`, `Ignore` entries with locale tags and strict untrusted-input bounds).

use crate::affix::HunspellDictionary;
use crate::custom_dic::CustomDictionary;
use std::collections::BTreeMap;
use std::fmt;

/// Magic bytes identifying a binary dictionary pack (`D4PK`).
pub const PACK_MAGIC: [u8; 4] = *b"D4PK";
/// Magic bytes identifying a binary delta dictionary patch (`D4DP`).
pub const PATCH_MAGIC: [u8; 4] = *b"D4DP";
/// Current binary/text codec wire format version.
pub const CODEC_VERSION: u16 = 1;
/// Hard upper bound on total payload bytes accepted from untrusted binary input (16 MiB).
pub const MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
/// Hard upper bound on metadata or delta entries per container.
pub const MAX_ENTRIES: usize = 100_000;
/// Hard upper bound on short field string lengths (locale, word, flags, metadata key/value).
pub const MAX_FIELD_STRING_BYTES: usize = 4_096;
/// Hard upper bound on `.aff` or `.dic` text blob lengths (8 MiB).
pub const MAX_BLOB_STRING_BYTES: usize = 8 * 1024 * 1024;

const HEADER_LEN: usize = 24;

/// Error returned when decoding or encoding fails integrity or safety bounds checks.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CodecError {
    InvalidMagic,
    UnsupportedVersion(u16),
    TruncatedInput,
    TrailingBytes(usize),
    ChecksumMismatch { expected: u32, actual: u32 },
    HashMismatch { expected: u64, actual: u64 },
    PayloadLimitExceeded(usize),
    EntryLimitExceeded(usize),
    StringLimitExceeded(usize),
    InvalidUtf8,
    InvalidOpTag(u8),
    MalformedText { line: usize, detail: String },
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic => write!(f, "invalid pack/patch magic header"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported codec version {}", v),
            Self::TruncatedInput => write!(f, "truncated binary input"),
            Self::TrailingBytes(n) => write!(f, "unexpected {} trailing byte(s)", n),
            Self::ChecksumMismatch { expected, actual } => {
                write!(f, "CRC32 mismatch: {:08x} != {:08x}", expected, actual)
            }
            Self::HashMismatch { expected, actual } => {
                write!(f, "FNV-1a mismatch: {:016x} != {:016x}", expected, actual)
            }
            Self::PayloadLimitExceeded(n) => write!(f, "payload size {} exceeds limit", n),
            Self::EntryLimitExceeded(n) => write!(f, "entry count {} exceeds limit", n),
            Self::StringLimitExceeded(n) => write!(f, "string length {} exceeds limit", n),
            Self::InvalidUtf8 => write!(f, "invalid UTF-8 sequence"),
            Self::InvalidOpTag(t) => write!(f, "unknown delta op tag {}", t),
            Self::MalformedText { line, detail } => {
                write!(f, "malformed text line {}: {}", line, detail)
            }
        }
    }
}

impl std::error::Error for CodecError {}

/// Serializable dictionary language pack containing `.aff`, `.dic`, locale, and metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictionaryPack {
    pub locale: String,
    pub version_label: String,
    pub aff_text: String,
    pub dic_text: String,
    pub metadata: BTreeMap<String, String>,
}

/// Kind of mutation carried by a delta dictionary entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeltaOpKind {
    Add,
    Remove,
    Ignore,
}

impl DeltaOpKind {
    fn to_tag(self) -> u8 {
        match self {
            Self::Add => 1,
            Self::Remove => 2,
            Self::Ignore => 3,
        }
    }
    fn from_tag(tag: u8) -> Result<Self, CodecError> {
        match tag {
            1 => Ok(Self::Add),
            2 => Ok(Self::Remove),
            3 => Ok(Self::Ignore),
            o => Err(CodecError::InvalidOpTag(o)),
        }
    }
    fn as_kw(self) -> &'static str {
        match self {
            Self::Add => "ADD",
            Self::Remove => "REM",
            Self::Ignore => "IGN",
        }
    }
    fn from_kw(kw: &str) -> Option<Self> {
        match kw {
            "ADD" => Some(Self::Add),
            "REM" | "REMOVE" => Some(Self::Remove),
            "IGN" | "IGNORE" => Some(Self::Ignore),
            _ => None,
        }
    }
}

/// Single locale-tagged delta dictionary entry (`Add`, `Remove`, or `Ignore`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaEntry {
    pub op: DeltaOpKind,
    pub locale: String,
    pub word: String,
    pub flags: String,
}

/// Ordered sequence of delta dictionary patch operations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DictionaryDeltaPatch {
    pub base_locale: String,
    pub sequence: u64,
    pub entries: Vec<DeltaEntry>,
}

/// Summary counters returned after applying a delta dictionary patch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeltaApplyReport {
    pub added: usize,
    pub removed: usize,
    pub ignored: usize,
}

/// Computes the 64-bit FNV-1a digest over `data`.
pub fn fnv1a_64(data: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in data {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Computes standard IEEE 802.3 CRC-32 checksum over `data`.
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// Encodes a `DictionaryPack` into the checksummed binary `D4PK` wire format.
pub fn encode_pack_binary(pack: &DictionaryPack) -> Result<Vec<u8>, CodecError> {
    validate_pack_bounds(pack)?;
    let mut payload = Vec::new();
    write_str(&mut payload, &pack.locale, MAX_FIELD_STRING_BYTES)?;
    write_str(&mut payload, &pack.version_label, MAX_FIELD_STRING_BYTES)?;
    write_str(&mut payload, &pack.aff_text, MAX_BLOB_STRING_BYTES)?;
    write_str(&mut payload, &pack.dic_text, MAX_BLOB_STRING_BYTES)?;
    payload.extend_from_slice(&(pack.metadata.len() as u32).to_le_bytes());
    for (k, v) in &pack.metadata {
        write_str(&mut payload, k, MAX_FIELD_STRING_BYTES)?;
        write_str(&mut payload, v, MAX_FIELD_STRING_BYTES)?;
    }
    wrap_frame(PACK_MAGIC, &payload)
}

/// Decodes and verifies a binary `D4PK` dictionary pack, rejecting corruption or oversized inputs.
pub fn decode_pack_binary(bytes: &[u8]) -> Result<DictionaryPack, CodecError> {
    let payload = unwrap_frame(PACK_MAGIC, bytes)?;
    let mut cur = Cursor::new(payload);
    let locale = cur.read_str(MAX_FIELD_STRING_BYTES)?;
    let version_label = cur.read_str(MAX_FIELD_STRING_BYTES)?;
    let aff_text = cur.read_str(MAX_BLOB_STRING_BYTES)?;
    let dic_text = cur.read_str(MAX_BLOB_STRING_BYTES)?;
    let meta_count = cur.read_u32()? as usize;
    if meta_count > MAX_ENTRIES {
        return Err(CodecError::EntryLimitExceeded(meta_count));
    }
    let mut metadata = BTreeMap::new();
    for _ in 0..meta_count {
        let k = cur.read_str(MAX_FIELD_STRING_BYTES)?;
        let v = cur.read_str(MAX_FIELD_STRING_BYTES)?;
        metadata.insert(k, v);
    }
    cur.ensure_done()?;
    Ok(DictionaryPack {
        locale,
        version_label,
        aff_text,
        dic_text,
        metadata,
    })
}

/// Encodes a `DictionaryPack` into a human-readable checksummed text format.
pub fn encode_pack_text(pack: &DictionaryPack) -> Result<String, CodecError> {
    validate_pack_bounds(pack)?;
    let body = build_pack_text_body(pack);
    Ok(format!(
        "DOCX4-PACK v{}\nCRC32: {:08x}\nFNV1A: {:016x}\n{}",
        CODEC_VERSION,
        crc32_ieee(body.as_bytes()),
        fnv1a_64(body.as_bytes()),
        body
    ))
}

/// Decodes and verifies a text-encoded `DictionaryPack`.
pub fn decode_pack_text(text: &str) -> Result<DictionaryPack, CodecError> {
    if text.len() > MAX_PAYLOAD_BYTES {
        return Err(CodecError::PayloadLimitExceeded(text.len()));
    }
    let (crc, fnv, body_start) = parse_text_header(text, "DOCX4-PACK")?;
    let body = &text[body_start..];
    verify_checksums(body.as_bytes(), crc, fnv)?;
    parse_pack_text_body(body)
}

/// Encodes a `DictionaryDeltaPatch` into the checksummed binary `D4DP` wire format.
pub fn encode_patch_binary(patch: &DictionaryDeltaPatch) -> Result<Vec<u8>, CodecError> {
    if patch.entries.len() > MAX_ENTRIES {
        return Err(CodecError::EntryLimitExceeded(patch.entries.len()));
    }
    let mut payload = Vec::new();
    write_str(&mut payload, &patch.base_locale, MAX_FIELD_STRING_BYTES)?;
    payload.extend_from_slice(&patch.sequence.to_le_bytes());
    payload.extend_from_slice(&(patch.entries.len() as u32).to_le_bytes());
    for e in &patch.entries {
        payload.push(e.op.to_tag());
        write_str(&mut payload, &e.locale, MAX_FIELD_STRING_BYTES)?;
        write_str(&mut payload, &e.word, MAX_FIELD_STRING_BYTES)?;
        write_str(&mut payload, &e.flags, MAX_FIELD_STRING_BYTES)?;
    }
    wrap_frame(PATCH_MAGIC, &payload)
}

/// Decodes and verifies a binary `D4DP` delta dictionary patch.
pub fn decode_patch_binary(bytes: &[u8]) -> Result<DictionaryDeltaPatch, CodecError> {
    let payload = unwrap_frame(PATCH_MAGIC, bytes)?;
    let mut cur = Cursor::new(payload);
    let base_locale = cur.read_str(MAX_FIELD_STRING_BYTES)?;
    let sequence = cur.read_u64()?;
    let count = cur.read_u32()? as usize;
    if count > MAX_ENTRIES {
        return Err(CodecError::EntryLimitExceeded(count));
    }
    let mut entries = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let op = DeltaOpKind::from_tag(cur.read_u8()?)?;
        let locale = cur.read_str(MAX_FIELD_STRING_BYTES)?;
        let word = cur.read_str(MAX_FIELD_STRING_BYTES)?;
        let flags = cur.read_str(MAX_FIELD_STRING_BYTES)?;
        entries.push(DeltaEntry {
            op,
            locale,
            word,
            flags,
        });
    }
    cur.ensure_done()?;
    Ok(DictionaryDeltaPatch {
        base_locale,
        sequence,
        entries,
    })
}

/// Encodes a `DictionaryDeltaPatch` into a checksummed line-oriented text format.
pub fn encode_patch_text(patch: &DictionaryDeltaPatch) -> Result<String, CodecError> {
    if patch.entries.len() > MAX_ENTRIES {
        return Err(CodecError::EntryLimitExceeded(patch.entries.len()));
    }
    let mut body = format!(
        "BASE_LOCALE: {}\nSEQUENCE: {}\n",
        patch.base_locale, patch.sequence
    );
    for e in &patch.entries {
        let loc = if e.locale.is_empty() { "-" } else { &e.locale };
        if e.flags.is_empty() {
            body.push_str(&format!("{} {} {}\n", e.op.as_kw(), loc, e.word));
        } else {
            body.push_str(&format!(
                "{} {} {} {}\n",
                e.op.as_kw(),
                loc,
                e.word,
                e.flags
            ));
        }
    }
    Ok(format!(
        "DOCX4-PATCH v{}\nCRC32: {:08x}\nFNV1A: {:016x}\n{}",
        CODEC_VERSION,
        crc32_ieee(body.as_bytes()),
        fnv1a_64(body.as_bytes()),
        body
    ))
}

/// Decodes and verifies a text-encoded `DictionaryDeltaPatch`.
pub fn decode_patch_text(text: &str) -> Result<DictionaryDeltaPatch, CodecError> {
    if text.len() > MAX_PAYLOAD_BYTES {
        return Err(CodecError::PayloadLimitExceeded(text.len()));
    }
    let (crc, fnv, body_start) = parse_text_header(text, "DOCX4-PATCH")?;
    let body = &text[body_start..];
    verify_checksums(body.as_bytes(), crc, fnv)?;
    parse_patch_text_body(body)
}

/// Applies a `DictionaryDeltaPatch` to a `CustomDictionary` (add, remove, or session-ignore).
pub fn apply_delta_patch_to_custom_dic(
    patch: &DictionaryDeltaPatch,
    dic: &mut CustomDictionary,
) -> DeltaApplyReport {
    let mut report = DeltaApplyReport::default();
    for entry in &patch.entries {
        let (lid, word) = (locale_to_opt_lcid(&entry.locale), entry.word.trim());
        if word.is_empty() {
            continue;
        }
        match entry.op {
            DeltaOpKind::Add => {
                match lid {
                    Some(l) => dic.add_word_for_lid(l, word),
                    None => dic.add_word(word),
                }
                report.added += 1;
            }
            DeltaOpKind::Remove => {
                if remove_from_custom_dic(dic, lid, word) {
                    report.removed += 1;
                }
            }
            DeltaOpKind::Ignore => {
                dic.ignore_all(word);
                report.ignored += 1;
            }
        }
    }
    report
}

/// Applies a `DictionaryDeltaPatch` directly onto a `HunspellDictionary` stem table.
pub fn apply_delta_patch_to_hunspell(
    patch: &DictionaryDeltaPatch,
    dict: &mut HunspellDictionary,
    target_locale: &str,
) -> DeltaApplyReport {
    let mut report = DeltaApplyReport::default();
    let target_norm = target_locale.trim().replace('-', "_").to_ascii_lowercase();
    for entry in patch
        .entries
        .iter()
        .filter(|e| locale_matches(&e.locale, &target_norm))
    {
        apply_hunspell_entry(dict, entry, &mut report);
    }
    report
}

fn apply_hunspell_entry(
    dict: &mut HunspellDictionary,
    e: &DeltaEntry,
    report: &mut DeltaApplyReport,
) {
    let stem = dict.normalize_input(e.word.trim());
    if stem.is_empty() {
        return;
    }
    let low = stem.to_lowercase();
    match e.op {
        DeltaOpKind::Add | DeltaOpKind::Ignore => {
            let flags = dict.decode_flag_set(&e.flags);
            let list = dict.lower_to_exact.entry(low).or_default();
            if !list.iter().any(|x| x == &stem) {
                list.push(stem.clone());
            }
            dict.stems.entry(stem).or_default().push(flags);
            if e.op == DeltaOpKind::Add {
                report.added += 1;
            } else {
                report.ignored += 1;
            }
        }
        DeltaOpKind::Remove => {
            if dict.stems.remove(&stem).is_some() {
                if let Some(ex) = dict.lower_to_exact.get_mut(&low) {
                    ex.retain(|x| x != &stem);
                }
                report.removed += 1;
            }
        }
    }
}

/// Coalesces multiple ordered delta patches into a single compacted patch per `(locale, word)`.
pub fn coalesce_delta_patches(patches: &[DictionaryDeltaPatch]) -> DictionaryDeltaPatch {
    let base_locale = patches
        .first()
        .map(|p| p.base_locale.clone())
        .unwrap_or_default();
    let sequence = patches.iter().map(|p| p.sequence).max().unwrap_or(0);
    let mut latest: BTreeMap<(String, String), DeltaEntry> = BTreeMap::new();
    for patch in patches {
        for e in &patch.entries {
            latest.insert(
                (e.locale.to_ascii_lowercase(), e.word.to_lowercase()),
                e.clone(),
            );
        }
    }
    DictionaryDeltaPatch {
        base_locale,
        sequence,
        entries: latest.into_values().collect(),
    }
}

/// Computes a deterministic `DictionaryDeltaPatch` transforming `base` into `updated`.
pub fn diff_hunspell_dictionaries(
    base: &HunspellDictionary,
    updated: &HunspellDictionary,
    locale: &str,
    sequence: u64,
) -> DictionaryDeltaPatch {
    let mut entries = Vec::new();
    let mut removed: Vec<&String> = base
        .stems
        .keys()
        .filter(|k| !updated.stems.contains_key(*k))
        .collect();
    removed.sort();
    for word in removed {
        entries.push(DeltaEntry {
            op: DeltaOpKind::Remove,
            locale: locale.to_string(),
            word: word.clone(),
            flags: String::new(),
        });
    }
    let mut added: Vec<&String> = updated
        .stems
        .keys()
        .filter(|k| !base.stems.contains_key(*k))
        .collect();
    added.sort();
    for word in added {
        let flags = updated
            .stems
            .get(word)
            .and_then(|s| s.first())
            .map(|f| encode_ascii_flags(f))
            .unwrap_or_default();
        entries.push(DeltaEntry {
            op: DeltaOpKind::Add,
            locale: locale.to_string(),
            word: word.clone(),
            flags,
        });
    }
    DictionaryDeltaPatch {
        base_locale: locale.to_string(),
        sequence,
        entries,
    }
}

fn encode_ascii_flags(flags: &[u32]) -> String {
    flags
        .iter()
        .filter_map(|&f| char::from_u32(f))
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn validate_pack_bounds(pack: &DictionaryPack) -> Result<(), CodecError> {
    if pack.locale.len() > MAX_FIELD_STRING_BYTES {
        return Err(CodecError::StringLimitExceeded(pack.locale.len()));
    }
    if pack.version_label.len() > MAX_FIELD_STRING_BYTES {
        return Err(CodecError::StringLimitExceeded(pack.version_label.len()));
    }
    if pack.aff_text.len() > MAX_BLOB_STRING_BYTES {
        return Err(CodecError::StringLimitExceeded(pack.aff_text.len()));
    }
    if pack.dic_text.len() > MAX_BLOB_STRING_BYTES {
        return Err(CodecError::StringLimitExceeded(pack.dic_text.len()));
    }
    if pack.metadata.len() > MAX_ENTRIES {
        return Err(CodecError::EntryLimitExceeded(pack.metadata.len()));
    }
    Ok(())
}

fn wrap_frame(magic: [u8; 4], payload: &[u8]) -> Result<Vec<u8>, CodecError> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(CodecError::PayloadLimitExceeded(payload.len()));
    }
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&magic);
    out.extend_from_slice(&CODEC_VERSION.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&crc32_ieee(payload).to_le_bytes());
    out.extend_from_slice(&fnv1a_64(payload).to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

fn unwrap_frame(expected_magic: [u8; 4], bytes: &[u8]) -> Result<&[u8], CodecError> {
    if bytes.len() > HEADER_LEN + MAX_PAYLOAD_BYTES {
        return Err(CodecError::PayloadLimitExceeded(bytes.len()));
    }
    if bytes.len() < HEADER_LEN {
        return Err(CodecError::TruncatedInput);
    }
    if bytes[0..4] != expected_magic {
        return Err(CodecError::InvalidMagic);
    }
    let ver = u16::from_le_bytes([bytes[4], bytes[5]]);
    if ver != CODEC_VERSION {
        return Err(CodecError::UnsupportedVersion(ver));
    }
    let plen = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if plen > MAX_PAYLOAD_BYTES {
        return Err(CodecError::PayloadLimitExceeded(plen));
    }
    let rem = bytes.len() - HEADER_LEN;
    if rem < plen {
        return Err(CodecError::TruncatedInput);
    }
    if rem > plen {
        return Err(CodecError::TrailingBytes(rem - plen));
    }
    let crc = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let fnv = u64::from_le_bytes([
        bytes[16], bytes[17], bytes[18], bytes[19], bytes[20], bytes[21], bytes[22], bytes[23],
    ]);
    let payload = &bytes[HEADER_LEN..];
    verify_checksums(payload, crc, fnv)?;
    Ok(payload)
}

fn verify_checksums(
    payload: &[u8],
    expected_crc: u32,
    expected_fnv: u64,
) -> Result<(), CodecError> {
    let actual_crc = crc32_ieee(payload);
    if actual_crc != expected_crc {
        return Err(CodecError::ChecksumMismatch {
            expected: expected_crc,
            actual: actual_crc,
        });
    }
    let actual_fnv = fnv1a_64(payload);
    if actual_fnv != expected_fnv {
        return Err(CodecError::HashMismatch {
            expected: expected_fnv,
            actual: actual_fnv,
        });
    }
    Ok(())
}

fn write_str(buf: &mut Vec<u8>, s: &str, max_len: usize) -> Result<(), CodecError> {
    if s.len() > max_len {
        return Err(CodecError::StringLimitExceeded(s.len()));
    }
    buf.extend_from_slice(&(s.len() as u32).to_le_bytes());
    buf.extend_from_slice(s.as_bytes());
    Ok(())
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn read_exact(&mut self, n: usize) -> Result<&'a [u8], CodecError> {
        let end = self.pos.checked_add(n).ok_or(CodecError::TruncatedInput)?;
        if end > self.data.len() {
            return Err(CodecError::TruncatedInput);
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn read_u8(&mut self) -> Result<u8, CodecError> {
        Ok(self.read_exact(1)?[0])
    }
    fn read_u32(&mut self) -> Result<u32, CodecError> {
        let b = self.read_exact(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn read_u64(&mut self) -> Result<u64, CodecError> {
        let b = self.read_exact(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn read_str(&mut self, max_len: usize) -> Result<String, CodecError> {
        let len = self.read_u32()? as usize;
        if len > max_len {
            return Err(CodecError::StringLimitExceeded(len));
        }
        std::str::from_utf8(self.read_exact(len)?)
            .map(str::to_string)
            .map_err(|_| CodecError::InvalidUtf8)
    }
    fn ensure_done(&self) -> Result<(), CodecError> {
        if self.pos < self.data.len() {
            return Err(CodecError::TrailingBytes(self.data.len() - self.pos));
        }
        Ok(())
    }
}

fn build_pack_text_body(pack: &DictionaryPack) -> String {
    let mut body = format!("LOCALE: {}\nVERSION: {}\n", pack.locale, pack.version_label);
    for (k, v) in &pack.metadata {
        body.push_str(&format!("META: {}={}\n", k, v));
    }
    body.push_str("--- AFF ---\n");
    push_escaped(&mut body, &pack.aff_text);
    body.push_str("--- DIC ---\n");
    push_escaped(&mut body, &pack.dic_text);
    body.push_str("--- END ---\n");
    body
}

fn push_escaped(out: &mut String, section: &str) {
    for line in section.split('\n') {
        if line.starts_with("--- ") || line.starts_with('\\') {
            out.push('\\');
        }
        out.push_str(line);
        out.push('\n');
    }
}

fn parse_text_header(text: &str, prefix: &str) -> Result<(u32, u64, usize), CodecError> {
    let mut lines = text.split_inclusive('\n');
    let l1 = lines.next().ok_or(CodecError::TruncatedInput)?;
    let l2 = lines.next().ok_or(CodecError::TruncatedInput)?;
    let l3 = lines.next().ok_or(CodecError::TruncatedInput)?;
    if l1.trim() != format!("{} v{}", prefix, CODEC_VERSION) {
        return Err(CodecError::InvalidMagic);
    }
    let crc_hex = l2
        .trim()
        .strip_prefix("CRC32:")
        .ok_or_else(|| malformed(2, "missing CRC32"))?;
    let fnv_hex = l3
        .trim()
        .strip_prefix("FNV1A:")
        .ok_or_else(|| malformed(3, "missing FNV1A"))?;
    let crc =
        u32::from_str_radix(crc_hex.trim(), 16).map_err(|_| malformed(2, "invalid CRC32 hex"))?;
    let fnv =
        u64::from_str_radix(fnv_hex.trim(), 16).map_err(|_| malformed(3, "invalid FNV1A hex"))?;
    Ok((crc, fnv, l1.len() + l2.len() + l3.len()))
}

fn parse_pack_text_body(body: &str) -> Result<DictionaryPack, CodecError> {
    let (mut locale, mut version, mut metadata) = (String::new(), String::new(), BTreeMap::new());
    let (mut aff, mut dic, mut state) = (Vec::new(), Vec::new(), 0u8);
    for (idx, line) in body.lines().enumerate() {
        match (state, line) {
            (0, "--- AFF ---") => state = 1,
            (1, "--- DIC ---") => state = 2,
            (2, "--- END ---") => state = 3,
            (0, _) => parse_pack_meta(line, idx + 4, &mut locale, &mut version, &mut metadata)?,
            (1, _) => aff.push(line.strip_prefix('\\').unwrap_or(line)),
            (2, _) => dic.push(line.strip_prefix('\\').unwrap_or(line)),
            _ => {}
        }
    }
    if state != 3 {
        return Err(malformed(0, "missing --- END ---"));
    }
    let pack = DictionaryPack {
        locale,
        version_label: version,
        aff_text: aff.join("\n"),
        dic_text: dic.join("\n"),
        metadata,
    };
    validate_pack_bounds(&pack)?;
    Ok(pack)
}

fn parse_pack_meta(
    line: &str,
    ln: usize,
    locale: &mut String,
    version: &mut String,
    metadata: &mut BTreeMap<String, String>,
) -> Result<(), CodecError> {
    if let Some(v) = line.strip_prefix("LOCALE:") {
        *locale = v.trim().to_string();
    } else if let Some(v) = line.strip_prefix("VERSION:") {
        *version = v.trim().to_string();
    } else if let Some(v) = line.strip_prefix("META:") {
        let (k, val) = v
            .trim()
            .split_once('=')
            .ok_or_else(|| malformed(ln, "META requires key=value"))?;
        if metadata.len() >= MAX_ENTRIES {
            return Err(CodecError::EntryLimitExceeded(metadata.len() + 1));
        }
        metadata.insert(k.trim().to_string(), val.trim().to_string());
    }
    Ok(())
}

fn parse_patch_text_body(body: &str) -> Result<DictionaryDeltaPatch, CodecError> {
    let (mut base_locale, mut sequence, mut entries) = (String::new(), 0u64, Vec::new());
    for (idx, raw) in body.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(v) = line.strip_prefix("BASE_LOCALE:") {
            base_locale = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("SEQUENCE:") {
            sequence = v
                .trim()
                .parse::<u64>()
                .map_err(|_| malformed(idx + 4, "invalid SEQUENCE"))?;
        } else {
            if entries.len() >= MAX_ENTRIES {
                return Err(CodecError::EntryLimitExceeded(entries.len() + 1));
            }
            entries.push(parse_patch_entry(line, idx + 4)?);
        }
    }
    Ok(DictionaryDeltaPatch {
        base_locale,
        sequence,
        entries,
    })
}

fn parse_patch_entry(line: &str, ln: usize) -> Result<DeltaEntry, CodecError> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 3 {
        return Err(malformed(ln, "expected OP LOCALE WORD"));
    }
    let op = DeltaOpKind::from_kw(parts[0])
        .ok_or_else(|| malformed(ln, &format!("unknown op '{}'", parts[0])))?;
    let locale = if parts[1] == "-" {
        String::new()
    } else {
        parts[1].to_string()
    };
    let (word, flags) = (
        parts[2].to_string(),
        parts.get(3).copied().unwrap_or("").to_string(),
    );
    if locale.len() > MAX_FIELD_STRING_BYTES
        || word.len() > MAX_FIELD_STRING_BYTES
        || flags.len() > MAX_FIELD_STRING_BYTES
    {
        return Err(CodecError::StringLimitExceeded(MAX_FIELD_STRING_BYTES + 1));
    }
    Ok(DeltaEntry {
        op,
        locale,
        word,
        flags,
    })
}

fn malformed(line: usize, detail: &str) -> CodecError {
    CodecError::MalformedText {
        line,
        detail: detail.to_string(),
    }
}

fn locale_to_opt_lcid(locale: &str) -> Option<u16> {
    let low = locale.trim().replace('-', "_").to_ascii_lowercase();
    if low.is_empty() || low == "*" || low == "global" {
        None
    } else if low.starts_with("ko") {
        Some(1042)
    } else if low.starts_with("en_gb") {
        Some(2057)
    } else if low.starts_with("en") {
        Some(1033)
    } else if low.starts_with("ja") {
        Some(1041)
    } else {
        None
    }
}

fn remove_from_custom_dic(dic: &mut CustomDictionary, lid: Option<u16>, word: &str) -> bool {
    let low = word.to_lowercase();
    if let Some(l) = lid {
        return dic
            .lid_words
            .get_mut(&l)
            .is_some_and(|set| set.remove(&low));
    }
    let mut removed = dic.global_lower.remove(&low);
    let before = dic.global_words.len();
    dic.global_words.retain(|w| !w.eq_ignore_ascii_case(word));
    removed |= dic.global_words.len() < before;
    removed |= dic.ignored_session_words.remove(&low);
    removed
}

fn locale_matches(entry_locale: &str, target_norm: &str) -> bool {
    let norm = entry_locale.trim().replace('-', "_").to_ascii_lowercase();
    norm.is_empty() || norm == "*" || norm == target_norm || target_norm.starts_with(&norm)
}
