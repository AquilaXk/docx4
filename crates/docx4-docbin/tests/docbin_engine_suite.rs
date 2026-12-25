// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_docbin::bookmarks_fields_shapes::{
    filetime_to_iso8601, is_safe_external_hyperlink_url, parse_bookmarks, parse_comment_metadata,
    parse_comment_owners, parse_document_summary_stream, parse_word_field_instruction,
    DocFieldKind,
};
use docx4_docbin::bridge::{synthesize_legacy_doc_bytes, LegacyDocEncryption};
use docx4_docbin::cfb::{build_cfb_v3_container, CfbContainer, CfbError, CfbLimits};
use docx4_docbin::crypto_rc4::{
    apply_cryptoapi_rc4_stream, apply_office97_rc4_stream, apply_word_xor_stream,
    build_office97_rc4_verifier, derive_cryptoapi_rc4_base_hash, derive_cryptoapi_rc4_block_key,
    derive_office97_rc4_base_key, derive_word_xor_obfuscation_array, md5_digest, sha1_digest,
    verify_cryptoapi_rc4_password, verify_office97_rc4_password, Rc4Cipher,
};
use docx4_docbin::doc_inspector::{
    compute_doc_statistics, extract_document_outline, extract_hyperlinks_and_refs,
    extract_tables_as_grids, validate_doc_binary_integrity,
};
use docx4_docbin::escher_drawing::{
    decode_escher_fopt, decode_escher_fsp, decode_officeart_colorref, emit_drawingml_for_shape,
    extract_resolved_shapes, msospt_to_drawingml_preset, parse_escher_tree, EscherError,
    EscherLimits,
};
use docx4_docbin::fib::{FibError, WordFib};
use docx4_docbin::piece_table::{decode_clx_piece_table, prm0_isprm_to_sprm};
use docx4_docbin::sprm_extended::{
    decode_paragraph_borders_and_tabs, decode_section_ext, decode_table_row_props, parse_brc,
    parse_brc80, parse_shd, parse_shd80, parse_tdef_table_cells,
};
use docx4_docbin::word95_legacy::{
    parse_brc10, parse_tdef_table10_cells, parse_word95_dop_details, parse_word95_grpprl,
    resolve_word95_codepage,
};
use docx4_docbin::{open_doc_bytes, open_encrypted_doc_bytes, DocBinError};

#[test]
fn cfb_v3_roundtrip_mini_and_regular_streams_and_header_inspection() {
    let small = b"hello-mini-stream";
    let large = vec![0x5Au8; 10_000];
    let raw = build_cfb_v3_container(&[("Small", small), ("Large", &large)]);
    let hdr = CfbContainer::inspect_header(&raw, CfbLimits::default()).unwrap();
    assert_eq!(hdr.major_version, 3);
    assert_eq!(hdr.sector_size, 512);
    assert_eq!(hdr.mini_sector_size, 64);

    let cfb = CfbContainer::open(raw, CfbLimits::default()).unwrap();
    assert!(cfb.validate_directory_tree().unwrap() >= 3);
    assert_eq!(cfb.read_stream("small").unwrap(), small);
    assert_eq!(cfb.read_stream("LARGE").unwrap(), large);
    assert_eq!(cfb.read_stream_by_path(&["Small"]).unwrap(), small);
    assert!(matches!(
        cfb.read_stream("Missing"),
        Err(CfbError::StreamNotFound(_))
    ));
}

#[test]
fn cfb_fail_closed_on_truncated_magic_bad_shift_and_dir_bomb() {
    assert!(matches!(
        CfbContainer::open(b"not-ole2".to_vec(), CfbLimits::default()),
        Err(CfbError::InvalidMagic)
    ));
    let mut bad_shift = build_cfb_v3_container(&[("A", b"123")]);
    bad_shift[30..32].copy_from_slice(&15u16.to_le_bytes());
    assert!(matches!(
        CfbContainer::open(bad_shift, CfbLimits::default()),
        Err(CfbError::UnsupportedSectorShift(15))
    ));
    let raw = build_cfb_v3_container(&[("A", b"1"), ("B", b"2"), ("C", b"3")]);
    let tiny_dir = CfbLimits {
        max_directory_entries: 2,
        ..CfbLimits::default()
    };
    assert!(matches!(
        CfbContainer::open(raw, tiny_dir),
        Err(CfbError::DirectoryBomb { .. })
    ));
}

