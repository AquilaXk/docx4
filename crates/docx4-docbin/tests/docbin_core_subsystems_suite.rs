// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine core subsystem unit & integration tests for `docx4-docbin`:
//! SBCS & CJK codepage codecs, RC4/MD5/SHA-1/XOR encryption & synthesis round-trips,
//! [MS-DOC] legacy 6/95 SPRM transcoding & DOP parsing, FIB & Piece Table bounds, and SPRM bitfields.

use docx4_docbin::bridge::{synthesize_legacy_doc_bytes, LegacyDocEncryption};
use docx4_docbin::codepage_cjk::{decode_codepage_bytes, encode_codepage_str};
use docx4_docbin::codepage_sbcs::{
    decode_sbcs_bytes, encode_sbcs_str, lcid_to_default_codepage, sbcs_high_table,
};
use docx4_docbin::crypto_rc4::{md5_digest, sha1_digest, Rc4Cipher};
use docx4_docbin::fkp_styles_lists::{nfc_to_wml_num_fmt, sti_to_wml_style_id};
use docx4_docbin::piece_table::{build_single_utf16_clx, prm0_isprm_to_sprm};
use docx4_docbin::sprm::{parse_grpprl, sprm_opcode_name, DocChpProps, DocPapProps, DocSepProps};
use docx4_docbin::word95_dop::{
    map_word95_sprm_to_word97, parse_word_dop, transcode_word95_grpprl_to_word97,
};
use docx4_docbin::{
    convert_doc_to_docx_bytes, open_doc_bytes, open_encrypted_doc_bytes, DocBinError,
};

#[test]
fn sbcs_codepages_roundtrip_western_cyrillic_greek_turkish_and_macroman() {
    for cp in [
        1250u16, 1251, 1252, 1253, 1254, 1255, 1256, 1257, 1258, 10000,
    ] {
        assert!(
            sbcs_high_table(cp).is_some(),
            "missing SBCS table for cp{}",
            cp
        );
    }

    // CP1252 curly quotes & euro
    let cp1252_raw = [0x80, 0x93, b'O', b'K', 0x94, 0x97];
    let dec1252 = decode_sbcs_bytes(&cp1252_raw, 1252);
    assert_eq!(dec1252, "€\u{201C}OK\u{201D}\u{2014}");
    assert_eq!(encode_sbcs_str(&dec1252, 1252), cp1252_raw);

    // CP1251 Cyrillic
    let cyr = "Привет, мир!";
    let enc1251 = encode_sbcs_str(cyr, 1251);
    assert_eq!(decode_sbcs_bytes(&enc1251, 1251), cyr);

    // LCID -> default codepage mapping
    assert_eq!(lcid_to_default_codepage(0x0409), 1252);
    assert_eq!(lcid_to_default_codepage(0x0419), 1251);
    assert_eq!(lcid_to_default_codepage(0x0412), 949);
    assert_eq!(lcid_to_default_codepage(0x0411), 932);
    assert_eq!(lcid_to_default_codepage(0x0804), 936);
}

#[test]
fn cjk_codepages_roundtrip_korean_cp949_japanese_cp932_and_chinese_cp936() {
    let kr = "대한민국 문서 엔진";
    let enc_kr = encode_codepage_str(kr, 949);
    assert_eq!(decode_codepage_bytes(&enc_kr, 949), kr);

    let jp = "日本語テスト";
    let enc_jp = encode_codepage_str(jp, 932);
    assert_eq!(decode_codepage_bytes(&enc_jp, 932), jp);

    let cn = "简体中文测试";
    let enc_cn = encode_codepage_str(cn, 936);
    assert_eq!(decode_codepage_bytes(&enc_cn, 936), cn);
}

