// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use crate::{crc32_ieee, zlib_ffi, OpcError, PackageLimits};

const SIG_LOCAL_FILE_HEADER: u32 = 0x0403_4B50;
const SIG_CENTRAL_DIR_HEADER: u32 = 0x0201_4B50;
const SIG_EOCD32: u32 = 0x0605_4B50;
const SIG_ZIP64_EOCD: u32 = 0x0606_4B50;
const SIG_ZIP64_LOCATOR: u32 = 0x0706_4B50;
const EXTRA_TAG_ZIP64: u16 = 0x0001;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntryDescriptor {
    pub normalized_name: String,
    pub raw_name: String,
    pub method: u16,
    pub gp_flags: u16,
    pub crc32_expected: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub data_start_offset: u64,
    pub data_end_offset: u64,
    pub is_zip64: bool,
    pub is_symlink: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipPreflightReport {
    pub is_zip64_archive: bool,
    pub central_dir_offset: u64,
    pub central_dir_size: u64,
    pub total_entries: usize,
    pub total_compressed_bytes: u64,
    pub total_uncompressed_bytes: u64,
    pub max_entry_ratio: usize,
    pub overlapping_ranges: usize,
    pub entries: Vec<ZipEntryDescriptor>,
}

#[inline]
fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    if off + 2 > buf.len() {
        None
    } else {
        Some(u16::from_le_bytes([buf[off], buf[off + 1]]))
    }
}

#[inline]
fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    if off + 4 > buf.len() {
        None
    } else {
        Some(u32::from_le_bytes([
            buf[off],
            buf[off + 1],
            buf[off + 2],
            buf[off + 3],
        ]))
    }
}

#[inline]
fn read_u64_le(buf: &[u8], off: usize) -> Option<u64> {
    if off + 8 > buf.len() {
        None
    } else {
        Some(u64::from_le_bytes([
            buf[off],
            buf[off + 1],
            buf[off + 2],
            buf[off + 3],
            buf[off + 4],
            buf[off + 5],
            buf[off + 6],
            buf[off + 7],
        ]))
    }
}

pub fn locate_eocd32(archive: &[u8]) -> Option<usize> {
    if archive.len() < 22 {
        return None;
    }
    let min_off = archive.len().saturating_sub(65_557);
    let mut pos = archive.len() - 22;
    loop {
        if read_u32_le(archive, pos) == Some(SIG_EOCD32) {
            let comment_len = read_u16_le(archive, pos + 20)? as usize;
            if pos + 22 + comment_len == archive.len() {
                return Some(pos);
            }
        }
        if pos == min_off {
            break;
        }
        pos -= 1;
    }
    None
}

pub fn locate_zip64_eocd(archive: &[u8], eocd32_pos: usize) -> Option<(u64, u64, u64)> {
    if eocd32_pos < 20 {
        return None;
    }
    let loc_pos = eocd32_pos - 20;
    if read_u32_le(archive, loc_pos) != Some(SIG_ZIP64_LOCATOR) {
        return None;
    }
    let z64_off = read_u64_le(archive, loc_pos + 8)? as usize;
    if z64_off + 56 > archive.len() {
        return None;
    }
    if read_u32_le(archive, z64_off) != Some(SIG_ZIP64_EOCD) {
        return None;
    }
    let total_entries = read_u64_le(archive, z64_off + 32)?;
    let cd_size = read_u64_le(archive, z64_off + 40)?;
    let cd_offset = read_u64_le(archive, z64_off + 48)?;
    Some((total_entries, cd_size, cd_offset))
}

pub fn sanitize_and_validate_zip_path(raw: &str) -> Result<String, OpcError> {
    if raw.is_empty() || raw.contains('\0') {
        return Err(OpcError::PathTraversalOrInvalidName(raw.to_string()));
    }
    let unified = raw.replace('\\', "/");
    if unified.starts_with('/') || unified.contains(':') {
        return Err(OpcError::PathTraversalOrInvalidName(raw.to_string()));
    }
    let mut parts = Vec::new();
    for seg in unified.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(OpcError::PathTraversalOrInvalidName(raw.to_string()));
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return Err(OpcError::PathTraversalOrInvalidName(raw.to_string()));
    }
    Ok(parts.join("/"))
}