#[test]
fn crypto_md5_sha1_and_xor_obfuscation_roundtrip() {
    let md5 = md5_digest(b"abc");
    assert_eq!(
        md5,
        [
            0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1,
            0x7f, 0x72
        ]
    );
    let sha1 = sha1_digest(b"abc");
    assert_eq!(
        sha1,
        [
            0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78, 0x50,
            0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d
        ]
    );

    let (xor_key, verifier) = derive_word_xor_obfuscation_array("secret123");
    assert_ne!(verifier, 0);
    let mut payload = b"Legacy Word XOR payload!".to_vec();
    let orig = payload.clone();
    apply_word_xor_stream(&mut payload, 68, &xor_key);
    assert_ne!(payload, orig);
    apply_word_xor_stream(&mut payload, 68, &xor_key);
    assert_eq!(payload, orig);
}

#[test]
fn crypto_binary_rc4_verifier_and_cryptoapi_rc4_roundtrip() {
    let salt = [0x11u8; 16];
    let key5 = derive_office97_rc4_base_key("open-sesame", &salt);
    let plain_ver = [0x55u8; 16];
    let (enc_ver, enc_hash) = build_office97_rc4_verifier(&key5, &plain_ver);
    assert!(verify_office97_rc4_password(&key5, &enc_ver, &enc_hash));
    let wrong_key = derive_office97_rc4_base_key("wrong", &salt);
    assert!(!verify_office97_rc4_password(
        &wrong_key, &enc_ver, &enc_hash
    ));

    let mut data = vec![0x33u8; 1200];
    let orig = data.clone();
    apply_office97_rc4_stream(&mut data, 68, &key5);
    assert_ne!(data, orig);
    apply_office97_rc4_stream(&mut data, 68, &key5);
    assert_eq!(data, orig);

    let base_hash = derive_cryptoapi_rc4_base_hash("password", &salt);
    for key_bits in [40u32, 128u32] {
        let k0 = derive_cryptoapi_rc4_block_key(&base_hash, 0, key_bits);
        let mut rc4 = Rc4Cipher::new(&k0);
        let mut ev = [0x77u8; 16];
        let mut eh = sha1_digest(&ev).to_vec();
        rc4.apply_keystream(&mut ev);
        rc4.apply_keystream(&mut eh);
        assert!(verify_cryptoapi_rc4_password(
            &base_hash, key_bits, &ev, &eh
        ));
        let bad_hash = derive_cryptoapi_rc4_base_hash("nope", &salt);
        assert!(!verify_cryptoapi_rc4_password(
            &bad_hash, key_bits, &ev, &eh
        ));

        let mut buf = b"CryptoAPI 512-byte block stream test data!".repeat(20);
        let expected = buf.clone();
        apply_cryptoapi_rc4_stream(&mut buf, 68, &base_hash, key_bits);
        assert_ne!(buf, expected);
        apply_cryptoapi_rc4_stream(&mut buf, 68, &base_hash, key_bits);
        assert_eq!(buf, expected);
    }
}

#[test]
fn fib_word97_and_word95_ident_validation() {
    assert!(matches!(
        WordFib::parse(&[0u8; 32]),
        Err(FibError::TruncatedFib)
    ));
    let mut bad = vec![0u8; 128];
    bad[0..2].copy_from_slice(&0x1234u16.to_le_bytes());
    assert!(matches!(
        WordFib::parse(&bad),
        Err(FibError::UnsupportedIdent(0x1234))
    ));

    let mut w95 = vec![0u8; 0x200];
    w95[0..2].copy_from_slice(&0xA699u16.to_le_bytes());
    w95[2..4].copy_from_slice(&0x0068u16.to_le_bytes());
    w95[76..80].copy_from_slice(&42u32.to_le_bytes());
    let fib = WordFib::parse(&w95).unwrap();
    assert!(fib.is_word6_or_95());
    assert_eq!(fib.cp_counts.ccp_text, 42);
}

