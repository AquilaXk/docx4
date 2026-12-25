// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_proof::affix::HunspellDictionary;
use docx4_proof::pack_codec::{
    apply_delta_patch_to_hunspell, coalesce_delta_patches, crc32_ieee, decode_pack_binary,
    decode_pack_text, decode_patch_binary, decode_patch_text, diff_hunspell_dictionaries,
    encode_pack_binary, encode_pack_text, encode_patch_binary, encode_patch_text, fnv1a_64,
    CodecError, DeltaEntry, DeltaOpKind, DictionaryDeltaPatch, DictionaryPack, CODEC_VERSION,
    MAX_ENTRIES, MAX_FIELD_STRING_BYTES, PACK_MAGIC,
};
use docx4_proof::ProofEngine;
use std::collections::BTreeMap;

fn sample_pack() -> DictionaryPack {
    let mut metadata = BTreeMap::new();
    metadata.insert("author".to_string(), "docx4".to_string());
    metadata.insert("license".to_string(), "MIT".to_string());
    DictionaryPack {
        locale: "en-US".to_string(),
        version_label: "2026.1".to_string(),
        aff_text: "SET UTF-8\nSFX S Y 1\nSFX S 0 s .\n--- literal line\n\\escaped".to_string(),
        dic_text: "2\ncat/S\ndog/S".to_string(),
        metadata,
    }
}

fn sample_patch() -> DictionaryDeltaPatch {
    DictionaryDeltaPatch {
        base_locale: "en-US".to_string(),
        sequence: 7,
        entries: vec![
            DeltaEntry {
                op: DeltaOpKind::Add,
                locale: "en-US".to_string(),
                word: "rustacean".to_string(),
                flags: "S".to_string(),
            },
            DeltaEntry {
                op: DeltaOpKind::Remove,
                locale: "en-US".to_string(),
                word: "obsolete".to_string(),
                flags: String::new(),
            },
            DeltaEntry {
                op: DeltaOpKind::Ignore,
                locale: "*".to_string(),
                word: "DocxToken".to_string(),
                flags: String::new(),
            },
        ],
    }
}

