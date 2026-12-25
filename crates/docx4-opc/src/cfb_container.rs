// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cmp::Ordering;
use std::collections::BTreeMap;

pub const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const FATSECT: u32 = 0xFFFF_FFFD;
const NOSTREAM: u32 = 0xFFFF_FFFF;
const MINI_STREAM_CUTOFF: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CfbContainerError {
    InvalidMagic,
    UnsupportedMajorVersion(u16),
    TruncatedSector,
    ChainCycleDetected,
    DirectoryCorruption,
}

impl std::fmt::Display for CfbContainerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMagic => write!(f, "invalid CFB magic header"),
            Self::UnsupportedMajorVersion(v) => write!(f, "unsupported CFB major version {}", v),
            Self::TruncatedSector => write!(f, "truncated CFB sector"),
            Self::ChainCycleDetected => write!(f, "CFB FAT chain cycle detected"),
            Self::DirectoryCorruption => write!(f, "corrupted CFB directory entry"),
        }
    }
}

impl std::error::Error for CfbContainerError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfbCompoundArchive {
    pub major_version: u16,
    pub sector_size: usize,
    pub streams: BTreeMap<String, Vec<u8>>,
}

pub fn cfb_name_cmp(a: &str, b: &str) -> Ordering {
    let au: Vec<u16> = a.encode_utf16().collect();
    let bu: Vec<u16> = b.encode_utf16().collect();
    match au.len().cmp(&bu.len()) {
        Ordering::Equal => {
            for (&ca, &cb) in au.iter().zip(bu.iter()) {
                let ua = upper_utf16_unit(ca);
                let ub = upper_utf16_unit(cb);
                match ua.cmp(&ub) {
                    Ordering::Equal => {}
                    non_eq => return non_eq,
                }
            }
            Ordering::Equal
        }
        non_eq => non_eq,
    }
}

fn upper_utf16_unit(u: u16) -> u16 {
    if (b'a' as u16..=b'z' as u16).contains(&u) {
        u - 32
    } else if let Some(ch) = char::from_u32(u as u32) {
        let mut up = ch.to_uppercase();
        if let (Some(first), None) = (up.next(), up.next()) {
            let code = first as u32;
            if code <= 0xFFFF {
                return code as u16;
            }
        }
        u
    } else {
        u
    }
}

impl CfbCompoundArchive {
    pub fn is_cfb_bytes(data: &[u8]) -> bool {
        data.len() >= 512 && data[0..8] == CFB_MAGIC
    }