#[test]
fn piece_table_prm0_inline_and_prm1_prc_complex_fast_saved_pieces() {
    assert_eq!(prm0_isprm_to_sprm(0x46), Some(0x0835));
    let mut word_doc = vec![0u8; 256];
    word_doc[64..69].copy_from_slice(b"Hello");
    let mut pos = 128usize;
    for u in "한글".encode_utf16() {
        word_doc[pos..pos + 2].copy_from_slice(&u.to_le_bytes());
        pos += 2;
    }

    let mut clx = Vec::new();
    clx.push(0x01);
    clx.extend_from_slice(&3i16.to_le_bytes());
    clx.extend_from_slice(&0x0835u16.to_le_bytes());
    clx.push(1);

    clx.push(0x02);
    let plc_len: u32 = 3 * 4 + 2 * 8;
    clx.extend_from_slice(&plc_len.to_le_bytes());
    clx.extend_from_slice(&0u32.to_le_bytes());
    clx.extend_from_slice(&5u32.to_le_bytes());
    clx.extend_from_slice(&7u32.to_le_bytes());

    let fc_comp: u32 = 0x4000_0000 | (64 * 2);
    let prm0_italic: u16 = (0x47 << 1) | (1 << 8);
    clx.extend_from_slice(&0u16.to_le_bytes());
    clx.extend_from_slice(&fc_comp.to_le_bytes());
    clx.extend_from_slice(&prm0_italic.to_le_bytes());

    let prm1_idx0: u16 = 0x0001;
    clx.extend_from_slice(&0u16.to_le_bytes());
    clx.extend_from_slice(&128u32.to_le_bytes());
    clx.extend_from_slice(&prm1_idx0.to_le_bytes());

    let mut fake_wd = vec![0u8; 1024];
    fake_wd[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes());
    fake_wd[2..4].copy_from_slice(&0x00C1u16.to_le_bytes());
    let mut fib = WordFib::parse(&fake_wd).unwrap();
    fib.fc_lcb.clx.fc = 0;
    fib.fc_lcb.clx.lcb = clx.len() as u32;

    let decoded = decode_clx_piece_table(&word_doc, &clx, &fib, 1252).unwrap();
    let txt: String = decoded.chars.iter().collect();
    assert_eq!(txt, "Hello한글");
    assert_eq!(decoded.pieces.len(), 2);
    assert!(decoded.prm_grpprl_for_cp(1).is_some());
    assert_eq!(decoded.prm_grpprl_for_cp(6), Some(&[0x35, 0x08, 0x01][..]));
}

