// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust spec-compliant `[MS-CFB]` OLE2 Compound File Binary container reader and writer.
//!
//! # Examples
//!
//! ```
//! use docx4_cfb::{build_cfb_v3_container, CfbContainer, CfbLimits};
//!
//! let bytes = build_cfb_v3_container(&[("TestStream", b"hello cfb")]);
//! let container = CfbContainer::open(bytes, CfbLimits::default())?;
//! assert_eq!(container.read_stream("TestStream")?, b"hello cfb");
//! # Ok::<(), docx4_cfb::CfbError>(())
//! ```

#![forbid(unsafe_code)]

//! `[MS-CFB]` Compound File Binary (OLE2) container reader and writer (`512B` v3 & `4096B` v4 sectors,
//! DIFAT, FAT, MiniFAT, directory red-black tree traversal, cycle/bomb bounds, case-insensitive lookup).

pub const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const FATSECT: u32 = 0xFFFF_FFFD;
const DIFSECT: u32 = 0xFFFF_FFFC;
const MAX_DIR_TRAVERSAL_STEPS: usize = 32_768;

/// Error returned when parsing or reading an OLE2 Compound File Binary container.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CfbError {
    InvalidMagic,
    TruncatedContainer,
    UnsupportedSectorShift(u16),
    FatChainCycle {
        start_sector: u32,
        steps: usize,
    },
    SectorOutOfBounds {
        sector: u32,
        max_sectors: usize,
    },
    StreamTooLarge {
        bytes: u64,
        limit: usize,
    },
    DirectoryBomb {
        entries: usize,
        limit: usize,
    },
    StreamNotFound(String),
    /// A sector (or mini sector when `mini` is set) is claimed by more than
    /// one owner: two streams, a stream and container metadata (FAT, DIFAT,
    /// directory, MiniFAT, mini stream), or a stream chain looping back onto
    /// itself. Aliased sectors let one byte range decode as two streams.
    SectorClaimedTwice {
        sector: u32,
        mini: bool,
    },
}

impl std::fmt::Display for CfbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMagic => write!(f, "invalid OLE2 CFB magic header"),
            Self::TruncatedContainer => write!(f, "truncated CFB container"),
            Self::UnsupportedSectorShift(s) => write!(f, "unsupported CFB sector shift {}", s),
            Self::FatChainCycle {
                start_sector,
                steps,
            } => write!(
                f,
                "FAT chain cycle starting at sector {} after {} steps",
                start_sector, steps
            ),
            Self::SectorOutOfBounds {
                sector,
                max_sectors,
            } => write!(
                f,
                "CFB sector {} out of bounds (max {})",
                sector, max_sectors
            ),
            Self::StreamTooLarge { bytes, limit } => {
                write!(f, "CFB stream size {} exceeds limit {}", bytes, limit)
            }
            Self::DirectoryBomb { entries, limit } => {
                write!(f, "CFB directory count {} exceeds limit {}", entries, limit)
            }
            Self::StreamNotFound(name) => write!(f, "CFB stream not found: {}", name),
            Self::SectorClaimedTwice { sector, mini } => write!(
                f,
                "CFB {}sector {} is claimed by more than one stream or metadata chain",
                if *mini { "mini " } else { "" },
                sector
            ),
        }
    }
}

impl std::error::Error for CfbError {}

/// Fail-Closed security bounds for `[MS-CFB]` container loading and stream extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CfbLimits {
    pub max_container_bytes: usize,
    pub max_stream_bytes: usize,
    pub max_directory_entries: usize,
    pub max_chain_steps: usize,
}

impl Default for CfbLimits {
    fn default() -> Self {
        Self {
            max_container_bytes: 256 * 1024 * 1024,
            max_stream_bytes: 128 * 1024 * 1024,
            max_directory_entries: 16_384,
            max_chain_steps: 262_144,
        }
    }
}

impl CfbLimits {
    /// Caps the whole container size in bytes.
    #[must_use]
    pub const fn with_max_container_bytes(mut self, bytes: usize) -> Self {
        self.max_container_bytes = bytes;
        self
    }

    /// Caps any single decoded stream in bytes.
    #[must_use]
    pub const fn with_max_stream_bytes(mut self, bytes: usize) -> Self {
        self.max_stream_bytes = bytes;
        self
    }

    /// Caps the number of 128-byte directory entries (hosts commonly use `4_096`).
    #[must_use]
    pub const fn with_max_directory_entries(mut self, entries: usize) -> Self {
        self.max_directory_entries = entries;
        self
    }

    /// Caps the number of steps walked along any FAT, DIFAT, or MiniFAT chain.
    #[must_use]
    pub const fn with_max_chain_steps(mut self, steps: usize) -> Self {
        self.max_chain_steps = steps;
        self
    }
}

/// Parsed `[MS-CFB]` directory entry representing a root storage, sub-storage, or stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfbDirEntry {
    pub id: u32,
    pub name: String,
    pub obj_type: u8,
    pub left_sibling: Option<u32>,
    pub right_sibling: Option<u32>,
    pub child: Option<u32>,
    pub start_sector: u32,
    pub stream_size: u64,
}