#[test]
fn md5_sha1_and_rc4_match_rfc_test_vectors() {
    // RFC 1321 MD5("abc") = 900150983cd24fb0d6963f7d28e17f72
    assert_eq!(
        md5_digest(b"abc"),
        [
            0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1,
            0x7f, 0x72
        ]
    );
    // FIPS 180-4 SHA-1("abc") = a9993e364706816aba3e25717850c26c9cd0d89d
    assert_eq!(
        sha1_digest(b"abc"),
        [
            0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78, 0x50,
            0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d
        ]
    );
    // RFC 6229 RC4("Key", "Plaintext") = BBF316E8D940AF0AD3
    let mut buf = *b"Plaintext";
    let mut rc4 = Rc4Cipher::new(b"Key");
    rc4.apply_keystream(&mut buf);
    assert_eq!(buf, [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
    let mut rc4_dec = Rc4Cipher::new(b"Key");
    rc4_dec.apply_keystream(&mut buf);
    assert_eq!(&buf, b"Plaintext");
}

#[test]
fn synthesize_and_reopen_unencrypted_xor_and_rc4_legacy_doc_containers() {
    let paras = ["Executive Summary", "Quarterly revenue grew 24%."];
    let rows = vec![vec!["Region", "ARR"], vec!["APAC", "$4.2M"]];

    // 1. Plaintext
    let plain = synthesize_legacy_doc_bytes(
        &paras,
        Some(&rows),
        "Q4 Plan",
        "QA Engineer",
        LegacyDocEncryption::None,
    );
    let doc = open_doc_bytes(&plain).expect("open synthesized plain .doc");
    let txt = doc.plain_text();
    assert!(txt.contains("Executive Summary"));
    assert!(txt.contains("APAC"));
    assert_eq!(doc.summary.title.as_deref(), Some("Q4 Plan"));
    let docx_bytes = convert_doc_to_docx_bytes(&plain, None).expect("convert to docx");
    assert!(docx_bytes.starts_with(b"PK\x03\x04"));

    // 2. XOR obfuscation
    let xor_doc = synthesize_legacy_doc_bytes(
        &paras,
        None,
        "Secret XOR",
        "QA",
        LegacyDocEncryption::XorObfuscation("swordfish"),
    );
    assert!(matches!(
        open_doc_bytes(&xor_doc).unwrap_err(),
        DocBinError::EncryptedPasswordRequired
    ));
    assert!(matches!(
        open_encrypted_doc_bytes(&xor_doc, "wrongpass").unwrap_err(),
        DocBinError::InvalidPasswordVerifier
    ));
    let dec_xor = open_encrypted_doc_bytes(&xor_doc, "swordfish").expect("decrypt XOR .doc");
    assert!(dec_xor.plain_text().contains("Executive Summary"));

    // 3. Office 97 Binary RC4
    let rc4_doc = synthesize_legacy_doc_bytes(
        &paras,
        None,
        "Secret RC4",
        "QA",
        LegacyDocEncryption::Office97Rc4 {
            password: "hunter2",
            salt: [0x11; 16],
        },
    );
    assert!(matches!(
        open_doc_bytes(&rc4_doc).unwrap_err(),
        DocBinError::EncryptedPasswordRequired
    ));
    assert!(matches!(
        open_encrypted_doc_bytes(&rc4_doc, "badpass").unwrap_err(),
        DocBinError::InvalidPasswordVerifier
    ));
    let dec_rc4 = open_encrypted_doc_bytes(&rc4_doc, "hunter2").expect("decrypt RC4 .doc");
    assert!(dec_rc4.plain_text().contains("Quarterly revenue"));
}

#[test]
fn sprm_parsers_handle_chp_pap_sep_and_word95_transcoding() {
    // CHP: bold=1, underline=1, color=FF3300, font size=28 (14pt), ftc_ascii=3
    let chp_bytes = [
        0x35, 0x08, 0x01, // sprmCFBold
        0x3E, 0x2A, 0x01, // sprmCKul
        0x70, 0x68, 0xFF, 0x33, 0x00, 0x00, // sprmCCv
        0x43, 0x4A, 28, 0, // sprmCHps
        0x4F, 0x4A, 3, 0, // sprmCRgFtc0
    ];
    let parsed = parse_grpprl(&chp_bytes);
    assert_eq!(parsed.len(), 5);
    assert_eq!(sprm_opcode_name(0x0835), "sprmCFBold");
    assert_eq!(sprm_opcode_name(0x246D), "sprmPFContextualSpacing");
    let mut chp = DocChpProps::default();
    chp.apply_grpprl(&chp_bytes);
    assert!(chp.bold);
    assert!(chp.underline);
    assert_eq!(chp.color_hex.as_deref(), Some("FF3300"));
    assert_eq!(chp.font_size_half_pt, 28);
    assert_eq!(chp.ftc_ascii, Some(3));

    // PAP: jc=center(1), keepNext, dxaLeft=720, dyaBefore=240, contextualSpacing
    let pap_bytes = [
        0x61, 0x24, 0x01, // sprmPJc = center
        0x06, 0x24, 0x01, // sprmPFKeepFollow
        0x5E, 0x84, 0xD0, 0x02, // sprmPDxaLeft = 720
        0x13, 0xA4, 0xF0, 0x00, // sprmPDyaBefore = 240
        0x6D, 0x24, 0x01, // sprmPFContextualSpacing
    ];
    let mut pap = DocPapProps::default();
    pap.apply_grpprl(&pap_bytes);
    assert_eq!(pap.jc, 1);
    assert!(pap.keep_next);
    assert_eq!(pap.dxa_left, 720);
    assert_eq!(pap.dya_before, 240);
    assert!(pap.contextual_spacing);

    // SEP: landscape, page width 15840, height 12240, cols=2
    let sep_bytes = [
        0x14, 0x30, 0x02, // landscape
        0x1F, 0xB0, 0xE0, 0x3D, // 15840
        0x20, 0xB0, 0xD0, 0x2F, // 12240
        0x0B, 0x50, 0x01, 0x00, // 2 cols (val+1)
    ];
    let mut sep = DocSepProps::default();
    sep.apply_grpprl(&sep_bytes);
    assert!(sep.landscape);
    assert_eq!(sep.page_width_twip, 15840);
    assert_eq!(sep.page_height_twip, 12240);
    assert_eq!(sep.cols, 2);

    // [MS-DOC] legacy 6/95 transcoding & DOP parsing
    assert!(map_word95_sprm_to_word97(85).is_some()); // bold
    let w97 = transcode_word95_grpprl_to_word97(&[85, 1, 86, 1]);
    let mut chp95 = DocChpProps::default();
    chp95.apply_grpprl(&w97);
    assert!(chp95.bold);
    assert!(chp95.italic);

    let mut dop_raw = vec![0u8; 84];
    dop_raw[10..12].copy_from_slice(&720u16.to_le_bytes()); // dxaTab
    let dop = parse_word_dop(&dop_raw);
    assert_eq!(dop.default_tab_width_twip, 720);
}

#[test]
fn list_nfc_style_sti_and_piece_table_helpers_cover_spec_mappings() {
    assert_eq!(nfc_to_wml_num_fmt(0), "decimal");
    assert_eq!(nfc_to_wml_num_fmt(1), "upperRoman");
    assert_eq!(nfc_to_wml_num_fmt(23), "bullet");
    assert_eq!(nfc_to_wml_num_fmt(24), "ganada");
    assert_eq!(nfc_to_wml_num_fmt(255), "none");

    assert_eq!(sti_to_wml_style_id(0, "Normal"), "Normal");
    assert_eq!(sti_to_wml_style_id(1, "Heading 1"), "Heading1");
    assert_eq!(sti_to_wml_style_id(180, "List Paragraph"), "ListParagraph");
    assert_eq!(sti_to_wml_style_id(999, "Custom Banner!"), "CustomBanner");

    assert_eq!(prm0_isprm_to_sprm(0x46), Some(0x0835));
    let clx = build_single_utf16_clx(10, 1024);
    assert_eq!(clx[0], 0x02);
    assert_eq!(clx.len(), 21);
}
