// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_mcp::{
    parse_json_str, ControlKeyAuth, DualRootConfinement, McpServer, MCP_RESOURCES_2, MCP_TOOLS_19,
};
use std::fs;

#[test]
fn mcp_19_tools_jsonrpc_confinement_and_control_key_security() {
    assert_eq!(MCP_TOOLS_19.len(), 19);
    assert_eq!(MCP_RESOURCES_2.len(), 2);

    let base = std::env::temp_dir().join("docx4_mcp_test_pr12");
    let _ = fs::remove_dir_all(&base);
    let read_dir = base.join("allowed_read");
    let write_dir = base.join("allowed_write");
    let outside_dir = base.join("outside_secret");
    fs::create_dir_all(&outside_dir).unwrap();
    fs::write(outside_dir.join("secret.txt"), b"top-secret").unwrap();

    let confinement = DualRootConfinement::new(Some(&read_dir), Some(&write_dir)).unwrap();
    let auth = ControlKeyAuth::from_secret("mcp-loopback-key-2026");
    let mut server = McpServer::new(confinement, Some(auth));

    let bad_json = server.handle_raw_line("{broken json").unwrap();
    assert!(bad_json.contains("-32700"));

    let unauth = server
        .handle_raw_line("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\",\"params\":{}}")
        .unwrap();
    assert!(unauth.contains("-32001"));

    let list_resp = server
        .handle_raw_line(
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{\"controlKey\":\"mcp-loopback-key-2026\"}}",
        )
        .unwrap();
    let parsed_list = parse_json_str(&list_resp).unwrap();
    let tools_arr = parsed_list
        .get("result")
        .unwrap()
        .get("tools")
        .unwrap()
        .as_arr()
        .unwrap();
    assert_eq!(tools_arr.len(), 19);

    let type_resp = server
        .handle_raw_line(
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"controlKey\":\"mcp-loopback-key-2026\",\"name\":\"type_text\",\"arguments\":{\"text\":\"MCP Headless Parity 2026\"}}}",
        )
        .unwrap();
    assert!(type_resp.contains("\"isError\":false"));

    let parity_resp = server
        .handle_raw_line(
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"controlKey\":\"mcp-loopback-key-2026\",\"name\":\"parity\",\"arguments\":{}}}",
        )
        .unwrap();
    assert!(parity_resp.contains("\"implemented_headless_features\":518"));

    let render_resp = server
        .handle_raw_line(
            "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"controlKey\":\"mcp-loopback-key-2026\",\"name\":\"render_page\",\"arguments\":{\"page\":1,\"dpi\":72}}}",
        )
        .unwrap();
    assert!(render_resp.contains("png_base64"));

    let save_ok = server
        .handle_raw_line(
            "{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"tools/call\",\"params\":{\"controlKey\":\"mcp-loopback-key-2026\",\"name\":\"save_document\",\"arguments\":{\"path\":\"out.docx\"}}}",
        )
        .unwrap();
    assert!(save_ok.contains("\"isError\":false"));
    assert!(write_dir.join("out.docx").exists());

    let escape_write = server
        .handle_raw_line(
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/call\",\"params\":{\"controlKey\":\"mcp-loopback-key-2026\",\"name\":\"save_document\",\"arguments\":{\"path\":\"../outside_secret/pwn.docx\"}}}",
        )
        .unwrap();
    assert!(escape_write.contains("\"isError\":true"));
    assert!(!outside_dir.join("pwn.docx").exists());

    #[cfg(unix)]
    {
        let sym = write_dir.join("escape_link.docx");
        let _ = std::os::unix::fs::symlink(outside_dir.join("secret.txt"), &sym);
        let sym_resp = server
            .handle_raw_line(
                "{\"jsonrpc\":\"2.0\",\"id\":8,\"method\":\"tools/call\",\"params\":{\"controlKey\":\"mcp-loopback-key-2026\",\"name\":\"save_document\",\"arguments\":{\"path\":\"escape_link.docx\"}}}",
            )
            .unwrap();
        assert!(sym_resp.contains("\"isError\":true"));
        assert_eq!(
            fs::read(outside_dir.join("secret.txt")).unwrap(),
            b"top-secret"
        );
    }

    let res_doc = server
        .handle_raw_line(
            "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"resources/read\",\"params\":{\"controlKey\":\"mcp-loopback-key-2026\",\"uri\":\"docx4://document\"}}",
        )
        .unwrap();
    assert!(res_doc.contains("MCP Headless Parity 2026"));
}