/// Header summary extracted from a validated CFB container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CfbHeaderInfo {
    pub major_version: u16,
    pub minor_version: u16,
    pub sector_size: usize,
    pub mini_sector_size: usize,
    pub mini_cutoff: u64,
    pub num_fat_sectors: usize,
    pub num_minifat_sectors: usize,
    pub num_difat_sectors: usize,
    pub first_dir_sector: u32,
}

/// Validated `[MS-CFB]` OLE2 container supporting v3 (512B) and v4 (4096B) sectors.
#[derive(Debug, Clone)]
pub struct CfbContainer {
    raw: Vec<u8>,
    sector_size: usize,
    mini_sector_size: usize,
    mini_cutoff: u64,
    fat: Vec<u32>,
    minifat: Vec<u32>,
    mini_stream: Vec<u8>,
    pub entries: Vec<CfbDirEntry>,
    limits: CfbLimits,
}

struct SectorReader<'a> {
    bytes: &'a [u8],
    sector_size: usize,
    max_sectors: usize,
}

impl<'a> SectorReader<'a> {
    fn slice(&self, sec: u32) -> Result<&'a [u8], CfbError> {
        let idx = sec as usize;
        if idx >= self.max_sectors {
            return Err(CfbError::SectorOutOfBounds {
                sector: sec,
                max_sectors: self.max_sectors,
            });
        }
        let off = (idx + 1).saturating_mul(self.sector_size);
        if self.sector_size == 4096 && off.saturating_add(self.sector_size) > self.bytes.len() {
            let off512 = 512usize.saturating_add(idx.saturating_mul(self.sector_size));
            if off512.saturating_add(self.sector_size) <= self.bytes.len() {
                return Ok(&self.bytes[off512..off512 + self.sector_size]);
            }
            return Err(CfbError::TruncatedContainer);
        }
        if off.saturating_add(self.sector_size) <= self.bytes.len() {
            Ok(&self.bytes[off..off + self.sector_size])
        } else {
            Err(CfbError::TruncatedContainer)
        }
    }
}

fn r_u16(b: &[u8], off: usize) -> Result<u16, CfbError> {
    if off + 2 <= b.len() {
        Ok(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        Err(CfbError::TruncatedContainer)
    }
}

fn r_u32(b: &[u8], off: usize) -> Result<u32, CfbError> {
    if off + 4 <= b.len() {
        Ok(u32::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        Err(CfbError::TruncatedContainer)
    }
}

fn r_u64(b: &[u8], off: usize) -> Result<u64, CfbError> {
    if off + 8 <= b.len() {
        Ok(u64::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
            b[off + 4],
            b[off + 5],
            b[off + 6],
            b[off + 7],
        ]))
    } else {
        Err(CfbError::TruncatedContainer)
    }
}

fn mark_visited_sector(
    visited: &mut [u64],
    sec: u32,
    max_sectors: usize,
    start_sec: u32,
    step_no: usize,
) -> Result<(), CfbError> {
    let idx = sec as usize;
    if idx >= max_sectors {
        return Err(CfbError::SectorOutOfBounds {
            sector: sec,
            max_sectors,
        });
    }
    let w = idx / 64;
    let mask = 1u64 << (idx % 64);
    if (visited[w] & mask) != 0 {
        return Err(CfbError::FatChainCycle {
            start_sector: start_sec,
            steps: step_no,
        });
    }
    visited[w] |= mask;
    Ok(())
}

fn parse_cfb_header(bytes: &[u8], limits: CfbLimits) -> Result<CfbHeaderInfo, CfbError> {
    if bytes.len() > limits.max_container_bytes {
        return Err(CfbError::StreamTooLarge {
            bytes: bytes.len() as u64,
            limit: limits.max_container_bytes,
        });
    }
    if bytes.len() < 512 || bytes[0..8] != CFB_MAGIC {
        return Err(CfbError::InvalidMagic);
    }
    let minor_version = r_u16(bytes, 24)?;
    let major_version = r_u16(bytes, 26)?;
    let sector_shift = r_u16(bytes, 30)?;
    if !matches!(sector_shift, 9 | 12) {
        return Err(CfbError::UnsupportedSectorShift(sector_shift));
    }
    let sector_size = 1usize << (sector_shift as usize);
    let mini_shift = r_u16(bytes, 32)?;
    let mini_sector_size = 1usize << (mini_shift.clamp(4, 9) as usize);
    let num_fat_sectors = r_u32(bytes, 44)? as usize;
    let first_dir_sector = r_u32(bytes, 48)?;
    let mini_cutoff = r_u32(bytes, 56)? as u64;
    let num_minifat_sectors = r_u32(bytes, 64)? as usize;
    let num_difat_sectors = r_u32(bytes, 72)? as usize;

    Ok(CfbHeaderInfo {
        major_version,
        minor_version,
        sector_size,
        mini_sector_size,
        mini_cutoff,
        num_fat_sectors,
        num_minifat_sectors,
        num_difat_sectors,
        first_dir_sector,
    })
}

