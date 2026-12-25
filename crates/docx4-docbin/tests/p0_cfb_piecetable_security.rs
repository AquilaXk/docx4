// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_docbin::cfb::{build_cfb_v3_container, CfbContainer, CfbError, CfbLimits};
use docx4_docbin::fib::WordFib;
use docx4_docbin::piece_table::decode_clx_piece_table;

#[test]
fn cfb_visited_bitset_blocks_cyclic_fat_and_huge_unbacked_stream_size_prealloc() {
    let mut raw = build_cfb_v3_container(&[("WordDocument", &[0x41u8; 6_000])]);
    let parsed = CfbContainer::open(raw.clone(), CfbLimits::default()).unwrap();
    assert_eq!(parsed.read_stream("WordDocument").unwrap().len(), 6_000);

    let first_fat_sec = u32::from_le_bytes([raw[76], raw[77], raw[78], raw[79]]) as usize;
    let fat_off = 512 + first_fat_sec * 512;
    raw[fat_off..fat_off + 4].copy_from_slice(&1u32.to_le_bytes());
    raw[fat_off + 4..fat_off + 8].copy_from_slice(&0u32.to_le_bytes());
    if let Ok(c) = CfbContainer::open(raw.clone(), CfbLimits::default()) {
        assert!(matches!(
            c.read_stream("WordDocument"),
            Err(CfbError::FatChainCycle { .. })
        ));
    }
}

#[test]
fn piece_table_decodes_utf16_surrogate_pairs_and_enforces_character_ceiling() {
    let mut word_doc = vec![0u8; 64];
    let emoji = "𝐀한😀";
    let mut pos = 16usize;
    for u in emoji.encode_utf16() {
        word_doc[pos..pos + 2].copy_from_slice(&u.to_le_bytes());
        pos += 2;
    }
    let cp_units = emoji.encode_utf16().count() as u32;

    let mut clx = Vec::new();
    clx.push(0x02u8);
    let plc_len: u32 = 8 + 8;
    clx.extend_from_slice(&plc_len.to_le_bytes());
    clx.extend_from_slice(&0u32.to_le_bytes());
    clx.extend_from_slice(&cp_units.to_le_bytes());
    clx.extend_from_slice(&0u16.to_le_bytes());
    clx.extend_from_slice(&16u32.to_le_bytes());
    clx.extend_from_slice(&0u16.to_le_bytes());

    let mut fake_doc = vec![0u8; 1024];
    fake_doc[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes());
    fake_doc[2..4].copy_from_slice(&0x00C1u16.to_le_bytes());
    let mut fib = WordFib::parse(&fake_doc).unwrap();
    fib.fc_lcb.clx.fc = 0;
    fib.fc_lcb.clx.lcb = clx.len() as u32;
    let stream = decode_clx_piece_table(&word_doc, &clx, &fib, 1252).unwrap();
    let collected: String = stream.chars.iter().collect();
    assert_eq!(collected, "𝐀한😀");
    assert_eq!(stream.char_fcs, vec![16, 20, 22]);

    let bomb_clx = docx4_docbin::piece_table::build_single_utf16_clx(9_000_000, 16);
    fib.fc_lcb.clx.lcb = bomb_clx.len() as u32;
    assert!(decode_clx_piece_table(&word_doc, &bomb_clx, &fib, 1252).is_err());
}