#[test]
fn sprm_extended_brc_shd_tabs_table_and_section_decoding() {
    let b80 = parse_brc80(&[8, 1, 6, 4]).unwrap();
    assert_eq!(b80.style, "single");
    assert_eq!(b80.width_eighth_pt, 8);
    assert_eq!(b80.color_hex.as_deref(), Some("FF0000"));
    assert!(b80.to_wml_xml("top").contains("w:color=\"FF0000\""));

    let b = parse_brc(&[0x12, 0x34, 0x56, 0x00, 12, 3, 2, 0]).unwrap();
    assert_eq!(b.style, "double");
    assert_eq!(b.color_hex.as_deref(), Some("123456"));

    let s80 = parse_shd80(&0x08C1u16.to_le_bytes()).unwrap();
    assert_eq!(s80.pattern, "pct5");
    let s10 = parse_shd(&[0x00, 0x00, 0x00, 0xFF, 0xEE, 0xEE, 0xEE, 0x00, 0x00, 0x00]).unwrap();
    assert_eq!(s10.bg_hex.as_deref(), Some("EEEEEE"));

    let mut tdef_op = vec![2u8];
    for edge in [0i16, 2000i16, 5000i16] {
        tdef_op.extend_from_slice(&edge.to_le_bytes());
    }
    let mut tc0 = [0u8; 20];
    tc0[0..2].copy_from_slice(&(0x0020u16 | (1 << 7)).to_le_bytes());
    let tc1 = [0u8; 20];
    tdef_op.extend_from_slice(&tc0);
    tdef_op.extend_from_slice(&tc1);

    let cells = parse_tdef_table_cells(&tdef_op);
    assert_eq!(cells.len(), 2);
    assert_eq!(cells[0].width_twip, 2000);
    assert_eq!(cells[1].width_twip, 3000);
    assert!(cells[0].v_merge_restart);
    assert_eq!(cells[0].v_align, "center");

    let mut row_grp = Vec::new();
    row_grp.extend_from_slice(&0x3404u16.to_le_bytes());
    row_grp.push(1);
    row_grp.extend_from_slice(&0x9407u16.to_le_bytes());
    row_grp.extend_from_slice(&(-400i16).to_le_bytes());
    row_grp.extend_from_slice(&0xD608u16.to_le_bytes());
    row_grp.extend_from_slice(&((tdef_op.len() + 1) as u16).to_le_bytes());
    row_grp.extend_from_slice(&tdef_op);
    let rprops = decode_table_row_props(&row_grp);
    assert!(rprops.is_header);
    assert!(rprops.row_height_exact);
    assert_eq!(rprops.row_height_twip, 400);
    assert_eq!(rprops.cells.len(), 2);

    let mut pap_grp = Vec::new();
    pap_grp.extend_from_slice(&0x6424u16.to_le_bytes());
    pap_grp.extend_from_slice(&[6, 1, 1, 2]);
    pap_grp.extend_from_slice(&0xC60Du16.to_le_bytes());
    pap_grp.push(5);
    pap_grp.push(0);
    pap_grp.push(1);
    pap_grp.extend_from_slice(&1440i16.to_le_bytes());
    pap_grp.push(2 | (1 << 3));
    let (pbox, tabs) = decode_paragraph_borders_and_tabs(&pap_grp);
    assert!(pbox.top.is_some());
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].pos_twip, 1440);
    assert_eq!(tabs[0].align, "right");
    assert_eq!(tabs[0].leader, "dot");

    let mut sep_grp = Vec::new();
    sep_grp.extend_from_slice(&0x3009u16.to_le_bytes());
    sep_grp.push(0);
    sep_grp.extend_from_slice(&0xB017u16.to_le_bytes());
    sep_grp.extend_from_slice(&900u16.to_le_bytes());
    let sext = decode_section_ext(&sep_grp);
    assert_eq!(sext.break_kind, "continuous");
    assert_eq!(sext.header_top_twip, 900);
}

#[test]
fn word_field_parser_hyperlink_switches_anchor_vs_safe_external_url() {
    assert!(is_safe_external_hyperlink_url("https://example.org/path"));
    assert!(is_safe_external_hyperlink_url("mailto:qa@example.org"));
    assert!(!is_safe_external_hyperlink_url("\\l"));
    assert!(!is_safe_external_hyperlink_url("javascript:alert(1)"));

    let internal = parse_word_field_instruction("HYPERLINK \\l \"Section_One\" \\o \"Jump\"");
    assert_eq!(internal.kind, DocFieldKind::Hyperlink);
    assert_eq!(internal.external_url, None);
    assert_eq!(internal.anchor_bookmark.as_deref(), Some("Section_One"));
    assert_eq!(internal.tooltip.as_deref(), Some("Jump"));

    let external =
        parse_word_field_instruction("HYPERLINK \"https://example.org/spec\" \\t \"_blank\"");
    assert_eq!(external.kind, DocFieldKind::Hyperlink);
    assert_eq!(
        external.external_url.as_deref(),
        Some("https://example.org/spec")
    );

    let pageref = parse_word_field_instruction("PAGEREF _Toc12345 \\h");
    assert_eq!(pageref.kind, DocFieldKind::PageRef);
    assert_eq!(pageref.primary_arg.as_deref(), Some("_Toc12345"));
}