fn parse_zip64_extra_field(
    extra: &[u8],
    need_uncomp: bool,
    need_comp: bool,
    need_lhoff: bool,
) -> Option<(Option<u64>, Option<u64>, Option<u64>)> {
    let mut cursor = 0usize;
    while cursor + 4 <= extra.len() {
        let tag = read_u16_le(extra, cursor)?;
        let sz = read_u16_le(extra, cursor + 2)? as usize;
        cursor += 4;
        if cursor + sz > extra.len() {
            return None;
        }
        if tag == EXTRA_TAG_ZIP64 {
            let block = &extra[cursor..cursor + sz];
            let mut bpos = 0usize;
            let u = if need_uncomp {
                let v = read_u64_le(block, bpos)?;
                bpos += 8;
                Some(v)
            } else {
                None
            };
            let c = if need_comp {
                let v = read_u64_le(block, bpos)?;
                bpos += 8;
                Some(v)
            } else {
                None
            };
            let o = if need_lhoff {
                let v = read_u64_le(block, bpos)?;
                Some(v)
            } else {
                None
            };
            return Some((u, c, o));
        }
        cursor += sz;
    }
    None
}

fn is_unix_symlink_attr(version_made_by: u16, external_attr: u32) -> bool {
    let host_os = version_made_by >> 8;
    if host_os == 3 || host_os == 19 {
        let mode = (external_attr >> 16) & 0o170000;
        mode == 0o120000
    } else {
        false
    }
}