    pub fn parse(data: &[u8]) -> Result<Self, CfbContainerError> {
        if !Self::is_cfb_bytes(data) {
            return Err(CfbContainerError::InvalidMagic);
        }
        let major = u16::from_le_bytes([data[26], data[27]]);
        let sector_shift = u16::from_le_bytes([data[30], data[31]]);
        let (expected_shift, sector_size) = match major {
            3 => (9u16, 512usize),
            4 => (12u16, 4096usize),
            other => return Err(CfbContainerError::UnsupportedMajorVersion(other)),
        };
        if sector_shift != expected_shift {
            return Err(CfbContainerError::DirectoryCorruption);
        }

        let num_fat_sectors = read_u32(data, 44) as usize;
        let first_dir_sec = read_u32(data, 48);
        let first_minifat_sec = read_u32(data, 60);
        let num_minifat_sec = read_u32(data, 64) as usize;
        let mut first_difat_sec = read_u32(data, 68);
        let num_difat_sec = read_u32(data, 72) as usize;

        let mut difat = Vec::with_capacity(num_fat_sectors.max(109));
        for idx in 0..109 {
            let sec_id = read_u32(data, 76 + idx * 4);
            if sec_id != FREESECT && sec_id != ENDOFCHAIN {
                difat.push(sec_id);
            }
        }

        let entries_per_difat = (sector_size / 4) - 1;
        let mut difat_steps = 0usize;
        while first_difat_sec != ENDOFCHAIN
            && first_difat_sec != FREESECT
            && difat_steps < num_difat_sec
        {
            let slice = sector_slice(data, sector_size, first_difat_sec)?;
            for i in 0..entries_per_difat {
                let s = read_u32(slice, i * 4);
                if s != FREESECT && s != ENDOFCHAIN {
                    difat.push(s);
                }
            }
            first_difat_sec = read_u32(slice, entries_per_difat * 4);
            difat_steps += 1;
        }

        let u32_per_sec = sector_size / 4;
        let mut fat = Vec::with_capacity(difat.len() * u32_per_sec);
        for &fat_sec in &difat {
            let slice = sector_slice(data, sector_size, fat_sec)?;
            for i in 0..u32_per_sec {
                fat.push(read_u32(slice, i * 4));
            }
        }

        let dir_bytes = read_fat_chain(data, sector_size, &fat, first_dir_sec, None)?;
        if dir_bytes.len() < 128 {
            return Err(CfbContainerError::DirectoryCorruption);
        }

        let root_start = read_u32(&dir_bytes, 116);
        let root_size = read_stream_len(&dir_bytes, 120, major);
        let mini_container = if root_size > 0 && root_start != ENDOFCHAIN && root_start != FREESECT
        {
            read_fat_chain(data, sector_size, &fat, root_start, Some(root_size))?
        } else {
            Vec::new()
        };

        let mut minifat = Vec::new();
        if num_minifat_sec > 0 && first_minifat_sec != ENDOFCHAIN && first_minifat_sec != FREESECT {
            let mf_bytes = read_fat_chain(data, sector_size, &fat, first_minifat_sec, None)?;
            for chunk in mf_bytes.as_chunks::<4>().0 {
                minifat.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
        }

        let mut streams = BTreeMap::new();
        let entry_count = dir_bytes.len() / 128;
        for idx in 1..entry_count {
            let ent = &dir_bytes[idx * 128..(idx + 1) * 128];
            let obj_type = ent[66];
            if obj_type != 2 {
                continue;
            }
            let name_bytes_len = u16::from_le_bytes([ent[64], ent[65]]) as usize;
            if !(2..=64).contains(&name_bytes_len) {
                continue;
            }
            let mut utf16 = Vec::with_capacity(name_bytes_len / 2);
            for pair in ent[..name_bytes_len - 2].as_chunks::<2>().0 {
                utf16.push(u16::from_le_bytes([pair[0], pair[1]]));
            }
            let name = String::from_utf16_lossy(&utf16);
            let start_sec = read_u32(ent, 116);
            let stream_len = read_stream_len(ent, 120, major);
            let payload = if stream_len == 0 {
                Vec::new()
            } else if stream_len < MINI_STREAM_CUTOFF && !mini_container.is_empty() {
                read_mini_chain(&mini_container, &minifat, start_sec, stream_len)?
            } else {
                read_fat_chain(data, sector_size, &fat, start_sec, Some(stream_len))?
            };
            streams.insert(name, payload);
        }

        Ok(Self {
            major_version: major,
            sector_size,
            streams,
        })
    }

    pub fn encode_v3_bytes(&self) -> Vec<u8> {
        let sector_size = 512usize;
        let mut sorted_entries: Vec<(&str, &[u8])> = self
            .streams
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_slice()))
            .collect();
        sorted_entries.sort_by(|(a, _), (b, _)| cfb_name_cmp(a, b));

        let mut mini_stream = Vec::new();
        let mut minifat: Vec<u32> = Vec::new();
        let mut regular_data: Vec<u8> = Vec::new();
        let mut fat: Vec<u32> = Vec::new();
        let mut stream_meta: Vec<(&str, u32, usize)> = Vec::with_capacity(sorted_entries.len());

        for (name, payload) in &sorted_entries {
            if payload.is_empty() {
                stream_meta.push((name, ENDOFCHAIN, 0));
            } else if payload.len() < MINI_STREAM_CUTOFF {
                let first_mini = (mini_stream.len() / 64) as u32;
                let chunks = payload.len().div_ceil(64);
                for c in 0..chunks {
                    let s = c * 64;
                    let e = (s + 64).min(payload.len());
                    mini_stream.extend_from_slice(&payload[s..e]);
                    if e - s < 64 {
                        mini_stream.resize(mini_stream.len() + (64 - (e - s)), 0);
                    }
                    let next_id = if c + 1 == chunks {
                        ENDOFCHAIN
                    } else {
                        first_mini + (c as u32) + 1
                    };
                    minifat.push(next_id);
                }
                stream_meta.push((name, first_mini, payload.len()));
            } else {
                let first_sec =
                    append_to_regular_sectors(&mut regular_data, &mut fat, payload, sector_size);
                stream_meta.push((name, first_sec, payload.len()));
            }
        }

        let (root_start_sec, root_mini_len) = if mini_stream.is_empty() {
            (ENDOFCHAIN, 0usize)
        } else {
            let s =
                append_to_regular_sectors(&mut regular_data, &mut fat, &mini_stream, sector_size);
            (s, mini_stream.len())
        };

