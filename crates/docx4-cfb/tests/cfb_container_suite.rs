// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine unit, round-trip, and Fail-Closed adversarial security tests for `docx4-cfb`
//! (`[MS-CFB]` OLE2 Compound File Binary v3/v4 container reader and writer).

use std::fs;
use std::path::Path;

use docx4_cfb::{build_cfb_v3_container, CfbContainer, CfbError, CfbLimits, CFB_MAGIC};

#[test]
fn build_and_open_v3_container_with_empty_mini_and_regular_streams() {
    let empty: Vec<u8> = Vec::new();
    let mini_small = b"Hello MiniFAT stream (< 4096 bytes)!".to_vec();
    let mini_boundary = vec![0xABu8; 4095];
    let regular_exact = vec![0xCDu8; 4096];
    let regular_large: Vec<u8> = (0..18_500usize)
        .map(|i| ((i.wrapping_mul(29) ^ (i >> 4)) & 0xFF) as u8)
        .collect();

    let raw = build_cfb_v3_container(&[
        ("EmptyStream", &empty),
        ("MiniSmall", &mini_small),
        ("Mini4095", &mini_boundary),
        ("Regular4096", &regular_exact),
        ("RegularLarge", &regular_large),
    ]);
    assert!(raw.starts_with(&CFB_MAGIC));
    assert_eq!(raw.len() % 512, 0);

    let cfb = CfbContainer::open(raw, CfbLimits::default()).expect("open built CFB v3");
    assert_eq!(cfb.validate_directory_tree().expect("valid RB tree"), 6);

    assert!(cfb.has_stream("EmptyStream"));
    assert!(cfb.has_stream("minismall")); // case-insensitive lookup
    assert!(cfb.has_stream("MINI4095"));
    assert!(cfb.has_stream("Regular4096"));
    assert!(cfb.has_stream("RegularLarge"));
    assert!(!cfb.has_stream("DoesNotExist"));

    assert_eq!(cfb.read_stream("EmptyStream").unwrap(), empty);
    assert_eq!(cfb.read_stream("MiniSmall").unwrap(), mini_small);
    assert_eq!(cfb.read_stream("Mini4095").unwrap(), mini_boundary);
    assert_eq!(cfb.read_stream("Regular4096").unwrap(), regular_exact);
    assert_eq!(cfb.read_stream("RegularLarge").unwrap(), regular_large);
    assert_eq!(
        cfb.read_stream_by_path(&["RegularLarge"]).unwrap(),
        regular_large
    );
}

#[test]
fn build_v3_container_with_no_streams_and_only_mini_streams() {
    let empty_cfb_bytes = build_cfb_v3_container(&[]);
    let cfb0 = CfbContainer::open(empty_cfb_bytes, CfbLimits::default()).expect("empty CFB");
    assert!(cfb0.stream_names().is_empty());
    assert_eq!(cfb0.validate_directory_tree().unwrap(), 1);

    let mini_only = build_cfb_v3_container(&[
        ("WordDocument", b"short"),
        ("\u{0005}SummaryInformation", b"meta"),
    ]);
    let cfb1 = CfbContainer::open(mini_only, CfbLimits::default()).expect("mini-only CFB");
    assert_eq!(cfb1.read_stream("WordDocument").unwrap(), b"short");
    assert_eq!(
        cfb1.read_stream("\u{0005}SummaryInformation").unwrap(),
        b"meta"
    );
    assert_eq!(cfb1.list_root_entries().len(), 2);
}

#[test]
fn build_v3_container_many_streams_spans_multiple_directory_and_fat_sectors() {
    let mut payloads: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..40usize {
        let len = if i % 2 == 0 {
            128 + i * 37
        } else {
            4200 + i * 250
        };
        let data: Vec<u8> = (0..len).map(|j| ((i + j * 13) & 0xFF) as u8).collect();
        payloads.push((format!("Stream{:02}", i), data));
    }
    let refs: Vec<(&str, &[u8])> = payloads
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    let raw = build_cfb_v3_container(&refs);
    let cfb = CfbContainer::open(raw, CfbLimits::default()).expect("open 40-stream CFB");
    assert_eq!(cfb.stream_names().len(), 40);
    assert_eq!(cfb.validate_directory_tree().unwrap(), 41);
    for (name, expected) in &payloads {
        let actual = cfb.read_stream(name).expect("read stream");
        assert_eq!(&actual, expected, "mismatch on {}", name);
    }
}

#[test]
fn fail_closed_on_invalid_magic_and_truncated_header() {
    assert_eq!(
        CfbContainer::open(vec![], CfbLimits::default()).unwrap_err(),
        CfbError::InvalidMagic
    );
    assert_eq!(
        CfbContainer::open(b"PK\x03\x04zip_not_cfb".to_vec(), CfbLimits::default()).unwrap_err(),
        CfbError::InvalidMagic
    );
    let mut short = vec![0u8; 256];
    short[0..8].copy_from_slice(&CFB_MAGIC);
    assert_eq!(
        CfbContainer::open(short, CfbLimits::default()).unwrap_err(),
        CfbError::InvalidMagic
    );
}