pub fn preflight_zip_archive(
    archive: &[u8],
    limits: &PackageLimits,
) -> Result<ZipPreflightReport, OpcError> {
    let eocd_pos = locate_eocd32(archive).ok_or(OpcError::NotAZipArchive)?;
    let entries16 = read_u16_le(archive, eocd_pos + 10).ok_or(OpcError::NotAZipArchive)?;
    let cd_size32 = read_u32_le(archive, eocd_pos + 12).ok_or(OpcError::NotAZipArchive)?;
    let cd_off32 = read_u32_le(archive, eocd_pos + 16).ok_or(OpcError::NotAZipArchive)?;

    let (is_zip64_archive, expected_count, cd_size, cd_offset) =
        if entries16 == 0xFFFF || cd_size32 == 0xFFFF_FFFF || cd_off32 == 0xFFFF_FFFF {
            let (cnt, sz, off) =
                locate_zip64_eocd(archive, eocd_pos).ok_or(OpcError::NotAZipArchive)?;
            (true, cnt as usize, sz, off)
        } else if let Some((cnt, sz, off)) = locate_zip64_eocd(archive, eocd_pos) {
            (true, cnt as usize, sz, off)
        } else {
            (false, entries16 as usize, cd_size32 as u64, cd_off32 as u64)
        };

    if expected_count > limits.max_entries {
        return Err(OpcError::EntryFlood {
            count: expected_count,
            limit: limits.max_entries,
        });
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or(OpcError::NotAZipArchive)?;
    if (cd_end as usize) > archive.len() {
        return Err(OpcError::NotAZipArchive);
    }

    let mut cursor = cd_offset as usize;
    let cd_limit = cd_end as usize;
    let mut entries = Vec::with_capacity(expected_count.min(4096));
    let mut seen_names = BTreeSet::new();
    let mut total_comp = 0u64;
    let mut total_uncomp = 0u64;
    let mut max_ratio = 1usize;

    while cursor < cd_limit {
        if read_u32_le(archive, cursor) != Some(SIG_CENTRAL_DIR_HEADER) {
            return Err(OpcError::NotAZipArchive);
        }
        let ver_made = read_u16_le(archive, cursor + 4).ok_or(OpcError::NotAZipArchive)?;
        let gp_flags = read_u16_le(archive, cursor + 8).ok_or(OpcError::NotAZipArchive)?;
        let method = read_u16_le(archive, cursor + 10).ok_or(OpcError::NotAZipArchive)?;
        let crc32_expected = read_u32_le(archive, cursor + 16).ok_or(OpcError::NotAZipArchive)?;
        let comp32 = read_u32_le(archive, cursor + 20).ok_or(OpcError::NotAZipArchive)?;
        let uncomp32 = read_u32_le(archive, cursor + 24).ok_or(OpcError::NotAZipArchive)?;
        let name_len = read_u16_le(archive, cursor + 28).ok_or(OpcError::NotAZipArchive)? as usize;
        let extra_len = read_u16_le(archive, cursor + 30).ok_or(OpcError::NotAZipArchive)? as usize;
        let comment_len =
            read_u16_le(archive, cursor + 32).ok_or(OpcError::NotAZipArchive)? as usize;
        let ext_attr = read_u32_le(archive, cursor + 38).ok_or(OpcError::NotAZipArchive)?;
        let lhoff32 = read_u32_le(archive, cursor + 42).ok_or(OpcError::NotAZipArchive)?;

        let name_end = cursor
            .checked_add(46)
            .and_then(|v| v.checked_add(name_len))
            .ok_or(OpcError::NotAZipArchive)?;
        let extra_end = name_end
            .checked_add(extra_len)
            .ok_or(OpcError::NotAZipArchive)?;
        let meta_end = extra_end
            .checked_add(comment_len)
            .ok_or(OpcError::NotAZipArchive)?;
        if meta_end > cd_limit {
            return Err(OpcError::NotAZipArchive);
        }
        let raw_name = std::str::from_utf8(&archive[cursor + 46..name_end])
            .map_err(|_| OpcError::PathTraversalOrInvalidName(String::from("<non-utf8>")))?
            .to_string();
        let extra_slice = &archive[name_end..extra_end];
        cursor = meta_end;

        if (gp_flags & 0x0041) != 0 || method == 99 {
            return Err(OpcError::EncryptedZipEntryForbidden(raw_name));
        }
        if raw_name.ends_with('/') {
            continue;
        }
        if is_unix_symlink_attr(ver_made, ext_attr) {
            return Err(OpcError::PathTraversalOrInvalidName(raw_name));
        }

        let norm_name = sanitize_and_validate_zip_path(&raw_name)?;
        if !seen_names.insert(norm_name.to_ascii_lowercase()) {
            return Err(OpcError::DuplicatePartName(norm_name));
        }
        if method != 0 && method != 8 {
            return Err(OpcError::UnsupportedCompressionMethod(method));
        }

        let need_u = uncomp32 == 0xFFFF_FFFF;
        let need_c = comp32 == 0xFFFF_FFFF;
        let need_o = lhoff32 == 0xFFFF_FFFF;
        let is_z64 = need_u || need_c || need_o;
        let (uncompressed_size, compressed_size, local_header_offset) = if is_z64 {
            let (zu, zc, zo) = parse_zip64_extra_field(extra_slice, need_u, need_c, need_o)
                .ok_or(OpcError::NotAZipArchive)?;
            (
                zu.unwrap_or(uncomp32 as u64),
                zc.unwrap_or(comp32 as u64),
                zo.unwrap_or(lhoff32 as u64),
            )
        } else {
            (uncomp32 as u64, comp32 as u64, lhoff32 as u64)
        };

        if uncompressed_size > (limits.max_part_uncompressed_bytes as u64) {
            return Err(OpcError::PartTooLarge {
                part: norm_name,
                limit: limits.max_part_uncompressed_bytes,
            });
        }
        total_uncomp = total_uncomp.saturating_add(uncompressed_size);
        total_comp = total_comp.saturating_add(compressed_size);
        if total_uncomp > (limits.max_total_uncompressed_bytes as u64) {
            return Err(OpcError::TotalSizeLimitExceeded {
                limit: limits.max_total_uncompressed_bytes,
            });
        }

        let ratio = if compressed_size == 0 {
            uncompressed_size as usize
        } else {
            (uncompressed_size / compressed_size.max(1)) as usize
        };
        if uncompressed_size > 65_536 && ratio > limits.max_compression_ratio {
            return Err(OpcError::CompressionRatioBomb {
                part: norm_name,
                ratio,
            });
        }
        if ratio > max_ratio {
            max_ratio = ratio;
        }

        let lh_pos = usize::try_from(local_header_offset).map_err(|_| OpcError::NotAZipArchive)?;
        let lh_hdr_end = lh_pos.checked_add(30).ok_or(OpcError::NotAZipArchive)?;
        if lh_hdr_end > archive.len() || read_u32_le(archive, lh_pos) != Some(SIG_LOCAL_FILE_HEADER)
        {
            return Err(OpcError::NotAZipArchive);
        }
        let lh_gp_flags = read_u16_le(archive, lh_pos + 6).ok_or(OpcError::NotAZipArchive)?;
        if (lh_gp_flags & 0x0041) != 0 {
            return Err(OpcError::EncryptedZipEntryForbidden(raw_name));
        }
        let lh_method = read_u16_le(archive, lh_pos + 8).ok_or(OpcError::NotAZipArchive)?;
        if lh_method != method {
            return Err(OpcError::NotAZipArchive);
        }
        let lh_crc = read_u32_le(archive, lh_pos + 14).ok_or(OpcError::NotAZipArchive)?;
        let lh_comp32 = read_u32_le(archive, lh_pos + 18).ok_or(OpcError::NotAZipArchive)?;
        let lh_uncomp32 = read_u32_le(archive, lh_pos + 22).ok_or(OpcError::NotAZipArchive)?;
        let lh_name_len =
            read_u16_le(archive, lh_pos + 26).ok_or(OpcError::NotAZipArchive)? as usize;
        let lh_extra_len =
            read_u16_le(archive, lh_pos + 28).ok_or(OpcError::NotAZipArchive)? as usize;
        let lh_name_end = lh_hdr_end
            .checked_add(lh_name_len)
            .ok_or(OpcError::NotAZipArchive)?;
        let data_start_usize = lh_name_end
            .checked_add(lh_extra_len)
            .ok_or(OpcError::NotAZipArchive)?;
        if data_start_usize > archive.len()
            || &archive[lh_hdr_end..lh_name_end] != raw_name.as_bytes()
        {
            return Err(OpcError::NotAZipArchive);
        }
        if (lh_gp_flags & 0x0008) == 0 {
            if lh_crc != crc32_expected {
                return Err(OpcError::NotAZipArchive);
            }
            if lh_comp32 != 0xFFFF_FFFF && (lh_comp32 as u64) != compressed_size {
                return Err(OpcError::NotAZipArchive);
            }
            if lh_uncomp32 != 0xFFFF_FFFF && (lh_uncomp32 as u64) != uncompressed_size {
                return Err(OpcError::NotAZipArchive);
            }
        }
        let data_start = data_start_usize as u64;
        let data_end = data_start
            .checked_add(compressed_size)
            .ok_or(OpcError::NotAZipArchive)?;
        if data_end > cd_offset || (data_end as usize) > archive.len() {
            return Err(OpcError::NotAZipArchive);
        }

        entries.push(ZipEntryDescriptor {
            normalized_name: norm_name,
            raw_name,
            method,
            gp_flags,
            crc32_expected,
            compressed_size,
            uncompressed_size,
            local_header_offset,
            data_start_offset: data_start,
            data_end_offset: data_end,
            is_zip64: is_z64,
            is_symlink: false,
        });
        if entries.len() > limits.max_entries {
            return Err(OpcError::EntryFlood {
                count: entries.len(),
                limit: limits.max_entries,
            });
        }
    }

    let overlapping_ranges = count_overlapping_entry_ranges(&entries);
    if overlapping_ranges > 0 {
        return Err(OpcError::NotAZipArchive);
    }

    Ok(ZipPreflightReport {
        is_zip64_archive,
        central_dir_offset: cd_offset,
        central_dir_size: cd_size,
        total_entries: entries.len(),
        total_compressed_bytes: total_comp,
        total_uncompressed_bytes: total_uncomp,
        max_entry_ratio: max_ratio,
        overlapping_ranges,
        entries,
    })
}

fn count_overlapping_entry_ranges(entries: &[ZipEntryDescriptor]) -> usize {
    if entries.len() < 2 {
        return 0;
    }
    let mut ranges: Vec<(u64, u64)> = entries
        .iter()
        .map(|e| (e.local_header_offset, e.data_end_offset))
        .collect();
    ranges.sort_by_key(|r| (r.0, r.1));
    let mut overlaps = 0usize;
    let mut prev_end = ranges[0].1;
    for &(start, end) in &ranges[1..] {
        if start < prev_end {
            overlaps += 1;
        }
        if end > prev_end {
            prev_end = end;
        }
    }
    overlaps
}

pub fn extract_verified_entry_bytes(
    archive: &[u8],
    desc: &ZipEntryDescriptor,
    max_uncompressed: usize,
) -> Result<Vec<u8>, OpcError> {
    let slice = &archive[desc.data_start_offset as usize..desc.data_end_offset as usize];
    let decoded = match desc.method {
        0 => slice.to_vec(),
        8 => zlib_ffi::inflate_raw_bounded(slice, max_uncompressed)
            .map_err(|e| OpcError::DecompressionFailed(e.to_string()))?,
        other => return Err(OpcError::UnsupportedCompressionMethod(other)),
    };
    let actual_crc = crc32_ieee(&decoded);
    if actual_crc != desc.crc32_expected {
        return Err(OpcError::CrcMismatch {
            part: desc.normalized_name.clone(),
        });
    }
    Ok(decoded)
}

pub fn build_deterministic_zip64_archive(
    parts: &[(String, Vec<u8>)],
    force_zip64: bool,
) -> Vec<u8> {
    let mut sorted: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    sorted.sort_by_key(|(a, _)| *a);

    let fixed_dos_time: u16 = 0x0000;
    let fixed_dos_date: u16 = 0x5821;
    let mut out = Vec::with_capacity(8192);
    let mut cd = Vec::with_capacity(2048);
    let use_z64 = force_zip64 || sorted.len() >= 0xFFFF;

    for (name, raw) in &sorted {
        let lhoff = out.len() as u64;
        let crc = crc32_ieee(raw);
        let compressed = zlib_ffi::deflate_raw(raw, 6).unwrap_or_else(|_| raw.to_vec());
        let (method, payload): (u16, &[u8]) = if compressed.len() < raw.len() {
            (8, &compressed)
        } else {
            (0, raw)
        };
        let name_bytes = name.as_bytes();
        let ver_needed: u16 = if use_z64 { 45 } else { 20 };

        out.extend_from_slice(&SIG_LOCAL_FILE_HEADER.to_le_bytes());
        out.extend_from_slice(&ver_needed.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&fixed_dos_time.to_le_bytes());
        out.extend_from_slice(&fixed_dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        if use_z64 {
            out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&EXTRA_TAG_ZIP64.to_le_bytes());
            out.extend_from_slice(&16u16.to_le_bytes());
            out.extend_from_slice(&(raw.len() as u64).to_le_bytes());
            out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        } else {
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
        }
        out.extend_from_slice(payload);

        cd.extend_from_slice(&SIG_CENTRAL_DIR_HEADER.to_le_bytes());
        cd.extend_from_slice(&ver_needed.to_le_bytes());
        cd.extend_from_slice(&ver_needed.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&fixed_dos_time.to_le_bytes());
        cd.extend_from_slice(&fixed_dos_date.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        if use_z64 {
            cd.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            cd.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&28u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            cd.extend_from_slice(name_bytes);
            cd.extend_from_slice(&EXTRA_TAG_ZIP64.to_le_bytes());
            cd.extend_from_slice(&24u16.to_le_bytes());
            cd.extend_from_slice(&(raw.len() as u64).to_le_bytes());
            cd.extend_from_slice(&(payload.len() as u64).to_le_bytes());
            cd.extend_from_slice(&lhoff.to_le_bytes());
        } else {
            cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(lhoff as u32).to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
    }

    let cd_off = out.len() as u64;
    let cd_sz = cd.len() as u64;
    out.extend_from_slice(&cd);

    if use_z64 {
        let z64_eocd_off = out.len() as u64;
        out.extend_from_slice(&SIG_ZIP64_EOCD.to_le_bytes());
        out.extend_from_slice(&44u64.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(sorted.len() as u64).to_le_bytes());
        out.extend_from_slice(&(sorted.len() as u64).to_le_bytes());
        out.extend_from_slice(&cd_sz.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());

        out.extend_from_slice(&SIG_ZIP64_LOCATOR.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&z64_eocd_off.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());

        out.extend_from_slice(&SIG_EOCD32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    } else {
        out.extend_from_slice(&SIG_EOCD32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(sorted.len() as u16).to_le_bytes());
        out.extend_from_slice(&(sorted.len() as u16).to_le_bytes());
        out.extend_from_slice(&(cd_sz as u32).to_le_bytes());
        out.extend_from_slice(&(cd_off as u32).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}
