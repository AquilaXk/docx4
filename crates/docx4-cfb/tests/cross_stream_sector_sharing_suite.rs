// SPDX-License-Identifier: MIT OR Apache-2.0
//! Adversarial tests: sectors aliased across streams or metadata must be
//! rejected at open time, and the directory-entry cap must be host-tunable.

use docx4_cfb::{build_cfb_v3_container, CfbContainer, CfbError, CfbLimits};

const SECTOR: usize = 512;

fn first_dir_sector(raw: &[u8]) -> usize {
    u32::from_le_bytes([raw[48], raw[49], raw[50], raw[51]]) as usize
}

/// Byte offset of directory entry `id` (v3 writer places the directory in one chain).
fn dir_entry_offset(raw: &[u8], id: usize) -> usize {
    let per_sector = SECTOR / 128;
    let mut sec = first_dir_sector(raw);
    let fat_sec = u32::from_le_bytes([raw[76], raw[77], raw[78], raw[79]]) as usize;
    let fat_off = SECTOR + fat_sec * SECTOR;
    for _ in 0..id / per_sector {
        let at = fat_off + sec * 4;
        sec = u32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]]) as usize;
    }
    SECTOR + sec * SECTOR + (id % per_sector) * 128
}

fn start_sector(raw: &[u8], id: usize) -> u32 {
    let at = dir_entry_offset(raw, id) + 116;
    u32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]])
}

fn set_start_sector(raw: &mut [u8], id: usize, sector: u32) {
    let at = dir_entry_offset(raw, id) + 116;
    raw[at..at + 4].copy_from_slice(&sector.to_le_bytes());
}

#[test]
fn untouched_multi_stream_container_still_opens_and_reads_every_stream() {
    let big_a = vec![0xA1u8; 5_000];
    let big_b = vec![0xB2u8; 9_000];
    let raw = build_cfb_v3_container(&[
        ("A", &big_a),
        ("B", &big_b),
        ("m1", b"mini-one"),
        ("m2", &[7u8; 300]),
    ]);
    let cfb = CfbContainer::open(raw, CfbLimits::default()).unwrap();
    assert!(cfb.read_stream("A").unwrap() == big_a);
    assert!(cfb.read_stream("B").unwrap() == big_b);
    assert_eq!(cfb.read_stream("m1").unwrap(), b"mini-one");
    assert_eq!(cfb.read_stream("m2").unwrap(), vec![7u8; 300]);
}

#[test]
fn regular_streams_sharing_a_fat_sector_are_rejected() {
    let raw = build_cfb_v3_container(&[("A", &[1u8; 5_000]), ("B", &[2u8; 5_000])]);
    let a_start = start_sector(&raw, 1);
    let mut aliased = raw.clone();
    set_start_sector(&mut aliased, 2, a_start);
    assert_eq!(
        CfbContainer::open(aliased, CfbLimits::default()).unwrap_err(),
        CfbError::SectorClaimedTwice {
            sector: a_start,
            mini: false
        }
    );

    // Pointing B into the middle of A's chain aliases A's tail sectors.
    let mut tail_alias = raw;
    set_start_sector(&mut tail_alias, 2, a_start + 3);
    assert!(matches!(
        CfbContainer::open(tail_alias, CfbLimits::default()).unwrap_err(),
        CfbError::SectorClaimedTwice { mini: false, .. }
    ));
}

#[test]
fn mini_streams_sharing_a_minifat_sector_are_rejected() {
    let mut raw = build_cfb_v3_container(&[("a", &[3u8; 200]), ("b", &[4u8; 200])]);
    let a_start = start_sector(&raw, 1);
    set_start_sector(&mut raw, 2, a_start);
    assert_eq!(
        CfbContainer::open(raw, CfbLimits::default()).unwrap_err(),
        CfbError::SectorClaimedTwice {
            sector: a_start,
            mini: true
        }
    );
}

#[test]
fn stream_aliasing_directory_or_fat_metadata_is_rejected() {
    let raw = build_cfb_v3_container(&[("A", &[1u8; 5_000])]);
    let mut over_dir = raw.clone();
    let dir = first_dir_sector(&raw) as u32;
    set_start_sector(&mut over_dir, 1, dir);
    assert!(matches!(
        CfbContainer::open(over_dir, CfbLimits::default()).unwrap_err(),
        CfbError::SectorClaimedTwice { mini: false, .. }
    ));

    let mut over_fat = raw.clone();
    let fat_sec = u32::from_le_bytes([raw[76], raw[77], raw[78], raw[79]]);
    set_start_sector(&mut over_fat, 1, fat_sec);
    assert!(matches!(
        CfbContainer::open(over_fat, CfbLimits::default()).unwrap_err(),
        CfbError::SectorClaimedTwice { mini: false, .. }
    ));
}

#[test]
fn regular_stream_aliasing_the_mini_stream_container_is_rejected() {
    let mut raw = build_cfb_v3_container(&[("mini", &[3u8; 200]), ("Big", &[1u8; 5_000])]);
    let root_start = start_sector(&raw, 0);
    set_start_sector(&mut raw, 2, root_start);
    assert!(matches!(
        CfbContainer::open(raw, CfbLimits::default()).unwrap_err(),
        CfbError::SectorClaimedTwice { mini: false, .. }
    ));
}

#[test]
fn directory_entry_cap_is_host_configurable() {
    let streams: Vec<(String, Vec<u8>)> = (0..7)
        .map(|i| (format!("S{i}"), vec![i as u8; 16]))
        .collect();
    let refs: Vec<(&str, &[u8])> = streams
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let raw = build_cfb_v3_container(&refs);

    let strict = CfbLimits::default().with_max_directory_entries(4);
    assert_eq!(strict.max_directory_entries, 4);
    assert_eq!(
        CfbContainer::open(raw.clone(), strict).unwrap_err(),
        CfbError::DirectoryBomb {
            entries: 8,
            limit: 4
        }
    );

    let host = CfbLimits::default()
        .with_max_directory_entries(4_096)
        .with_max_stream_bytes(1 << 20)
        .with_max_container_bytes(1 << 24)
        .with_max_chain_steps(65_536);
    let cfb = CfbContainer::open(raw, host).unwrap();
    assert_eq!(cfb.read_stream("S6").unwrap(), vec![6u8; 16]);
}