#[test]
fn bookmarks_and_comment_owners_decoding() {
    let mut ts = Vec::new();
    let sttbf_fc = ts.len() as u32;
    ts.extend_from_slice(&0xFFFFu16.to_le_bytes());
    ts.extend_from_slice(&1u16.to_le_bytes());
    ts.extend_from_slice(&0u16.to_le_bytes());
    let bm_name: Vec<u16> = "Intro".encode_utf16().collect();
    ts.extend_from_slice(&(bm_name.len() as u16).to_le_bytes());
    for u in bm_name {
        ts.extend_from_slice(&u.to_le_bytes());
    }
    let sttbf_lcb = ts.len() as u32 - sttbf_fc;

    let bkf_fc = ts.len() as u32;
    ts.extend_from_slice(&10u32.to_le_bytes());
    ts.extend_from_slice(&50u32.to_le_bytes());
    ts.extend_from_slice(&0u16.to_le_bytes());
    ts.extend_from_slice(&0u16.to_le_bytes());
    let bkf_lcb = ts.len() as u32 - bkf_fc;

    let bkl_fc = ts.len() as u32;
    ts.extend_from_slice(&25u32.to_le_bytes());
    ts.extend_from_slice(&50u32.to_le_bytes());
    let bkl_lcb = ts.len() as u32 - bkl_fc;

    let owners_fc = ts.len() as u32;
    let owner: Vec<u16> = "Alice".encode_utf16().collect();
    ts.extend_from_slice(&(owner.len() as u16).to_le_bytes());
    for u in owner {
        ts.extend_from_slice(&u.to_le_bytes());
    }
    let owners_lcb = ts.len() as u32 - owners_fc;

    let and_ref_fc = ts.len() as u32;
    ts.extend_from_slice(&12u32.to_le_bytes());
    ts.extend_from_slice(&50u32.to_le_bytes());
    let mut atrd = [0u8; 30];
    atrd[0..2].copy_from_slice(&2u16.to_le_bytes());
    atrd[2..4].copy_from_slice(&(b'A' as u16).to_le_bytes());
    atrd[4..6].copy_from_slice(&(b'L' as u16).to_le_bytes());
    atrd[20..22].copy_from_slice(&0u16.to_le_bytes());
    ts.extend_from_slice(&atrd);
    let and_ref_lcb = ts.len() as u32 - and_ref_fc;

    let mut fake_wd = vec![0u8; 1024];
    fake_wd[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes());
    fake_wd[2..4].copy_from_slice(&0x00C1u16.to_le_bytes());
    let mut fib = WordFib::parse(&fake_wd).unwrap();
    fib.fc_lcb.sttbf_bkmk = docx4_docbin::fib::FcLcb {
        fc: sttbf_fc,
        lcb: sttbf_lcb,
    };
    fib.fc_lcb.plcfbkf = docx4_docbin::fib::FcLcb {
        fc: bkf_fc,
        lcb: bkf_lcb,
    };
    fib.fc_lcb.plcfbkl = docx4_docbin::fib::FcLcb {
        fc: bkl_fc,
        lcb: bkl_lcb,
    };
    fib.fc_lcb.grp_xst_atn_owners = docx4_docbin::fib::FcLcb {
        fc: owners_fc,
        lcb: owners_lcb,
    };
    fib.fc_lcb.plcfand_ref = docx4_docbin::fib::FcLcb {
        fc: and_ref_fc,
        lcb: and_ref_lcb,
    };

    let bms = parse_bookmarks(&ts, &fib, 1252);
    assert_eq!(bms.len(), 1);
    assert_eq!(bms[0].name, "Intro");
    assert_eq!((bms[0].cp_start, bms[0].cp_end), (10, 25));

    assert_eq!(parse_comment_owners(&ts, &fib), vec!["Alice"]);
    let comments = parse_comment_metadata(&ts, &fib);
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].author, "Alice");
    assert_eq!(comments[0].initials, "AL");
}

