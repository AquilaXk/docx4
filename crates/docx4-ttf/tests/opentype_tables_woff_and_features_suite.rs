// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-ttf`: SFNT table parsing on real system TrueType/OpenType
//! fonts, WOFF1 encode/decode round-trip, ODTTF GUID key parsing & XOR involution, OpenType
//! feature registry & BCP-47 langSys resolution, vertical metrics & glyph outlines, and
//! Fail-Closed rejection of truncated/malformed SFNT binaries.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use docx4_ttf::feature_registry::{
    compile_word_feature_pipeline, lookup_opentype_feature, resolve_bcp47_lang_sys,
    WordTypographyOptions,
};
use docx4_ttf::woff_odttf::{
    decode_woff1_to_sfnt, encode_sfnt_to_woff1_uncompressed, parse_odttf_guid_key,
    pure_inflate_zlib, xor_odttf_font_bytes,
};
use docx4_ttf::{decode_embedded_or_web_font, TrueTypeFont};
use docx4_units::HalfPt;

fn find_system_ttf() -> Option<Vec<u8>> {
    let candidates = [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
        "/System/Library/Fonts/Supplemental/Courier New.ttf",
        "/Library/Fonts/Arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ];
    for c in candidates {
        if Path::new(c).exists() {
            if let Ok(b) = fs::read(c) {
                return Some(b);
            }
        }
    }
    None
}

fn minimal_synthetic_sfnt() -> Vec<u8> {
    // Build a valid minimal SFNT with required tables: head, hhea, maxp, hmtx, cmap, loca, glyf
    fn pad4(v: &mut Vec<u8>) {
        while !v.len().is_multiple_of(4) {
            v.push(0);
        }
    }
    fn checksum(data: &[u8]) -> u32 {
        let mut sum = 0u32;
        let mut i = 0;
        while i < data.len() {
            let b0 = data[i];
            let b1 = *data.get(i + 1).unwrap_or(&0);
            let b2 = *data.get(i + 2).unwrap_or(&0);
            let b3 = *data.get(i + 3).unwrap_or(&0);
            sum = sum.wrapping_add(u32::from_be_bytes([b0, b1, b2, b3]));
            i += 4;
        }
        sum
    }

    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes()); // magic
    head[18..20].copy_from_slice(&1000u16.to_be_bytes()); // unitsPerEm = 1000
    head[50..52].copy_from_slice(&0i16.to_be_bytes()); // indexToLocFormat = short (0)

    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800i16.to_be_bytes()); // ascender
    hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes()); // descender
    hhea[8..10].copy_from_slice(&100i16.to_be_bytes()); // lineGap
    hhea[34..36].copy_from_slice(&2u16.to_be_bytes()); // numberOfHMetrics = 2

    let mut maxp = vec![0u8; 6];
    maxp[0..4].copy_from_slice(&0x0000_5000u32.to_be_bytes());
    maxp[4..6].copy_from_slice(&2u16.to_be_bytes()); // numGlyphs = 2

    // hmtx: gid 0 (.notdef) adv=500, gid 1 ('A') adv=650
    let mut hmtx = Vec::new();
    hmtx.extend_from_slice(&500u16.to_be_bytes());
    hmtx.extend_from_slice(&0i16.to_be_bytes());
    hmtx.extend_from_slice(&650u16.to_be_bytes());
    hmtx.extend_from_slice(&20i16.to_be_bytes());

    // cmap format 4 mapping 'A' (65) -> gid 1
    let mut cmap = Vec::new();
    cmap.extend_from_slice(&0u16.to_be_bytes()); // version
    cmap.extend_from_slice(&1u16.to_be_bytes()); // numTables
    cmap.extend_from_slice(&3u16.to_be_bytes()); // platformID=3 (Windows)
    cmap.extend_from_slice(&1u16.to_be_bytes()); // encodingID=1 (Unicode BMP)
    cmap.extend_from_slice(&12u32.to_be_bytes()); // offset=12
                                                  // format 4 subtable (segCount=2 -> segCountX2=4)
    cmap.extend_from_slice(&4u16.to_be_bytes()); // format
    cmap.extend_from_slice(&32u16.to_be_bytes()); // length
    cmap.extend_from_slice(&0u16.to_be_bytes()); // language
    cmap.extend_from_slice(&4u16.to_be_bytes()); // segCountX2
    cmap.extend_from_slice(&4u16.to_be_bytes()); // searchRange
    cmap.extend_from_slice(&1u16.to_be_bytes()); // entrySelector
    cmap.extend_from_slice(&0u16.to_be_bytes()); // rangeShift
    cmap.extend_from_slice(&65u16.to_be_bytes()); // endCode[0] = 'A'
    cmap.extend_from_slice(&0xFFFFu16.to_be_bytes()); // endCode[1]
    cmap.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
    cmap.extend_from_slice(&65u16.to_be_bytes()); // startCode[0] = 'A'
    cmap.extend_from_slice(&0xFFFFu16.to_be_bytes()); // startCode[1]
    cmap.extend_from_slice(&((-64i16) as u16).to_be_bytes()); // idDelta[0]: 65 + (-64) = 1
    cmap.extend_from_slice(&1u16.to_be_bytes()); // idDelta[1]
    cmap.extend_from_slice(&0u16.to_be_bytes()); // idRangeOffset[0]
    cmap.extend_from_slice(&0u16.to_be_bytes()); // idRangeOffset[1]

    // Minimal simple glyf (empty gid 0, empty gid 1)
    let loca = vec![0u8; 6]; // 3 u16 offsets = [0, 0, 0]
    let glyf = vec![0u8; 4];

    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"cmap", cmap),
        (*b"glyf", glyf),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca),
        (*b"maxp", maxp),
    ];
    tables.sort_by_key(|(t, _)| *t);

    let num_tables = tables.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&64u16.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&48u16.to_be_bytes());

    let mut offset = 12 + (tables.len() * 16);
    for (tag, data) in &tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += (data.len() + 3) & !3;
    }
    for (_, mut data) in tables {
        pad4(&mut data);
        out.extend_from_slice(&data);
    }
    out
}