fn collect_fat_sectors(
    bytes: &[u8],
    hdr: &CfbHeaderInfo,
    reader: &SectorReader<'_>,
    limits: CfbLimits,
    visited: &mut [u64],
) -> Result<Vec<u32>, CfbError> {
    let cap = hdr.num_fat_sectors.min(reader.max_sectors).min(16_384);
    let mut fat_ids = Vec::with_capacity(cap);
    for i in 0..109 {
        let s = r_u32(bytes, 76 + i * 4)?;
        if s != FREESECT && s != ENDOFCHAIN {
            mark_visited_sector(visited, s, reader.max_sectors, s, i + 1)?;
            fat_ids.push(s);
        }
    }
    let first_difat_sec = r_u32(bytes, 68)?;
    let entries_per_difat = (hdr.sector_size / 4).saturating_sub(1);
    let mut dif_sec = first_difat_sec;
    let mut dif_steps = 0usize;
    while dif_sec != ENDOFCHAIN && dif_sec != FREESECT && dif_steps < hdr.num_difat_sectors {
        dif_steps += 1;
        if dif_steps > limits.max_chain_steps {
            return Err(CfbError::FatChainCycle {
                start_sector: first_difat_sec,
                steps: dif_steps,
            });
        }
        mark_visited_sector(
            visited,
            dif_sec,
            reader.max_sectors,
            first_difat_sec,
            dif_steps,
        )?;
        let sl = reader.slice(dif_sec)?;
        for i in 0..entries_per_difat {
            let s = r_u32(sl, i * 4)?;
            if s != FREESECT && s != ENDOFCHAIN {
                mark_visited_sector(visited, s, reader.max_sectors, first_difat_sec, dif_steps)?;
                fat_ids.push(s);
            }
        }
        dif_sec = r_u32(sl, entries_per_difat * 4)?;
    }
    Ok(fat_ids)
}

fn build_fat_table(fat_ids: &[u32], reader: &SectorReader<'_>) -> Result<Vec<u32>, CfbError> {
    let u32_per_sec = reader.sector_size / 4;
    let mut fat = Vec::with_capacity(fat_ids.len().saturating_mul(u32_per_sec));
    for &fsec in fat_ids {
        let sl = reader.slice(fsec)?;
        for i in 0..u32_per_sec {
            fat.push(r_u32(sl, i * 4)?);
        }
    }
    Ok(fat)
}

fn read_fat_chain(
    start: u32,
    max_bytes: Option<u64>,
    fat: &[u32],
    reader: &SectorReader<'_>,
    limits: CfbLimits,
    visited: &mut [u64],
) -> Result<Vec<u8>, CfbError> {
    if start == ENDOFCHAIN || start == FREESECT {
        return Ok(Vec::new());
    }
    if let Some(mb) = max_bytes {
        if mb > limits.max_stream_bytes as u64 {
            return Err(CfbError::StreamTooLarge {
                bytes: mb,
                limit: limits.max_stream_bytes,
            });
        }
    }
    let mut out = Vec::new();
    let mut cur = start;
    let mut steps = 0usize;
    while cur != ENDOFCHAIN && cur != FREESECT {
        steps += 1;
        if steps > limits.max_chain_steps || steps > reader.max_sectors + 1 {
            return Err(CfbError::FatChainCycle {
                start_sector: start,
                steps,
            });
        }
        mark_visited_sector(visited, cur, reader.max_sectors, start, steps)?;
        let sl = reader.slice(cur)?;
        out.extend_from_slice(sl);
        if out.len() > limits.max_stream_bytes {
            return Err(CfbError::StreamTooLarge {
                bytes: out.len() as u64,
                limit: limits.max_stream_bytes,
            });
        }
        let nxt = fat.get(cur as usize).copied().unwrap_or(ENDOFCHAIN);
        if nxt == FATSECT || nxt == DIFSECT || nxt == cur {
            return Err(CfbError::FatChainCycle {
                start_sector: start,
                steps,
            });
        }
        cur = nxt;
    }
    if let Some(mb) = max_bytes {
        if (mb as usize) < out.len() {
            out.truncate(mb as usize);
        }
    }
    Ok(out)
}

/// Claims `idx` in a container-wide sector ownership bitset, failing if any
/// earlier chain (metadata or another stream) already owns it.
fn claim_sector(owned: &mut [u64], idx: usize, mini: bool) -> Result<(), CfbError> {
    let (w, mask) = (idx / 64, 1u64 << (idx % 64));
    match owned.get_mut(w) {
        Some(word) if (*word & mask) != 0 => Err(CfbError::SectorClaimedTwice {
            sector: idx as u32,
            mini,
        }),
        Some(word) => {
            *word |= mask;
            Ok(())
        }
        None => Ok(()),
    }
}

/// Sector geometry needed to walk every stream chain once at open time.
struct StreamOwnershipScan<'a> {
    fat: &'a [u32],
    minifat: &'a [u32],
    sector_size: usize,
    max_sectors: usize,
    mini_sector_size: usize,
    max_mini_sectors: usize,
    mini_cutoff: u64,
    uses_mini_stream: bool,
    max_chain_steps: usize,
}

