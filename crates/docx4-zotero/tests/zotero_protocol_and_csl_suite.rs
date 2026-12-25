// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_zotero::{
    decode_zotero_frame, decode_zotero_response, encode_zotero_frame, encode_zotero_response,
    ZoteroCommandKind, ZoteroWireFrame, ZoteroWireResponse, ZOTERO_PROTOCOL_VERSION,
};

#[test]
fn zotero_all_6_command_wire_names_roundtrip() {
    for cmd in ZoteroCommandKind::ALL_6 {
        let name = cmd.wire_name();
        assert_eq!(ZoteroCommandKind::from_wire_name(name), Some(cmd));
    }
    assert_eq!(ZoteroCommandKind::from_wire_name("unknownCommand"), None);
}

#[test]
fn zotero_frame_and_response_encode_decode_preserve_multiline_payloads() {
    let frame = ZoteroWireFrame {
        version: ZOTERO_PROTOCOL_VERSION,
        command: ZoteroCommandKind::AddEditCitation,
        doc_id: "doc-42".to_string(),
        csl_json: "{\"id\":\"smith2026\",\"title\":\"Line 1\\nLine 2\"}".to_string(),
        rich_text: "(Smith, 2026)\nFootnote".to_string(),
        prefs_xml: "<data data-version=\"3\" zotero-version=\"7.0\"/>".to_string(),
    };
    let wire = encode_zotero_frame(&frame);
    let decoded = decode_zotero_frame(&wire).expect("decode valid frame");
    assert_eq!(decoded, frame);

    let resp = ZoteroWireResponse {
        version: ZOTERO_PROTOCOL_VERSION,
        ok: true,
        status: "citation inserted".to_string(),
        field_count: 3,
        prefs_xml: frame.prefs_xml.clone(),
    };
    let rwire = encode_zotero_response(&resp);
    let rdec = decode_zotero_response(&rwire).expect("decode valid response");
    assert_eq!(rdec, resp);
}

#[test]
fn zotero_decoder_fails_closed_on_truncated_bad_version_and_oversized_frames() {
    assert!(decode_zotero_frame(&[0, 0, 0]).is_err());

    let mut wrong_ver = vec![0u8; 12];
    wrong_ver[0..4].copy_from_slice(&99u32.to_be_bytes());
    assert!(decode_zotero_frame(&wrong_ver).is_err());

    let mut huge_len = vec![0u8; 12];
    huge_len[0..4].copy_from_slice(&ZOTERO_PROTOCOL_VERSION.to_be_bytes());
    huge_len[4..8].copy_from_slice(&(64u32 * 1024 * 1024).to_be_bytes());
    assert!(decode_zotero_frame(&huge_len).is_err());

    assert!(decode_zotero_response(&[1, 2]).is_err());
}