#[test]
fn checksum_standard_vectors_match_ieee_crc32_and_fnv1a64() {
    assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn pack_binary_roundtrip_and_proof_engine_loader() {
    let pack = sample_pack();
    let bytes = encode_pack_binary(&pack).ok().unwrap_or_default();
    assert!(bytes.starts_with(&PACK_MAGIC));

    let decoded = decode_pack_binary(&bytes);
    assert_eq!(decoded, Ok(pack));

    let mut engine = ProofEngine::new();
    let loaded = engine.load_binary_pack(&bytes);
    assert!(loaded.is_ok());
    let dict = engine.store.get_or_load("en-US");
    assert!(dict
        .as_ref()
        .is_some_and(|d| d.check_word("cats") && d.check_word("dogs")));
}

#[test]
fn pack_text_roundtrip_preserves_escaped_markers_and_verifies_checksum() {
    let pack = sample_pack();
    let text = encode_pack_text(&pack).ok().unwrap_or_default();
    assert!(text.starts_with(&format!("DOCX4-PACK v{}\n", CODEC_VERSION)));
    assert_eq!(decode_pack_text(&text), Ok(pack));

    let tampered = text.replacen("dog/S", "fox/S", 1);
    assert!(matches!(
        decode_pack_text(&tampered),
        Err(CodecError::ChecksumMismatch { .. })
    ));
}

#[test]
fn patch_binary_and_text_roundtrip() {
    let patch = sample_patch();
    let bin = encode_patch_binary(&patch).ok().unwrap_or_default();
    assert_eq!(decode_patch_binary(&bin), Ok(patch.clone()));

    let txt = encode_patch_text(&patch).ok().unwrap_or_default();
    assert_eq!(decode_patch_text(&txt), Ok(patch));
}

#[test]
fn binary_decoder_fails_closed_on_magic_version_truncation_trailing_and_corruption() {
    let valid = encode_pack_binary(&sample_pack()).ok().unwrap_or_default();

    let mut bad_magic = valid.clone();
    bad_magic[0] = b'X';
    assert_eq!(
        decode_pack_binary(&bad_magic),
        Err(CodecError::InvalidMagic)
    );

    let mut bad_ver = valid.clone();
    bad_ver[4] = 99;
    assert_eq!(
        decode_pack_binary(&bad_ver),
        Err(CodecError::UnsupportedVersion(99))
    );

    assert_eq!(
        decode_pack_binary(&valid[..10]),
        Err(CodecError::TruncatedInput)
    );
    assert_eq!(
        decode_pack_binary(&valid[..valid.len() - 1]),
        Err(CodecError::TruncatedInput)
    );

    let mut with_trailing = valid.clone();
    with_trailing.push(0xAA);
    assert_eq!(
        decode_pack_binary(&with_trailing),
        Err(CodecError::TrailingBytes(1))
    );

    let mut corrupted = valid;
    let last = corrupted.len() - 1;
    corrupted[last] ^= 0xFF;
    assert!(matches!(
        decode_pack_binary(&corrupted),
        Err(CodecError::ChecksumMismatch { .. })
    ));
}

#[test]
fn binary_decoder_fails_closed_on_forged_limits_invalid_utf8_and_bad_op_tag() {
    let mut oversized_entries_payload = Vec::new();
    oversized_entries_payload.extend_from_slice(&0u32.to_le_bytes());
    oversized_entries_payload.extend_from_slice(&0u64.to_le_bytes());
    oversized_entries_payload.extend_from_slice(&((MAX_ENTRIES as u32) + 1).to_le_bytes());
    let framed = build_raw_frame(*b"D4DP", &oversized_entries_payload);
    assert_eq!(
        decode_patch_binary(&framed),
        Err(CodecError::EntryLimitExceeded(MAX_ENTRIES + 1))
    );

    let mut oversized_str_payload = Vec::new();
    oversized_str_payload.extend_from_slice(&((MAX_FIELD_STRING_BYTES as u32) + 5).to_le_bytes());
    let framed_str = build_raw_frame(*b"D4DP", &oversized_str_payload);
    assert_eq!(
        decode_patch_binary(&framed_str),
        Err(CodecError::StringLimitExceeded(MAX_FIELD_STRING_BYTES + 5))
    );

    let mut bad_utf8_payload = Vec::new();
    bad_utf8_payload.extend_from_slice(&2u32.to_le_bytes());
    bad_utf8_payload.extend_from_slice(&[0xFF, 0xFE]);
    let framed_utf8 = build_raw_frame(*b"D4DP", &bad_utf8_payload);
    assert_eq!(
        decode_patch_binary(&framed_utf8),
        Err(CodecError::InvalidUtf8)
    );

    let mut bad_op_payload = Vec::new();
    bad_op_payload.extend_from_slice(&0u32.to_le_bytes());
    bad_op_payload.extend_from_slice(&1u64.to_le_bytes());
    bad_op_payload.extend_from_slice(&1u32.to_le_bytes());
    bad_op_payload.push(99u8);
    let framed_op = build_raw_frame(*b"D4DP", &bad_op_payload);
    assert_eq!(
        decode_patch_binary(&framed_op),
        Err(CodecError::InvalidOpTag(99))
    );
}

#[test]
fn delta_patch_hunspell_apply_diff_and_coalesce() {
    let aff = "SET UTF-8\nSFX S Y 1\nSFX S 0 s .\n";
    let mut base = HunspellDictionary::parse(aff, "2\ncat/S\nobsolete\n");
    let updated = HunspellDictionary::parse(aff, "2\ncat/S\nrustacean/S\n");

    let diff = diff_hunspell_dictionaries(&base, &updated, "en-US", 2);
    let report = apply_delta_patch_to_hunspell(&diff, &mut base, "en-US");
    assert_eq!((report.added, report.removed), (1, 1));
    assert!(base.check_word("rustaceans"));
    assert!(!base.check_word("obsolete"));

    let p1 = DictionaryDeltaPatch {
        base_locale: "en-US".to_string(),
        sequence: 1,
        entries: vec![DeltaEntry {
            op: DeltaOpKind::Add,
            locale: "en-US".to_string(),
            word: "alpha".to_string(),
            flags: String::new(),
        }],
    };
    let p2 = DictionaryDeltaPatch {
        base_locale: "en-US".to_string(),
        sequence: 2,
        entries: vec![DeltaEntry {
            op: DeltaOpKind::Remove,
            locale: "en-US".to_string(),
            word: "alpha".to_string(),
            flags: String::new(),
        }],
    };
    let merged = coalesce_delta_patches(&[p1, p2]);
    assert_eq!(merged.sequence, 2);
    assert_eq!(merged.entries.len(), 1);
    assert_eq!(merged.entries[0].op, DeltaOpKind::Remove);
}

#[test]
fn text_codec_rejects_malformed_headers_and_checksum_mismatch() {
    assert_eq!(
        decode_pack_text("WRONG v1\nCRC32: 0\nFNV1A: 0\n"),
        Err(CodecError::InvalidMagic)
    );
    assert!(matches!(
        decode_patch_text(
            "DOCX4-PATCH v1\nCRC32: deadbeef\nFNV1A: 0000000000000000\nADD en-US foo\n"
        ),
        Err(CodecError::ChecksumMismatch { .. })
    ));
    let mut bad_pack = sample_pack();
    bad_pack.locale = "x".repeat(MAX_FIELD_STRING_BYTES + 1);
    assert_eq!(
        encode_pack_binary(&bad_pack),
        Err(CodecError::StringLimitExceeded(MAX_FIELD_STRING_BYTES + 1))
    );
}

#[test]
fn patch_locale_filtering_skips_non_matching_dictionaries() {
    let aff = "SET UTF-8\n";
    let mut ko_dict = HunspellDictionary::parse(aff, "1\n사과\n");
    let patch = DictionaryDeltaPatch {
        base_locale: "en-US".to_string(),
        sequence: 3,
        entries: vec![
            DeltaEntry {
                op: DeltaOpKind::Add,
                locale: "en-US".to_string(),
                word: "englishonly".to_string(),
                flags: String::new(),
            },
            DeltaEntry {
                op: DeltaOpKind::Add,
                locale: "*".to_string(),
                word: "globalterm".to_string(),
                flags: String::new(),
            },
            DeltaEntry {
                op: DeltaOpKind::Add,
                locale: "ko-KR".to_string(),
                word: "문서".to_string(),
                flags: String::new(),
            },
        ],
    };
    let report = apply_delta_patch_to_hunspell(&patch, &mut ko_dict, "ko-KR");
    assert_eq!(report.added, 2);
    assert!(!ko_dict.check_word("englishonly"));
    assert!(ko_dict.check_word("globalterm"));
    assert!(ko_dict.check_word("문서"));
}

fn build_raw_frame(magic: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(24 + payload.len());
    out.extend_from_slice(&magic);
    out.extend_from_slice(&CODEC_VERSION.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&crc32_ieee(payload).to_le_bytes());
    out.extend_from_slice(&fnv1a_64(payload).to_le_bytes());
    out.extend_from_slice(payload);
    out
}