        let (first_minifat_sec, num_minifat_secs) = if minifat.is_empty() {
            (ENDOFCHAIN, 0u32)
        } else {
            let mut mf_raw = Vec::with_capacity(minifat.len() * 4);
            for &v in &minifat {
                mf_raw.extend_from_slice(&v.to_le_bytes());
            }
            let s = append_to_regular_sectors(&mut regular_data, &mut fat, &mf_raw, sector_size);
            let cnt = mf_raw.len().div_ceil(sector_size) as u32;
            (s, cnt)
        };

        let dir_raw = build_rb_directory_bytes(&stream_meta, root_start_sec, root_mini_len);
        let first_dir_sec =
            append_to_regular_sectors(&mut regular_data, &mut fat, &dir_raw, sector_size);

        let u32_per_sec = sector_size / 4;
        let mut num_fat_secs = fat.len().div_ceil(u32_per_sec);
        while (fat.len() + num_fat_secs).div_ceil(u32_per_sec) > num_fat_secs {
            num_fat_secs += 1;
        }
        num_fat_secs = num_fat_secs.max(1);

        let mut fat_sec_ids = Vec::with_capacity(num_fat_secs);
        for _ in 0..num_fat_secs {
            let id = fat.len() as u32;
            fat.push(FATSECT);
            fat_sec_ids.push(id);
        }
        while !fat.len().is_multiple_of(u32_per_sec) {
            fat.push(FREESECT);
        }
        for &v in &fat {
            regular_data.extend_from_slice(&v.to_le_bytes());
        }

        let mut out = vec![0u8; 512 + regular_data.len()];
        out[0..8].copy_from_slice(&CFB_MAGIC);
        out[24..26].copy_from_slice(&0x003Eu16.to_le_bytes());
        out[26..28].copy_from_slice(&0x0003u16.to_le_bytes());
        out[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
        out[30..32].copy_from_slice(&9u16.to_le_bytes());
        out[32..34].copy_from_slice(&6u16.to_le_bytes());
        out[44..48].copy_from_slice(&(num_fat_secs as u32).to_le_bytes());
        out[48..52].copy_from_slice(&first_dir_sec.to_le_bytes());
        out[56..60].copy_from_slice(&(MINI_STREAM_CUTOFF as u32).to_le_bytes());
        out[60..64].copy_from_slice(&first_minifat_sec.to_le_bytes());
        out[64..68].copy_from_slice(&num_minifat_secs.to_le_bytes());
        out[68..72].copy_from_slice(&ENDOFCHAIN.to_le_bytes());
        out[72..76].copy_from_slice(&0u32.to_le_bytes());
        for i in 0..109 {
            let sid = fat_sec_ids.get(i).copied().unwrap_or(FREESECT);
            out[76 + i * 4..80 + i * 4].copy_from_slice(&sid.to_le_bytes());
        }
        out[512..].copy_from_slice(&regular_data);
        out
    }
}

fn append_to_regular_sectors(
    regular_data: &mut Vec<u8>,
    fat: &mut Vec<u32>,
    payload: &[u8],
    sector_size: usize,
) -> u32 {
    let first = fat.len() as u32;
    let count = payload.len().div_ceil(sector_size).max(1);
    for i in 0..count {
        let s = i * sector_size;
        let e = (s + sector_size).min(payload.len());
        regular_data.extend_from_slice(&payload[s..e]);
        if e - s < sector_size {
            regular_data.resize(regular_data.len() + (sector_size - (e - s)), 0);
        }
        let next = if i + 1 == count {
            ENDOFCHAIN
        } else {
            first + (i as u32) + 1
        };
        fat.push(next);
    }
    first
}

fn build_rb_directory_bytes(
    streams: &[(&str, u32, usize)],
    root_start: u32,
    root_len: usize,
) -> Vec<u8> {
    let total_entries = 1 + streams.len();
    let padded_entries = total_entries.div_ceil(4) * 4;
    let mut dir = vec![0u8; padded_entries * 128];

    let child_root = if streams.is_empty() {
        NOSTREAM
    } else {
        build_balanced_bst_links(&mut dir, streams, 0, streams.len(), 0)
    };
    write_dir_entry(
        &mut dir[0..128],
        "Root Entry",
        5,
        1,
        NOSTREAM,
        NOSTREAM,
        child_root,
        root_start,
        root_len,
    );
    for idx in total_entries..padded_entries {
        let slot = &mut dir[idx * 128..(idx + 1) * 128];
        slot[68..72].copy_from_slice(&NOSTREAM.to_le_bytes());
        slot[72..76].copy_from_slice(&NOSTREAM.to_le_bytes());
        slot[76..80].copy_from_slice(&NOSTREAM.to_le_bytes());
    }
    dir
}