#[test]
fn fail_closed_on_unsupported_sector_shift() {
    let mut raw = build_cfb_v3_container(&[("A", b"payload")]);
    // Offset 30..32 is sector shift (valid: 9 or 12)
    raw[30..32].copy_from_slice(&7u16.to_le_bytes());
    assert_eq!(
        CfbContainer::open(raw, CfbLimits::default()).unwrap_err(),
        CfbError::UnsupportedSectorShift(7)
    );
}

#[test]
fn fail_closed_on_container_size_and_stream_size_limits() {
    let payload = vec![0x42u8; 8192];
    let raw = build_cfb_v3_container(&[("BigStream", &payload)]);

    let tight_container = CfbLimits {
        max_container_bytes: 1024,
        ..CfbLimits::default()
    };
    assert!(matches!(
        CfbContainer::open(raw.clone(), tight_container).unwrap_err(),
        CfbError::StreamTooLarge { .. }
    ));

    let tight_stream = CfbLimits {
        max_stream_bytes: 2048,
        ..CfbLimits::default()
    };
    let cfb = CfbContainer::open(raw, tight_stream).expect("open container");
    assert!(matches!(
        cfb.read_stream("BigStream").unwrap_err(),
        CfbError::StreamTooLarge { .. }
    ));
}

#[test]
fn fail_closed_on_directory_entry_budget_bomb() {
    let raw = build_cfb_v3_container(&[
        ("S1", b"a"),
        ("S2", b"b"),
        ("S3", b"c"),
        ("S4", b"d"),
        ("S5", b"e"),
    ]);
    let tiny_dir_limit = CfbLimits {
        max_directory_entries: 2,
        ..CfbLimits::default()
    };
    assert!(matches!(
        CfbContainer::open(raw, tiny_dir_limit).unwrap_err(),
        CfbError::DirectoryBomb { .. }
    ));
}

#[test]
fn fail_closed_on_fat_chain_self_loop_cycle() {
    let payload = vec![0x77u8; 8192];
    let mut raw = build_cfb_v3_container(&[("LoopStream", &payload)]);
    // Find FAT sector from header DIFAT[0] at offset 76
    let fat_sec = u32::from_le_bytes([raw[76], raw[77], raw[78], raw[79]]) as usize;
    let fat_off = (fat_sec + 1) * 512;
    // Sector 0 belongs to LoopStream: point FAT[0] -> 0 to create a direct cycle!
    raw[fat_off..fat_off + 4].copy_from_slice(&0u32.to_le_bytes());

    // The container-wide sector ownership scan catches the loop at open time,
    // before any stream is read.
    assert!(matches!(
        CfbContainer::open(raw, CfbLimits::default()).unwrap_err(),
        CfbError::FatChainCycle { .. }
    ));
}

#[test]
fn fail_closed_on_missing_stream_and_empty_path() {
    let raw = build_cfb_v3_container(&[("OnlyOne", b"data")]);
    let cfb = CfbContainer::open(raw, CfbLimits::default()).expect("open");
    assert_eq!(
        cfb.read_stream("Missing").unwrap_err(),
        CfbError::StreamNotFound("Missing".to_string())
    );
    assert_eq!(
        cfb.read_stream_by_path(&[]).unwrap_err(),
        CfbError::StreamNotFound(String::new())
    );
    assert!(matches!(
        cfb.read_stream_by_path(&["NoStorage", "OnlyOne"])
            .unwrap_err(),
        CfbError::StreamNotFound(_)
    ));
}

#[test]
fn cfb_error_display_and_std_error_coverage() {
    let samples = [
        CfbError::InvalidMagic,
        CfbError::TruncatedContainer,
        CfbError::UnsupportedSectorShift(15),
        CfbError::FatChainCycle {
            start_sector: 3,
            steps: 10,
        },
        CfbError::SectorOutOfBounds {
            sector: 99,
            max_sectors: 12,
        },
        CfbError::StreamTooLarge {
            bytes: 9999,
            limit: 1024,
        },
        CfbError::DirectoryBomb {
            entries: 500,
            limit: 100,
        },
        CfbError::StreamNotFound("WordDocument".to_string()),
    ];
    for e in samples {
        let dyn_err: &dyn std::error::Error = &e;
        assert!(!dyn_err.to_string().is_empty());
    }
}

#[test]
fn opens_real_apache_poi_doc_ole2_containers_and_validates_tree() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/apache_poi_doc");
    for fname in [
        "Lists.doc",
        "47304.doc",
        "52420.doc",
        "56880.doc",
        "Bug44603.doc",
    ] {
        let bytes = fs::read(corpus.join(fname)).expect("read real .doc");
        let cfb = CfbContainer::open(bytes, CfbLimits::default())
            .unwrap_or_else(|e| panic!("CFB open failed on {}: {}", fname, e));
        assert!(
            cfb.has_stream("WordDocument"),
            "missing WordDocument in {}",
            fname
        );
        let wd = cfb.read_stream("WordDocument").expect("read WordDocument");
        assert!(wd.len() >= 68);
        assert!(cfb.validate_directory_tree().unwrap() >= 2);
    }
}