#[test]
fn synthetic_sfnt_parses_metrics_cmap_and_roundtrips_through_woff1_and_odttf() {
    let sfnt = minimal_synthetic_sfnt();
    let font =
        TrueTypeFont::parse(Arc::<[u8]>::from(sfnt.clone()), 0).expect("parse synthetic sfnt");
    assert_eq!(font.glyph_id('A'), 1);
    assert_eq!(font.glyph_advance_units(1), 650);
    assert_eq!(font.glyph_lsb_units(1), 20);
    let adv_twip = font.char_advance_twip('A', HalfPt(20)); // 10pt = 200 twip * 0.65 = 130 twip
    assert!((adv_twip.0 - 130).abs() <= 2, "adv_twip={}", adv_twip.0);

    let (asc, desc, gap) = font.word_vertical_twips(HalfPt(20));
    assert!(asc.0 > 0 && desc.0 > 0 && gap.0 >= 0);

    // WOFF1 encode -> decode must recover identical SFNT table directory
    let woff1 = encode_sfnt_to_woff1_uncompressed(&sfnt).expect("encode woff1");
    assert!(woff1.starts_with(b"wOFF"));
    let decoded_sfnt = decode_woff1_to_sfnt(&woff1).expect("decode woff1");
    let font2 =
        TrueTypeFont::parse(Arc::<[u8]>::from(decoded_sfnt), 0).expect("reparse from woff1");
    assert_eq!(font2.glyph_id('A'), 1);
    assert_eq!(font2.glyph_advance_units(1), 650);

    // ODTTF GUID key parse + XOR involution
    let guid = "{A1B2C3D4-E5F6-1234-5678-9ABCDEF01234}";
    let key = parse_odttf_guid_key(guid).expect("parse guid");
    assert_eq!(key.len(), 16);
    let obf = xor_odttf_font_bytes(&sfnt, guid).expect("obfuscate");
    assert_ne!(&obf[0..32], &sfnt[0..32]);
    let deobf = xor_odttf_font_bytes(&obf, guid).expect("deobfuscate");
    assert_eq!(deobf, sfnt);

    // Unified embedded/web decoder handles both WOFF1 and ODTTF
    let via_web = decode_embedded_or_web_font(&woff1, None).expect("decode web woff1");
    assert!(!via_web.is_empty());
    let via_odttf = decode_embedded_or_web_font(&obf, Some(guid)).expect("decode odttf");
    assert_eq!(via_odttf, sfnt);

    // Fail-closed guards on bad inputs
    assert!(TrueTypeFont::parse(Arc::<[u8]>::from(b"SHORT".as_slice()), 0).is_err());
    assert!(decode_woff1_to_sfnt(b"not a woff").is_err());
    assert!(parse_odttf_guid_key("invalid-guid").is_err());
    assert!(pure_inflate_zlib(b"bad zlib", 1024).is_err());
}