#[test]
fn escher_tree_fsp_fopt_colorref_and_drawingml_emission() {
    assert_eq!(msospt_to_drawingml_preset(3), "ellipse");
    assert_eq!(
        decode_officeart_colorref(0x00112233).as_deref(),
        Some("332211")
    );

    let mut fsp = Vec::new();
    fsp.extend_from_slice(&1025u32.to_le_bytes());
    fsp.extend_from_slice(&0x0A00u32.to_le_bytes());
    let flags = decode_escher_fsp(3, &fsp).unwrap();
    assert_eq!(flags.spid, 1025);
    assert!(flags.has_anchor);

    let alt_u16: Vec<u8> = "Chart\0"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let mut fopt = Vec::new();
    fopt.extend_from_slice(&0x0181u16.to_le_bytes());
    fopt.extend_from_slice(&0x00FF0000u32.to_le_bytes());
    fopt.extend_from_slice(&(0x8381u16).to_le_bytes());
    fopt.extend_from_slice(&(alt_u16.len() as u32).to_le_bytes());
    fopt.extend_from_slice(&alt_u16);
    let props = decode_escher_fopt(2, &fopt, EscherLimits::default());
    assert_eq!(props.len(), 2);

    let mut sp_body = Vec::new();
    let fsp_hdr: u16 = 2 | (3 << 4);
    sp_body.extend_from_slice(&fsp_hdr.to_le_bytes());
    sp_body.extend_from_slice(&0xF00Au16.to_le_bytes());
    sp_body.extend_from_slice(&(fsp.len() as u32).to_le_bytes());
    sp_body.extend_from_slice(&fsp);

    let fopt_hdr: u16 = 3 | (2 << 4);
    sp_body.extend_from_slice(&fopt_hdr.to_le_bytes());
    sp_body.extend_from_slice(&0xF00Bu16.to_le_bytes());
    sp_body.extend_from_slice(&(fopt.len() as u32).to_le_bytes());
    sp_body.extend_from_slice(&fopt);

    let mut sp_container = Vec::new();
    sp_container.extend_from_slice(&0x000Fu16.to_le_bytes());
    sp_container.extend_from_slice(&0xF004u16.to_le_bytes());
    sp_container.extend_from_slice(&(sp_body.len() as u32).to_le_bytes());
    sp_container.extend_from_slice(&sp_body);

    let tree = parse_escher_tree(&sp_container, EscherLimits::default()).unwrap();
    let shapes = extract_resolved_shapes(&tree, EscherLimits::default());
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0].preset_geom, "ellipse");
    assert_eq!(shapes[0].alt_text.as_deref(), Some("Chart"));
    assert_eq!(shapes[0].fill_color_hex.as_deref(), Some("0000FF"));

    let xml = emit_drawingml_for_shape(&shapes[0], 1, None, Some(2));
    assert!(xml.contains("prst=\"ellipse\""));
    assert!(xml.contains("descr=\"Chart\""));
    assert!(xml.contains("wrapSquare"));
}

#[test]
fn escher_fail_closed_max_depth_and_oob_record() {
    let bad_oob = [0x00, 0x00, 0x0A, 0xF0, 0xFF, 0x00, 0x00, 0x00];
    assert!(matches!(
        parse_escher_tree(&bad_oob, EscherLimits::default()),
        Err(EscherError::RecordOutOfBounds { .. })
    ));

    let mut nested = Vec::new();
    for _ in 0..8 {
        let len = nested.len() as u32;
        let mut wrap = Vec::with_capacity(8 + nested.len());
        wrap.extend_from_slice(&0x000Fu16.to_le_bytes());
        wrap.extend_from_slice(&0xF003u16.to_le_bytes());
        wrap.extend_from_slice(&len.to_le_bytes());
        wrap.extend_from_slice(&nested);
        nested = wrap;
    }
    let tight = EscherLimits {
        max_depth: 4,
        ..EscherLimits::default()
    };
    assert!(matches!(
        parse_escher_tree(&nested, tight),
        Err(EscherError::MaxDepthExceeded { .. })
    ));
}

#[test]
fn word95_legacy_sprm_brc10_tdeftable10_and_dop_decoding() {
    let grp = [85u8, 1, 86, 1, 99, 24, 0];
    let sprms = parse_word95_grpprl(&grp);
    assert_eq!(sprms.len(), 3);
    assert_eq!(sprms[0].opcode, 85);

    let b10 = parse_brc10(&((2u16 << 6) | (1u16 << 14)).to_le_bytes()).unwrap();
    assert_eq!(b10.style, "single");
    assert!(b10.shadow);

    let mut td10 = vec![1u8];
    td10.extend_from_slice(&0i16.to_le_bytes());
    td10.extend_from_slice(&2400i16.to_le_bytes());
    let mut tc10 = [0u8; 10];
    tc10[0..2].copy_from_slice(&1u16.to_le_bytes());
    td10.extend_from_slice(&tc10);
    let cells = parse_tdef_table10_cells(&td10);
    assert_eq!(cells.len(), 1);
    assert_eq!(cells[0].width_twip, 2400);
    assert!(cells[0].h_merge_first);

    let mut dop = vec![0u8; 84];
    dop[0..2].copy_from_slice(&0x0003u16.to_le_bytes());
    dop[10..12].copy_from_slice(&1440u16.to_le_bytes());
    dop[68..72].copy_from_slice(&350u32.to_le_bytes());
    let det = parse_word95_dop_details(&dop);
    assert!(det.facing_pages);
    assert_eq!(det.default_tab_twip, 1440);
    assert_eq!(det.word_count, 350);
    assert_eq!(resolve_word95_codepage(0x0412, false, true), 949);
}