impl StreamOwnershipScan<'_> {
    /// Walks the sectors each stream actually occupies (`ceil(size / sector)`)
    /// and claims them in one container-wide bitset per allocation table, so a
    /// sector shared by two streams, or by a stream and FAT/DIFAT/directory/
    /// MiniFAT/mini-stream metadata already in `meta_owned`, is rejected.
    /// Every claimed sector is unique, so the total walk is bounded by the
    /// sector count. Truncated or out-of-range chains stop the walk; reading
    /// such a stream still fails closed in `read_entry_bytes`.
    fn run(&self, entries: &[CfbDirEntry], meta_owned: &mut [u64]) -> Result<(), CfbError> {
        let mut mini_owned = vec![0u64; self.max_mini_sectors.div_ceil(64).max(1)];
        let mut chain = Vec::new();
        for e in entries {
            if e.obj_type != 2
                || e.stream_size == 0
                || e.start_sector == ENDOFCHAIN
                || e.start_sector == FREESECT
            {
                continue;
            }
            if e.stream_size < self.mini_cutoff && self.uses_mini_stream {
                let need = e.stream_size.div_ceil(self.mini_sector_size as u64);
                self.walk(
                    e.start_sector,
                    need,
                    (self.minifat, self.max_mini_sectors),
                    &mut mini_owned,
                    &mut chain,
                    true,
                )?;
            } else {
                let need = e.stream_size.div_ceil(self.sector_size as u64);
                self.walk(
                    e.start_sector,
                    need,
                    (self.fat, self.max_sectors),
                    meta_owned,
                    &mut chain,
                    false,
                )?;
            }
        }
        Ok(())
    }

    /// Claims up to `need` sectors of one chain. `chain` is a reused scratch
    /// buffer holding this chain's sectors, consulted only on a collision to
    /// tell a chain looping onto itself (`FatChainCycle`) from aliasing.
    fn walk(
        &self,
        start: u32,
        need: u64,
        (table, max): (&[u32], usize),
        owned: &mut [u64],
        chain: &mut Vec<u32>,
        mini: bool,
    ) -> Result<(), CfbError> {
        chain.clear();
        let mut cur = start;
        let mut walked = 0u64;
        while walked < need && (cur as usize) < max {
            if walked as usize >= self.max_chain_steps {
                return Err(CfbError::FatChainCycle {
                    start_sector: start,
                    steps: walked as usize,
                });
            }
            if let Err(err) = claim_sector(owned, cur as usize, mini) {
                return Err(if chain.contains(&cur) {
                    CfbError::FatChainCycle {
                        start_sector: start,
                        steps: chain.len() + 1,
                    }
                } else {
                    err
                });
            }
            chain.push(cur);
            walked += 1;
            cur = match table.get(cur as usize) {
                Some(&next) if next != FATSECT && next != DIFSECT => next,
                _ => break,
            };
        }
        Ok(())
    }
}

fn parse_directory_entries(
    dir_bytes: &[u8],
    major_ver: u16,
    limits: CfbLimits,
) -> Result<Vec<CfbDirEntry>, CfbError> {
    let num_dirs = dir_bytes.len() / 128;
    if num_dirs > limits.max_directory_entries {
        return Err(CfbError::DirectoryBomb {
            entries: num_dirs,
            limit: limits.max_directory_entries,
        });
    }
    let mut entries = Vec::with_capacity(num_dirs);
    for id in 0..num_dirs {
        entries.push(parse_single_dir_entry(
            &dir_bytes[id * 128..(id + 1) * 128],
            id as u32,
            major_ver,
        )?);
    }
    Ok(entries)
}

fn parse_single_dir_entry(d: &[u8], id: u32, major_ver: u16) -> Result<CfbDirEntry, CfbError> {
    let cb_name = r_u16(d, 64)? as usize;
    let obj_type = d[66];
    if obj_type == 0 || cb_name < 2 {
        return Ok(CfbDirEntry {
            id,
            name: String::new(),
            obj_type: 0,
            left_sibling: None,
            right_sibling: None,
            child: None,
            start_sector: ENDOFCHAIN,
            stream_size: 0,
        });
    }
    let char_cnt = (cb_name.min(64) / 2).saturating_sub(1);
    let mut u16s = Vec::with_capacity(char_cnt);
    for k in 0..char_cnt {
        u16s.push(r_u16(d, k * 2)?);
    }
    let name = String::from_utf16_lossy(&u16s);
    let map_sid = |v: u32| if v == FREESECT { None } else { Some(v) };
    let raw_size = r_u64(d, 120)?;
    let stream_size = if major_ver == 3 {
        raw_size & 0xFFFF_FFFF
    } else {
        raw_size
    };
    Ok(CfbDirEntry {
        id,
        name,
        obj_type,
        left_sibling: map_sid(r_u32(d, 68)?),
        right_sibling: map_sid(r_u32(d, 72)?),
        child: map_sid(r_u32(d, 76)?),
        start_sector: r_u32(d, 116)?,
        stream_size,
    })
}

impl CfbContainer {
    /// Returns true if the leading bytes carry the 8-byte OLE2 CFB magic signature.
    pub fn is_cfb(bytes: &[u8]) -> bool {
        bytes.len() >= 512 && bytes[0..8] == CFB_MAGIC
    }

