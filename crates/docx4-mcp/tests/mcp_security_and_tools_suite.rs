// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fs;
use std::io::Cursor;

use docx4_mcp::{
    parse_json_str, ControlKeyAuth, DualRootConfinement, JsonVal, McpServer, MAX_BATCH_MESSAGES,
    MAX_REQUEST_LINE, MCP_RESOURCES_2, MCP_TOOLS_19,
};

fn make_temp_server(tag: &str, key: Option<&str>) -> (McpServer, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("docx4_mcp_test_{}", tag));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let conf = DualRootConfinement::new(Some(&root), Some(&root)).unwrap();
    let auth = key.map(ControlKeyAuth::from_secret);
    (McpServer::new(conf, auth), root)
}

#[test]
fn mcp_rejects_oversized_line_malformed_json_and_empty_batch() {
    let (mut srv, root) = make_temp_server("limits", None);

    assert!(srv.handle_raw_line("   ").is_none());

    let giant = "a".repeat(MAX_REQUEST_LINE + 16);
    let resp_giant = srv.handle_raw_line(&giant).expect("oversized error");
    assert!(resp_giant.contains("-32600"));

    let resp_bad = srv.handle_raw_line("{not valid json").expect("parse error");
    assert!(resp_bad.contains("-32700"));

    let resp_empty_batch = srv.handle_raw_line("[]").expect("empty batch error");
    assert!(resp_empty_batch.contains("-32600"));

    let mut huge_batch = String::from("[");
    for i in 0..=MAX_BATCH_MESSAGES {
        if i > 0 {
            huge_batch.push(',');
        }
        huge_batch.push_str("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}");
    }
    huge_batch.push(']');
    let resp_huge = srv.handle_raw_line(&huge_batch).expect("batch cap error");
    assert!(resp_huge.contains("-32600"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn mcp_lists_all_19_tools_and_2_resources() {
    let (mut srv, root) = make_temp_server("catalog", None);
    let list_req = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let list_resp = srv.handle_raw_line(list_req).expect("tools/list");
    for tool in MCP_TOOLS_19 {
        assert!(list_resp.contains(tool), "missing MCP tool {}", tool);
    }

    let res_req = r#"{"jsonrpc":"2.0","id":2,"method":"resources/list","params":{}}"#;
    let res_resp = srv.handle_raw_line(res_req).expect("resources/list");
    for uri in MCP_RESOURCES_2 {
        assert!(res_resp.contains(uri), "missing MCP resource {}", uri);
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn mcp_stdio_handles_document_lifecycle_and_path_confinement() {
    let (mut srv, root) = make_temp_server("lifecycle", None);
    let save_path = root.join("created.docx");
    let escape_path = root.join("../escaped_secret.docx");

    let save_req = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{{\"name\":\"save_document\",\"arguments\":{{\"path\":\"{}\"}}}}}}",
        save_path.display()
    );
    let escape_req = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{{\"name\":\"save_document\",\"arguments\":{{\"path\":\"{}\"}}}}}}",
        escape_path.display()
    );
    let batch = format!(
        "{}\n{}\n{}\n{}\n{}\n",
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"new_document","arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"type_text","arguments":{"text":"Hello MCP Engine"}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_text","arguments":{}}}"#,
        save_req,
        escape_req,
    );

    let mut out = Vec::new();
    let count = srv
        .serve_stdio(Cursor::new(batch.as_bytes()), &mut out)
        .unwrap();
    assert_eq!(count, 5);
    let out_str = String::from_utf8(out).unwrap();
    assert!(out_str.contains("Hello MCP Engine"));
    assert!(save_path.is_file(), "confined save_document should succeed");
    assert!(
        !escape_path.exists(),
        "escaped path outside write root must never be written"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn mcp_json_codec_roundtrips_nested_objects_arrays_and_escapes() {
    let raw = r#"{"ok":true,"count":42,"msg":"line1\n\"quoted\"","arr":[1,null,false]}"#;
    let val = parse_json_str(raw).expect("parse nested json");
    assert_eq!(val.get("ok").and_then(JsonVal::as_bool), Some(true));
    assert_eq!(
        val.get("msg").and_then(JsonVal::as_str),
        Some("line1\n\"quoted\"")
    );
    let re = parse_json_str(&val.to_json_string()).expect("reparse json");
    assert_eq!(
        re.get("msg").and_then(JsonVal::as_str),
        Some("line1\n\"quoted\"")
    );
}
