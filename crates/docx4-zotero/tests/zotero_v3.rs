// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_engine::EngineWorkspace;
use docx4_zotero::{
    count_zotero_fields, decode_zotero_response, encode_zotero_frame, handle_zotero_rw,
    is_strict_loopback, send_zotero_client_frame, serve_zotero_once_on_listener, ZoteroCommandKind,
    ZoteroIntegrationBridge, ZoteroWireFrame, ZoteroWireResponse, ZOTERO_PROTOCOL_VERSION,
};
use std::collections::BTreeMap;
use std::io::{Cursor, ErrorKind};
use std::net::TcpListener;
use std::thread;

fn build_6_command_sequence(long_prefs: &str) -> [ZoteroWireFrame; 6] {
    [
        ZoteroWireFrame {
            version: ZOTERO_PROTOCOL_VERSION,
            command: ZoteroCommandKind::SetDocPrefs,
            doc_id: String::new(),
            csl_json: String::new(),
            rich_text: String::new(),
            prefs_xml: long_prefs.to_string(),
        },
        ZoteroWireFrame {
            version: ZOTERO_PROTOCOL_VERSION,
            command: ZoteroCommandKind::AddEditCitation,
            doc_id: String::new(),
            csl_json: "{\"citationID\":\"c1\"}".to_string(),
            rich_text: "(<i>Kim et al.</i>, 2026)".to_string(),
            prefs_xml: String::new(),
        },
        ZoteroWireFrame {
            version: ZOTERO_PROTOCOL_VERSION,
            command: ZoteroCommandKind::AddEditBibliography,
            doc_id: String::new(),
            csl_json: "{}".to_string(),
            rich_text: "Kim, M. (2026). <i>Docx4</i>.".to_string(),
            prefs_xml: String::new(),
        },
        ZoteroWireFrame {
            version: ZOTERO_PROTOCOL_VERSION,
            command: ZoteroCommandKind::AddNote,
            doc_id: String::new(),
            csl_json: "{\"noteID\":\"n1\"}".to_string(),
            rich_text: "<b>Archival note</b>".to_string(),
            prefs_xml: String::new(),
        },
        ZoteroWireFrame {
            version: ZOTERO_PROTOCOL_VERSION,
            command: ZoteroCommandKind::Refresh,
            doc_id: String::new(),
            csl_json: String::new(),
            rich_text: "(Kim et al., 2026)".to_string(),
            prefs_xml: String::new(),
        },
        ZoteroWireFrame {
            version: ZOTERO_PROTOCOL_VERSION,
            command: ZoteroCommandKind::RemoveCodes,
            doc_id: String::new(),
            csl_json: String::new(),
            rich_text: String::new(),
            prefs_xml: String::new(),
        },
    ]
}

fn assert_6_responses(resps: &[ZoteroWireResponse], long_prefs: &str) {
    assert_eq!(resps.len(), 6);
    assert!(resps[0].ok);
    assert_eq!(resps[0].prefs_xml, long_prefs);
    assert_eq!(resps[1].field_count, 1);
    assert_eq!(resps[2].field_count, 2);
    assert_eq!(resps[3].field_count, 3);
    assert_eq!(resps[4].field_count, 3);
    assert_eq!(resps[5].field_count, 0);
}

#[test]
fn zotero_wire_v3_all_6_commands_tcp_loopback_and_atomic_undo() {
    assert!(is_strict_loopback("127.0.0.1".parse().unwrap()));
    assert!(!is_strict_loopback("192.168.1.10".parse().unwrap()));
    let long_prefs =
        "<data style=\"apa\" locale=\"ko-KR\">".to_string() + &"x".repeat(600) + "</data>";
    let frames = build_6_command_sequence(&long_prefs);

    match TcpListener::bind("127.0.0.1:0") {
        Ok(listener) => {
            let addr = listener.local_addr().unwrap().to_string();
            let server_handle = thread::spawn(move || {
                let mut ws = EngineWorkspace::new();
                let mut bridge = ZoteroIntegrationBridge::new();
                for _ in 0..6 {
                    serve_zotero_once_on_listener(&listener, &mut bridge, &mut ws).unwrap();
                }
                assert_eq!(count_zotero_fields(&ws.active_tab().session.doc), 0);
                assert!(ws.active_tab().plain_text().contains("Kim et al., 2026"));
                ws.execute_command("edit.undo", &BTreeMap::new()).unwrap();
                assert_eq!(count_zotero_fields(&ws.active_tab().session.doc), 3);
            });
            let mut resps = Vec::with_capacity(6);
            for frame in &frames {
                resps.push(send_zotero_client_frame(&addr, frame).unwrap());
            }
            assert_6_responses(&resps, &long_prefs);
            server_handle.join().unwrap();
        }
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            let mut ws = EngineWorkspace::new();
            let mut bridge = ZoteroIntegrationBridge::new();
            let mut resps = Vec::with_capacity(6);
            for frame in &frames {
                let wire = encode_zotero_frame(frame);
                let mut reader = Cursor::new(wire);
                let mut writer = Vec::new();
                handle_zotero_rw(&mut reader, &mut writer, &mut bridge, &mut ws).unwrap();
                resps.push(decode_zotero_response(&writer).unwrap());
            }
            assert_6_responses(&resps, &long_prefs);
            assert_eq!(count_zotero_fields(&ws.active_tab().session.doc), 0);
            assert!(ws.active_tab().plain_text().contains("Kim et al., 2026"));
            ws.execute_command("edit.undo", &BTreeMap::new()).unwrap();
            assert_eq!(count_zotero_fields(&ws.active_tab().session.doc), 3);
        }
        Err(e) => panic!("bind loopback: {:?}", e),
    }
}