#[test]
fn ole_filetime_iso8601_and_document_summary_parsing() {
    let iso = filetime_to_iso8601(0xD53E_8000, 0x019D_B1DE).unwrap();
    assert_eq!(iso, "1970-01-01T00:00:00Z");
    assert_eq!(filetime_to_iso8601(0, 0), None);
    let empty_summary = parse_document_summary_stream(&[]);
    assert_eq!(empty_summary.company, None);
}

#[test]
fn synthetic_doc_encrypted_and_unencrypted_converts_and_inspects_cleanly() {
    let table_rows = vec![vec!["ColA", "ColB"], vec!["Val1", "Val2"]];
    let plain_doc = synthesize_legacy_doc_bytes(
        &["First paragraph", "Second paragraph 한글"],
        Some(&table_rows),
        "Synth Title",
        "Synth Author",
        LegacyDocEncryption::None,
    );
    let parsed = open_doc_bytes(&plain_doc).unwrap();
    let txt = parsed.plain_text();
    assert!(txt.contains("First paragraph"));
    assert!(txt.contains("Second paragraph 한글"));
    assert!(txt.contains("Val2"));
    assert_eq!(parsed.summary.title.as_deref(), Some("Synth Title"));

    let stats = compute_doc_statistics(&parsed);
    assert!(stats.paragraph_count >= 2);
    assert_eq!(stats.table_count, 1);
    assert_eq!(stats.table_row_count, 2);
    let grids = extract_tables_as_grids(&parsed);
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0][1][1], "Val2");
    assert!(extract_document_outline(&parsed).is_empty());
    assert!(extract_hyperlinks_and_refs(&parsed).is_empty());

    let cfb = CfbContainer::open(plain_doc.clone(), CfbLimits::default()).unwrap();
    let ts_len = cfb.read_stream("1Table").unwrap().len();
    let report = validate_doc_binary_integrity(&cfb, &parsed.fib, ts_len);
    assert!(report.is_valid());

    let wdoc = parsed.to_word_document().unwrap();
    assert!(!wdoc.body.blocks.is_empty());

    let rc4_doc = synthesize_legacy_doc_bytes(
        &["Encrypted RC4 Content"],
        None,
        "Secret",
        "QA",
        LegacyDocEncryption::Office97Rc4 {
            password: "my-password",
            salt: [0x2Au8; 16],
        },
    );
    assert!(matches!(
        open_doc_bytes(&rc4_doc),
        Err(DocBinError::EncryptedPasswordRequired)
    ));
    assert!(matches!(
        open_encrypted_doc_bytes(&rc4_doc, "wrong-password"),
        Err(DocBinError::InvalidPasswordVerifier)
    ));
    let dec_rc4 = open_encrypted_doc_bytes(&rc4_doc, "my-password").unwrap();
    assert!(dec_rc4.plain_text().contains("Encrypted RC4 Content"));

    let xor_doc = synthesize_legacy_doc_bytes(
        &["Encrypted XOR Content"],
        None,
        "XorDoc",
        "QA",
        LegacyDocEncryption::XorObfuscation("xorpass"),
    );
    assert!(matches!(
        open_doc_bytes(&xor_doc),
        Err(DocBinError::EncryptedPasswordRequired)
    ));
    assert!(matches!(
        open_encrypted_doc_bytes(&xor_doc, "badpass"),
        Err(DocBinError::InvalidPasswordVerifier)
    ));
    let dec_xor = open_encrypted_doc_bytes(&xor_doc, "xorpass").unwrap();
    assert!(dec_xor.plain_text().contains("Encrypted XOR Content"));
}