    /// Inspects the CFB header without decoding the full directory or FAT chains.
    pub fn inspect_header(bytes: &[u8], limits: CfbLimits) -> Result<CfbHeaderInfo, CfbError> {
        parse_cfb_header(bytes, limits)
    }

    /// Opens and validates a `[MS-CFB]` container enforcing Fail-Closed bounds.
    pub fn open(bytes: Vec<u8>, limits: CfbLimits) -> Result<Self, CfbError> {
        let hdr = parse_cfb_header(&bytes, limits)?;
        let max_sectors = (bytes.len() - 512) / hdr.sector_size;
        let reader = SectorReader {
            bytes: &bytes,
            sector_size: hdr.sector_size,
            max_sectors,
        };
        let bitset_words = (max_sectors + 64) / 64;
        let mut meta_visited = vec![0u64; bitset_words.max(1)];

        let fat_ids = collect_fat_sectors(&bytes, &hdr, &reader, limits, &mut meta_visited)?;
        let fat = build_fat_table(&fat_ids, &reader)?;

        let dir_bytes = read_fat_chain(
            hdr.first_dir_sector,
            None,
            &fat,
            &reader,
            limits,
            &mut meta_visited,
        )?;
        let entries = parse_directory_entries(&dir_bytes, hdr.major_version, limits)?;

        let first_minifat_sec = r_u32(&bytes, 60)?;
        let mut minifat = Vec::new();
        if first_minifat_sec != ENDOFCHAIN
            && first_minifat_sec != FREESECT
            && hdr.num_minifat_sectors > 0
        {
            let mf_bytes = read_fat_chain(
                first_minifat_sec,
                None,
                &fat,
                &reader,
                limits,
                &mut meta_visited,
            )?;
            for i in 0..(mf_bytes.len() / 4) {
                minifat.push(r_u32(&mf_bytes, i * 4)?);
            }
        }

        let mini_stream = if let Some(root) = entries.first() {
            if root.obj_type == 5
                && root.start_sector != ENDOFCHAIN
                && root.start_sector != FREESECT
                && root.stream_size > 0
            {
                read_fat_chain(
                    root.start_sector,
                    Some(root.stream_size),
                    &fat,
                    &reader,
                    limits,
                    &mut meta_visited,
                )?
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        StreamOwnershipScan {
            fat: &fat,
            minifat: &minifat,
            sector_size: hdr.sector_size,
            max_sectors,
            mini_sector_size: hdr.mini_sector_size,
            max_mini_sectors: mini_stream.len() / hdr.mini_sector_size,
            mini_cutoff: hdr.mini_cutoff,
            uses_mini_stream: !mini_stream.is_empty(),
            max_chain_steps: limits.max_chain_steps,
        }
        .run(&entries, &mut meta_visited)?;

        Ok(Self {
            raw: bytes,
            sector_size: hdr.sector_size,
            mini_sector_size: hdr.mini_sector_size,
            mini_cutoff: hdr.mini_cutoff,
            fat,
            minifat,
            mini_stream,
            entries,
            limits,
        })
    }

    /// Lists direct children (streams and sub-storages) of a given storage entry ID using its sibling RB-tree.
    pub fn list_storage_children(&self, storage_id: u32) -> Vec<&CfbDirEntry> {
        let Some(storage) = self.entries.get(storage_id as usize) else {
            return Vec::new();
        };
        let Some(root_child) = storage.child else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut stack = vec![root_child];
        let mut visited = vec![false; self.entries.len()];
        let mut steps = 0usize;
        while let Some(nid) = stack.pop() {
            steps += 1;
            if steps > MAX_DIR_TRAVERSAL_STEPS {
                break;
            }
            let idx = nid as usize;
            if idx >= self.entries.len() || visited[idx] {
                continue;
            }
            visited[idx] = true;
            let entry = &self.entries[idx];
            if let Some(r) = entry.right_sibling {
                stack.push(r);
            }
            if let Some(l) = entry.left_sibling {
                stack.push(l);
            }
            if entry.obj_type != 0 && !entry.name.is_empty() {
                out.push(entry);
            }
        }
        out
    }

    /// Lists direct children of the Root Entry storage.
    pub fn list_root_entries(&self) -> Vec<&CfbDirEntry> {
        self.list_storage_children(0)
    }

    /// Returns names of all stream entries in the container (root-level streams prioritized first).
    pub fn stream_names(&self) -> Vec<String> {
        let root_children = self.list_root_entries();
        if !root_children.is_empty() {
            return root_children
                .into_iter()
                .filter(|e| e.obj_type == 2 && !e.name.is_empty())
                .map(|e| e.name.clone())
                .collect();
        }
        self.entries
            .iter()
            .filter(|e| e.obj_type == 2 && !e.name.is_empty())
            .map(|e| e.name.clone())
            .collect()
    }

    /// Returns true if a stream with the given name exists in the Root Storage (or flat fallback).
    pub fn has_stream(&self, name: &str) -> bool {
        self.find_root_stream_entry(name).is_some()
    }

    fn find_root_stream_entry(&self, name: &str) -> Option<&CfbDirEntry> {
        let root_children = self.list_root_entries();
        if !root_children.is_empty() {
            return root_children
                .into_iter()
                .find(|e| e.obj_type == 2 && e.name.eq_ignore_ascii_case(name));
        }
        self.entries
            .iter()
            .find(|e| e.obj_type == 2 && e.name.eq_ignore_ascii_case(name))
    }

    /// Reads a stream by hierarchical path segments starting at the Root Storage.
    pub fn read_stream_by_path(&self, path: &[&str]) -> Result<Vec<u8>, CfbError> {
        if path.is_empty() {
            return Err(CfbError::StreamNotFound(String::new()));
        }
        let mut storage_id = 0u32;
        for &seg in &path[..path.len() - 1] {
            let child = self
                .list_storage_children(storage_id)
                .into_iter()
                .find(|e| e.obj_type == 1 && e.name.eq_ignore_ascii_case(seg))
                .ok_or_else(|| CfbError::StreamNotFound(path.join("/")))?;
            storage_id = child.id;
        }
        let leaf = path[path.len() - 1];
        let entry = self
            .list_storage_children(storage_id)
            .into_iter()
            .find(|e| e.obj_type == 2 && e.name.eq_ignore_ascii_case(leaf))
            .ok_or_else(|| CfbError::StreamNotFound(path.join("/")))?;
        self.read_entry_bytes(entry)
    }

    /// Reads a named stream from the Root Storage.
    pub fn read_stream(&self, name: &str) -> Result<Vec<u8>, CfbError> {
        let entry = self
            .find_root_stream_entry(name)
            .ok_or_else(|| CfbError::StreamNotFound(name.to_string()))?;
        self.read_entry_bytes(entry)
    }

    fn read_entry_bytes(&self, entry: &CfbDirEntry) -> Result<Vec<u8>, CfbError> {
        if entry.stream_size == 0
            || entry.start_sector == ENDOFCHAIN
            || entry.start_sector == FREESECT
        {
            return Ok(Vec::new());
        }
        if entry.stream_size > self.limits.max_stream_bytes as u64 {
            return Err(CfbError::StreamTooLarge {
                bytes: entry.stream_size,
                limit: self.limits.max_stream_bytes,
            });
        }
        let target_len =
            usize::try_from(entry.stream_size).map_err(|_| CfbError::StreamTooLarge {
                bytes: entry.stream_size,
                limit: self.limits.max_stream_bytes,
            })?;
        if entry.stream_size < self.mini_cutoff && !self.mini_stream.is_empty() {
            return self.read_mini_stream_chain(entry.start_sector, target_len);
        }
        self.read_regular_stream_chain(entry.start_sector, target_len)
    }

    fn read_mini_stream_chain(
        &self,
        start_sec: u32,
        target_len: usize,
    ) -> Result<Vec<u8>, CfbError> {
        let max_mini = self.mini_stream.len() / self.mini_sector_size;
        let mut visited_mini = vec![0u64; ((max_mini + 64) / 64).max(1)];
        let mut out = Vec::with_capacity(target_len.min(self.mini_stream.len()).min(65_536));
        let mut cur = start_sec;
        let mut steps = 0usize;
        while cur != ENDOFCHAIN && cur != FREESECT && out.len() < target_len {
            steps += 1;
            let idx = cur as usize;
            if steps > self.limits.max_chain_steps || idx >= max_mini {
                return Err(CfbError::FatChainCycle {
                    start_sector: start_sec,
                    steps,
                });
            }
            mark_visited_sector(&mut visited_mini, cur, max_mini, start_sec, steps)?;
            let off = idx * self.mini_sector_size;
            out.extend_from_slice(&self.mini_stream[off..off + self.mini_sector_size]);
            let nxt = self.minifat.get(idx).copied().unwrap_or(ENDOFCHAIN);
            if nxt == cur {
                return Err(CfbError::FatChainCycle {
                    start_sector: start_sec,
                    steps,
                });
            }
            cur = nxt;
        }
        if out.len() < target_len {
            return Err(CfbError::TruncatedContainer);
        }
        out.truncate(target_len);
        Ok(out)
    }

    fn read_regular_stream_chain(
        &self,
        start_sec: u32,
        target_len: usize,
    ) -> Result<Vec<u8>, CfbError> {
        let max_sectors = (self.raw.len() - 512) / self.sector_size;
        let mut visited_reg = vec![0u64; ((max_sectors + 64) / 64).max(1)];
        let mut out = Vec::with_capacity(target_len.min(self.raw.len()).min(65_536));
        let mut cur = start_sec;
        let mut steps = 0usize;
        while cur != ENDOFCHAIN && cur != FREESECT && out.len() < target_len {
            steps += 1;
            let idx = cur as usize;
            if steps > self.limits.max_chain_steps || idx >= max_sectors {
                return Err(CfbError::FatChainCycle {
                    start_sector: start_sec,
                    steps,
                });
            }
            mark_visited_sector(&mut visited_reg, cur, max_sectors, start_sec, steps)?;
            let off = if self.sector_size == 512 {
                512 + idx * 512
            } else {
                (idx + 1) * self.sector_size
            };
            if off + self.sector_size > self.raw.len() {
                return Err(CfbError::TruncatedContainer);
            }
            out.extend_from_slice(&self.raw[off..off + self.sector_size]);
            let nxt = self.fat.get(idx).copied().unwrap_or(ENDOFCHAIN);
            if nxt == cur || nxt == FATSECT || nxt == DIFSECT {
                return Err(CfbError::FatChainCycle {
                    start_sector: start_sec,
                    steps,
                });
            }
            cur = nxt;
        }
        if out.len() < target_len {
            return Err(CfbError::TruncatedContainer);
        }
        out.truncate(target_len);
        Ok(out)
    }

    /// Validates that the directory red-black tree contains no cycles and no out-of-bounds references.
    pub fn validate_directory_tree(&self) -> Result<usize, CfbError> {
        if self.entries.is_empty() {
            return Ok(0);
        }
        let mut visited = vec![false; self.entries.len()];
        let mut stack = vec![0u32];
        let mut count = 0usize;
        while let Some(id) = stack.pop() {
            let idx = id as usize;
            if idx >= self.entries.len() {
                return Err(CfbError::DirectoryBomb {
                    entries: idx,
                    limit: self.entries.len(),
                });
            }
            if visited[idx] {
                return Err(CfbError::FatChainCycle {
                    start_sector: id,
                    steps: count,
                });
            }
            visited[idx] = true;
            count += 1;
            let e = &self.entries[idx];
            if let Some(c) = e.child {
                stack.push(c);
            }
            if let Some(l) = e.left_sibling {
                stack.push(l);
            }
            if let Some(r) = e.right_sibling {
                stack.push(r);
            }
        }
        Ok(count)
    }
}

fn push_regular_v3_chain(data: &[u8], sectors: &mut Vec<[u8; 512]>, fat: &mut Vec<u32>) -> u32 {
    let first_sec = sectors.len() as u32;
    let num_secs = data.len().div_ceil(512);
    for s in 0..num_secs {
        let mut blk = [0u8; 512];
        let s0 = s * 512;
        let s1 = (s0 + 512).min(data.len());
        blk[..s1 - s0].copy_from_slice(&data[s0..s1]);
        sectors.push(blk);
        let next_id = if s + 1 < num_secs {
            first_sec + (s as u32) + 1
        } else {
            ENDOFCHAIN
        };
        fat.push(next_id);
    }
    first_sec
}

fn append_mini_payload(payload: &[u8], mini_stream: &mut Vec<u8>, minifat: &mut Vec<u32>) -> u32 {
    let first_mini = (mini_stream.len() / 64) as u32;
    let num_mini = payload.len().div_ceil(64);
    for m in 0..num_mini {
        let m0 = m * 64;
        let m1 = (m0 + 64).min(payload.len());
        let mut mblk = [0u8; 64];
        mblk[..m1 - m0].copy_from_slice(&payload[m0..m1]);
        mini_stream.extend_from_slice(&mblk);
        let next_m = if m + 1 < num_mini {
            first_mini + (m as u32) + 1
        } else {
            ENDOFCHAIN
        };
        minifat.push(next_m);
    }
    first_mini
}

/// Builds a valid `[MS-CFB]` version 3 (512-byte sector) container holding the given root streams.
pub fn build_cfb_v3_container(streams: &[(&str, &[u8])]) -> Vec<u8> {
    let mut sectors: Vec<[u8; 512]> = Vec::new();
    let mut fat: Vec<u32> = Vec::new();
    let mut mini_stream: Vec<u8> = Vec::new();
    let mut minifat: Vec<u32> = Vec::new();
    let mut stream_meta: Vec<(String, u32, u32)> = Vec::with_capacity(streams.len());

    for &(name, payload) in streams {
        if payload.is_empty() {
            stream_meta.push((name.to_string(), ENDOFCHAIN, 0));
        } else if payload.len() < 4096 {
            let first_mini = append_mini_payload(payload, &mut mini_stream, &mut minifat);
            stream_meta.push((name.to_string(), first_mini, payload.len() as u32));
        } else {
            let first_sec = push_regular_v3_chain(payload, &mut sectors, &mut fat);
            stream_meta.push((name.to_string(), first_sec, payload.len() as u32));
        }
    }

    let (root_start_sec, root_size) = if mini_stream.is_empty() {
        (ENDOFCHAIN, 0u32)
    } else {
        let rs = push_regular_v3_chain(&mini_stream, &mut sectors, &mut fat);
        (rs, mini_stream.len() as u32)
    };

    let (first_minifat_sec, minifat_secs_count) = if minifat.is_empty() {
        (ENDOFCHAIN, 0u32)
    } else {
        while !minifat.len().is_multiple_of(128) {
            minifat.push(FREESECT);
        }
        let mut mf_bytes = Vec::with_capacity(minifat.len() * 4);
        for &v in &minifat {
            mf_bytes.extend_from_slice(&v.to_le_bytes());
        }
        let mfs = push_regular_v3_chain(&mf_bytes, &mut sectors, &mut fat);
        (mfs, (minifat.len() / 128) as u32)
    };

    let dir_buf = build_v3_dir_buffer(&stream_meta, root_start_sec, root_size);
    let first_dir_sec = push_regular_v3_chain(&dir_buf, &mut sectors, &mut fat);
    let (first_fat_sec, fat_secs_needed) = append_v3_fat_sectors(&mut sectors, &mut fat);
    let hdr = build_v3_header(
        fat_secs_needed,
        first_fat_sec,
        first_dir_sec,
        first_minifat_sec,
        minifat_secs_count,
    );

    let mut out = Vec::with_capacity((1 + sectors.len()) * 512);
    out.extend_from_slice(&hdr);
    for blk in sectors {
        out.extend_from_slice(&blk);
    }
    out
}

fn build_v3_dir_buffer(
    stream_meta: &[(String, u32, u32)],
    root_start_sec: u32,
    root_size: u32,
) -> Vec<u8> {
    let total_dir_entries = 1 + stream_meta.len();
    let dir_sectors_needed = (total_dir_entries * 128).div_ceil(512);
    let mut dir_buf = vec![0u8; dir_sectors_needed * 512];
    write_dir_entry(
        &mut dir_buf[0..128],
        "Root Entry",
        5,
        FREESECT,
        FREESECT,
        if stream_meta.is_empty() { FREESECT } else { 1 },
        root_start_sec,
        root_size,
    );
    for (idx, (nm, start_s, sz)) in stream_meta.iter().enumerate() {
        let eid = idx + 1;
        let right_sib = if idx + 1 < stream_meta.len() {
            (eid + 1) as u32
        } else {
            FREESECT
        };
        write_dir_entry(
            &mut dir_buf[eid * 128..(eid + 1) * 128],
            nm,
            2,
            FREESECT,
            right_sib,
            FREESECT,
            *start_s,
            *sz,
        );
    }
    dir_buf
}

fn append_v3_fat_sectors(sectors: &mut Vec<[u8; 512]>, fat: &mut Vec<u32>) -> (u32, usize) {
    let mut fat_secs_needed = fat.len().div_ceil(128);
    while (fat.len() + fat_secs_needed).div_ceil(128) > fat_secs_needed {
        fat_secs_needed += 1;
    }
    let first_fat_sec = sectors.len() as u32;
    for _ in 0..fat_secs_needed {
        fat.push(FATSECT);
    }
    while !fat.len().is_multiple_of(128) {
        fat.push(FREESECT);
    }
    for fs in 0..fat_secs_needed {
        let mut blk = [0u8; 512];
        for k in 0..128 {
            let v = fat[fs * 128 + k];
            blk[k * 4..(k + 1) * 4].copy_from_slice(&v.to_le_bytes());
        }
        sectors.push(blk);
    }
    (first_fat_sec, fat_secs_needed)
}

fn build_v3_header(
    fat_secs_needed: usize,
    first_fat_sec: u32,
    first_dir_sec: u32,
    first_minifat_sec: u32,
    minifat_secs_count: u32,
) -> [u8; 512] {
    let mut hdr = [0u8; 512];
    hdr[0..8].copy_from_slice(&CFB_MAGIC);
    hdr[24..26].copy_from_slice(&0x003Eu16.to_le_bytes());
    hdr[26..28].copy_from_slice(&0x0003u16.to_le_bytes());
    hdr[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
    hdr[30..32].copy_from_slice(&9u16.to_le_bytes());
    hdr[32..34].copy_from_slice(&6u16.to_le_bytes());
    hdr[44..48].copy_from_slice(&(fat_secs_needed as u32).to_le_bytes());
    hdr[48..52].copy_from_slice(&first_dir_sec.to_le_bytes());
    hdr[56..60].copy_from_slice(&4096u32.to_le_bytes());
    hdr[60..64].copy_from_slice(&first_minifat_sec.to_le_bytes());
    hdr[64..68].copy_from_slice(&minifat_secs_count.to_le_bytes());
    hdr[68..72].copy_from_slice(&ENDOFCHAIN.to_le_bytes());
    hdr[72..76].copy_from_slice(&0u32.to_le_bytes());
    for i in 0..109 {
        let val = if i < fat_secs_needed {
            first_fat_sec + (i as u32)
        } else {
            FREESECT
        };
        hdr[76 + i * 4..80 + i * 4].copy_from_slice(&val.to_le_bytes());
    }
    hdr
}

#[allow(clippy::too_many_arguments)]
fn write_dir_entry(
    dst: &mut [u8],
    name: &str,
    obj_type: u8,
    left: u32,
    right: u32,
    child: u32,
    start_sec: u32,
    size: u32,
) {
    let u16s: Vec<u16> = name.encode_utf16().take(31).collect();
    for (i, &ch) in u16s.iter().enumerate() {
        dst[i * 2..i * 2 + 2].copy_from_slice(&ch.to_le_bytes());
    }
    let cb = ((u16s.len() + 1) * 2) as u16;
    dst[64..66].copy_from_slice(&cb.to_le_bytes());
    dst[66] = obj_type;
    dst[67] = 1;
    dst[68..72].copy_from_slice(&left.to_le_bytes());
    dst[72..76].copy_from_slice(&right.to_le_bytes());
    dst[76..80].copy_from_slice(&child.to_le_bytes());
    dst[116..120].copy_from_slice(&start_sec.to_le_bytes());
    dst[120..124].copy_from_slice(&size.to_le_bytes());
}