fn build_balanced_bst_links(
    dir: &mut [u8],
    streams: &[(&str, u32, usize)],
    lo: usize,
    hi: usize,
    depth: usize,
) -> u32 {
    if lo >= hi {
        return NOSTREAM;
    }
    let mid = lo + (hi - lo) / 2;
    let left_id = build_balanced_bst_links(dir, streams, lo, mid, depth + 1);
    let right_id = build_balanced_bst_links(dir, streams, mid + 1, hi, depth + 1);
    let dir_id = (mid + 1) as u32;
    let color = if depth.is_multiple_of(2) { 1u8 } else { 0u8 };
    let (name, start_sec, sz) = streams[mid];
    write_dir_entry(
        &mut dir[(dir_id as usize) * 128..(dir_id as usize + 1) * 128],
        name,
        2,
        color,
        left_id,
        right_id,
        NOSTREAM,
        start_sec,
        sz,
    );
    dir_id
}

#[allow(clippy::too_many_arguments)]
fn write_dir_entry(
    slot: &mut [u8],
    name: &str,
    obj_type: u8,
    color: u8,
    left_sib: u32,
    right_sib: u32,
    child_id: u32,
    start_sec: u32,
    size: usize,
) {
    let mut utf16: Vec<u16> = name.encode_utf16().take(31).collect();
    utf16.push(0);
    for (i, &u) in utf16.iter().enumerate() {
        slot[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
    }
    slot[64..66].copy_from_slice(&((utf16.len() * 2) as u16).to_le_bytes());
    slot[66] = obj_type;
    slot[67] = color;
    slot[68..72].copy_from_slice(&left_sib.to_le_bytes());
    slot[72..76].copy_from_slice(&right_sib.to_le_bytes());
    slot[76..80].copy_from_slice(&child_id.to_le_bytes());
    slot[116..120].copy_from_slice(&start_sec.to_le_bytes());
    slot[120..128].copy_from_slice(&(size as u64).to_le_bytes());
}

fn read_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_stream_len(buf: &[u8], off: usize, major: u16) -> usize {
    if major == 4 {
        u64::from_le_bytes([
            buf[off],
            buf[off + 1],
            buf[off + 2],
            buf[off + 3],
            buf[off + 4],
            buf[off + 5],
            buf[off + 6],
            buf[off + 7],
        ]) as usize
    } else {
        read_u32(buf, off) as usize
    }
}

fn sector_slice(data: &[u8], sector_size: usize, sec_id: u32) -> Result<&[u8], CfbContainerError> {
    let start = ((sec_id as usize) + 1) * sector_size;
    let end = start + sector_size;
    if end > data.len() {
        Err(CfbContainerError::TruncatedSector)
    } else {
        Ok(&data[start..end])
    }
}

fn read_fat_chain(
    data: &[u8],
    sector_size: usize,
    fat: &[u32],
    start_sec: u32,
    exact_len: Option<usize>,
) -> Result<Vec<u8>, CfbContainerError> {
    let mut out = Vec::new();
    let mut cur = start_sec;
    let mut steps = 0usize;
    let max_steps = fat.len() + 1;
    while cur != ENDOFCHAIN && cur != FREESECT {
        if steps > max_steps {
            return Err(CfbContainerError::ChainCycleDetected);
        }
        let slice = sector_slice(data, sector_size, cur)?;
        out.extend_from_slice(slice);
        if let Some(want) = exact_len {
            if out.len() >= want {
                out.truncate(want);
                return Ok(out);
            }
        }
        cur = *fat
            .get(cur as usize)
            .ok_or(CfbContainerError::TruncatedSector)?;
        steps += 1;
    }
    if let Some(want) = exact_len {
        out.truncate(want.min(out.len()));
    }
    Ok(out)
}

fn read_mini_chain(
    mini_container: &[u8],
    minifat: &[u32],
    start_mini: u32,
    exact_len: usize,
) -> Result<Vec<u8>, CfbContainerError> {
    let mut out = Vec::with_capacity(exact_len);
    let mut cur = start_mini;
    let mut steps = 0usize;
    let max_steps = minifat.len() + 1;
    while cur != ENDOFCHAIN && cur != FREESECT && out.len() < exact_len {
        if steps > max_steps {
            return Err(CfbContainerError::ChainCycleDetected);
        }
        let start = (cur as usize) * 64;
        let end = start + 64;
        if end > mini_container.len() {
            return Err(CfbContainerError::TruncatedSector);
        }
        out.extend_from_slice(&mini_container[start..end]);
        if out.len() >= exact_len {
            out.truncate(exact_len);
            break;
        }
        cur = *minifat
            .get(cur as usize)
            .ok_or(CfbContainerError::TruncatedSector)?;
        steps += 1;
    }
    out.truncate(exact_len.min(out.len()));
    Ok(out)
}