#[test]
fn opentype_feature_registry_and_bcp47_langsys_cover_global_scripts() {
    for tag in [
        b"liga", b"kern", b"smcp", b"c2sc", b"tnum", b"onum", b"dlig", b"ccmp", b"mark",
    ] {
        assert!(
            lookup_opentype_feature(tag).is_some(),
            "missing feature tag {:?}",
            std::str::from_utf8(tag)
        );
    }

    let (lang_ko, script_ko) = resolve_bcp47_lang_sys("ko-KR");
    assert_eq!(&script_ko, b"hang");
    assert_eq!(&lang_ko, b"KOR ");

    let (_lang_ar, script_ar) = resolve_bcp47_lang_sys("ar-SA");
    assert_eq!(&script_ar, b"arab");

    let (_lang_en, script_en) = resolve_bcp47_lang_sys("en-US");
    assert_eq!(&script_en, b"latn");

    let opts = WordTypographyOptions {
        use_contextual_alternates: true,
        small_caps: true,
        ..WordTypographyOptions::default()
    };
    let pipeline = compile_word_feature_pipeline(b"latn", &opts);
    assert!(pipeline.iter().any(|t| t == b"liga"));
    assert!(pipeline.iter().any(|t| t == b"smcp"));
    assert!(pipeline.iter().any(|t| t == b"calt"));
}

#[test]
fn real_system_truetype_font_parses_tables_outlines_and_gpos_gsub() {
    let Some(bytes) = find_system_ttf() else {
        return;
    };
    let font = TrueTypeFont::parse(Arc::<[u8]>::from(bytes), 0).expect("parse system ttf");
    assert!(font.has_glyf_outlines() || font.is_cff_font());
    assert!(font.raw_table_bytes(b"head").is_some());
    assert!(font.raw_table_bytes(b"cmap").is_some());

    let gid_a = font.glyph_id('A');
    assert_ne!(gid_a, 0);
    assert!(font.glyph_advance_units(gid_a) > 0);

    let outline = font.glyph_outline(gid_a).expect("outline for 'A'");
    assert!(
        !outline.segments.is_empty(),
        "outline for 'A' must have segments"
    );

    let name = font.parse_name_table().expect("name table");
    assert!(name.family_name().is_some());
    assert!(font.parse_post_table().is_some());
    assert!(font.parse_os2_metrics().is_some());

    let (fam, _feat_count, _has_kern) = font.inspect_typography_tables("en-US");
    assert!(fam.is_some());

    // Shape a short ASCII glyph run through the font's GSUB/GPOS pipeline
    let gids: Vec<u16> = "AVATAR fi fl".chars().map(|c| font.glyph_id(c)).collect();
    let (shaped_items, pos_glyphs) =
        font.shape_glyphs(&gids, "en-US", &WordTypographyOptions::default());
    assert!(!shaped_items.is_empty());
    assert_eq!(shaped_items.len(), pos_glyphs.len());
}
