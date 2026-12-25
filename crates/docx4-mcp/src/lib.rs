// SPDX-License-Identifier: MIT OR Apache-2.0
//! Model Context Protocol (MCP) JSON-RPC server with dual-root filesystem confinement
//! and control-key authentication for driving `docx4` document sessions.

#![forbid(unsafe_code)]

pub mod json_codec;
pub mod security;
pub mod tool_schemas_inspector;

/// Typed error returned by the MCP JSON-RPC server and dual-root confinement layer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum McpError {
    Server(String),
}

impl McpError {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Server(s) => s.as_str(),
        }
    }

    pub fn contains(&self, pat: &str) -> bool {
        self.as_str().contains(pat)
    }
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::error::Error for McpError {}

impl From<McpError> for String {
    fn from(e: McpError) -> Self {
        e.to_string()
    }
}

impl From<String> for McpError {
    fn from(s: String) -> Self {
        Self::Server(s)
    }
}

impl From<&str> for McpError {
    fn from(s: &str) -> Self {
        Self::Server(s.to_string())
    }
}

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use docx4_crypto::b64_encode;
use docx4_engine::{compute_parity_summary, CmdVal, EngineWorkspace, COMMAND_SPECS_688};
use docx4_formats::DocumentFormat;
use docx4_layout::{LayoutEngine, PageHitIndex, TrueTypeFontRegistry};
use docx4_pdf::{export_pages_to_pdf, PdfExportOptions};
use docx4_render::render_page_parallel_tiles;
use docx4_validate::validate_docx_bytes;

pub use json_codec::{parse_json_str, JsonVal};
pub use security::{ControlKeyAuth, DualRootConfinement};

pub const MAX_REQUEST_LINE: usize = 1024 * 1024;
pub const MAX_BATCH_MESSAGES: usize = 1000;

pub const MCP_TOOLS_19: [&str; 19] = [
    "list_commands",
    "execute",
    "insert_table",
    "batch",
    "new_document",
    "open_document",
    "list_documents",
    "save_document",
    "type_text",
    "select_text",
    "get_text",
    "inspect_document",
    "parity",
    "render_page",
    "screenshot",
    "click",
    "key",
    "ui_inspect",
    "agent_folders",
];

pub const MCP_RESOURCES_2: [&str; 2] = ["docx4://document", "docx4://commands"];

pub struct McpServer {
    pub workspace: EngineWorkspace,
    pub confinement: DualRootConfinement,
    pub control_key: Option<ControlKeyAuth>,
    fonts: TrueTypeFontRegistry,
}

impl McpServer {
    pub fn new(confinement: DualRootConfinement, control_key: Option<ControlKeyAuth>) -> Self {
        Self {
            workspace: EngineWorkspace::new(),
            confinement,
            control_key,
            fonts: TrueTypeFontRegistry::load_system_word_compatible_defaults(),
        }
    }

    pub fn handle_raw_line(&mut self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        if line.len() > MAX_REQUEST_LINE {
            return Some(jsonrpc_error(
                JsonVal::Null,
                -32600,
                "Request exceeds 1 MiB MAX_REQUEST_LINE",
            ));
        }
        let parsed = match parse_json_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                return Some(jsonrpc_error(
                    JsonVal::Null,
                    -32700,
                    &format!("Parse error: {}", e),
                ));
            }
        };

        match parsed {
            JsonVal::Arr(batch) => {
                if batch.is_empty() {
                    return Some(jsonrpc_error(JsonVal::Null, -32600, "Empty JSON-RPC batch"));
                }
                if batch.len() > MAX_BATCH_MESSAGES {
                    return Some(jsonrpc_error(
                        JsonVal::Null,
                        -32600,
                        "JSON-RPC batch exceeds 1000 message cap",
                    ));
                }
                let mut responses = Vec::new();
                for msg in batch {
                    if let Some(r) = self.dispatch_single_rpc(msg) {
                        responses.push(r);
                    }
                }
                if responses.is_empty() {
                    None
                } else {
                    Some(JsonVal::Arr(responses).to_json_string())
                }
            }
            single => self.dispatch_single_rpc(single).map(|v| v.to_json_string()),
        }
    }

    pub fn serve_stdio<R: BufRead, W: Write>(
        &mut self,
        reader: R,
        writer: W,
    ) -> Result<usize, crate::McpError> {
        self.serve_stdio_inner(reader, writer)
            .map_err(crate::McpError::from)
    }

    fn serve_stdio_inner<R: BufRead, W: Write>(
        &mut self,
        reader: R,
        mut writer: W,
    ) -> Result<usize, String> {
        let mut processed = 0usize;
        for line_res in reader.lines() {
            let line = match line_res {
                Ok(l) => l,
                Err(_) => {
                    let err = jsonrpc_error(JsonVal::Null, -32700, "Malformed UTF-8 input line");
                    writeln!(writer, "{}", err).map_err(|e| e.to_string())?;
                    writer.flush().map_err(|e| e.to_string())?;
                    continue;
                }
            };
            if let Some(resp) = self.handle_raw_line(&line) {
                writeln!(writer, "{}", resp).map_err(|e| e.to_string())?;
                writer.flush().map_err(|e| e.to_string())?;
                processed += 1;
            }
        }
        Ok(processed)
    }

    pub fn serve_tcp_once(&mut self, listener: &TcpListener) -> Result<(), crate::McpError> {
        self.serve_tcp_once_inner(listener)
            .map_err(crate::McpError::from)
    }

    fn serve_tcp_once_inner(&mut self, listener: &TcpListener) -> Result<(), String> {
        let (stream, peer) = listener.accept().map_err(|e| e.to_string())?;
        if !peer.ip().is_loopback() {
            return Err(format!("Rejected non-loopback MCP client {}", peer));
        }
        let mut writer = stream.try_clone().map_err(|e| e.to_string())?;
        let reader = BufReader::new(stream);
        let _ = self.serve_stdio(reader, &mut writer)?;
        Ok(())
    }

    fn dispatch_single_rpc(&mut self, msg: JsonVal) -> Option<JsonVal> {
        let id = msg.get("id").cloned();
        let method = match msg.get("method").and_then(JsonVal::as_str) {
            Some(m) => m.to_string(),
            None => {
                return Some(jsonrpc_error_val(
                    id.unwrap_or(JsonVal::Null),
                    -32600,
                    "Missing JSON-RPC method",
                ));
            }
        };
        let params = msg.get("params").cloned().unwrap_or_else(JsonVal::obj);

        if let Some(auth) = &self.control_key {
            let supplied = params
                .get("controlKey")
                .or_else(|| params.get("control_key"))
                .and_then(JsonVal::as_str)
                .unwrap_or("");
            if !auth.verify_token(supplied) {
                return Some(jsonrpc_error_val(
                    id.unwrap_or(JsonVal::Null),
                    -32001,
                    "Invalid or missing loopback control-key",
                ));
            }
        }

        if method.starts_with("notifications/") || id.is_none() {
            return None;
        }
        let req_id = id.unwrap_or(JsonVal::Null);

        let result = match method.as_str() {
            "initialize" => {
                let mut res = JsonVal::obj();
                res.insert("protocolVersion", JsonVal::Str("2025-06-18".to_string()));
                let mut caps = JsonVal::obj();
                caps.insert("tools", JsonVal::obj());
                caps.insert("resources", JsonVal::obj());
                res.insert("capabilities", caps);
                let mut info = JsonVal::obj();
                info.insert("name", JsonVal::Str("docx4-mcp".to_string()));
                info.insert("version", JsonVal::Str("0.6.0".to_string()));
                res.insert("serverInfo", info);
                Ok(res)
            }
            "tools/list" => {
                let mut tools = Vec::with_capacity(MCP_TOOLS_19.len());
                for &tname in &MCP_TOOLS_19 {
                    let mut t = JsonVal::obj();
                    t.insert("name", JsonVal::Str(tname.to_string()));
                    t.insert(
                        "description",
                        JsonVal::Str(format!("docx4 headless tool {}", tname)),
                    );
                    let mut schema = JsonVal::obj();
                    schema.insert("type", JsonVal::Str("object".to_string()));
                    t.insert("inputSchema", schema);
                    tools.push(t);
                }
                let mut res = JsonVal::obj();
                res.insert("tools", JsonVal::Arr(tools));
                Ok(res)
            }
            "resources/list" => {
                let mut resources = Vec::new();
                for &uri in &MCP_RESOURCES_2 {
                    let mut r = JsonVal::obj();
                    r.insert("uri", JsonVal::Str(uri.to_string()));
                    r.insert("name", JsonVal::Str(uri.to_string()));
                    r.insert("mimeType", JsonVal::Str("application/json".to_string()));
                    resources.push(r);
                }
                let mut res = JsonVal::obj();
                res.insert("resources", JsonVal::Arr(resources));
                Ok(res)
            }
            "resources/read" => {
                let uri = params.get("uri").and_then(JsonVal::as_str).unwrap_or("");
                self.read_resource(uri)
            }
            "tools/call" => {
                let name = params.get("name").and_then(JsonVal::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(JsonVal::obj);
                match self.call_tool_19(name, &args) {
                    Ok(payload) => {
                        let mut item = JsonVal::obj();
                        item.insert("type", JsonVal::Str("text".to_string()));
                        item.insert("text", JsonVal::Str(payload.to_json_string()));
                        let mut wrap = JsonVal::obj();
                        wrap.insert("content", JsonVal::Arr(vec![item]));
                        wrap.insert("structuredContent", payload);
                        wrap.insert("isError", JsonVal::Bool(false));
                        Ok(wrap)
                    }
                    Err(err_msg) => {
                        let mut item = JsonVal::obj();
                        item.insert("type", JsonVal::Str("text".to_string()));
                        item.insert("text", JsonVal::Str(err_msg.to_string()));
                        let mut wrap = JsonVal::obj();
                        wrap.insert("content", JsonVal::Arr(vec![item]));
                        wrap.insert("isError", JsonVal::Bool(true));
                        Ok(wrap)
                    }
                }
            }
            _ => Err((-32601, format!("Method not found: {}", method))),
        };

        match result {
            Ok(val) => {
                let mut ok = JsonVal::obj();
                ok.insert("jsonrpc", JsonVal::Str("2.0".to_string()));
                ok.insert("id", req_id);
                ok.insert("result", val);
                Some(ok)
            }
            Err((code, msg)) => Some(jsonrpc_error_val(req_id, code, &msg)),
        }
    }

    fn read_resource(&self, uri: &str) -> Result<JsonVal, (i64, String)> {
        match uri {
            "docx4://document" => {
                let tab = self.workspace.active_tab();
                let mut doc_info = JsonVal::obj();
                doc_info.insert("doc_id", JsonVal::Str(tab.doc_id.clone()));
                doc_info.insert("title", JsonVal::Str(tab.title.clone()));
                doc_info.insert(
                    "blocks",
                    JsonVal::Int(tab.session.doc.body.blocks.len() as i64),
                );
                doc_info.insert("text", JsonVal::Str(tab.plain_text()));
                let mut entry = JsonVal::obj();
                entry.insert("uri", JsonVal::Str(uri.to_string()));
                entry.insert("mimeType", JsonVal::Str("application/json".to_string()));
                entry.insert("text", JsonVal::Str(doc_info.to_json_string()));
                let mut res = JsonVal::obj();
                res.insert("contents", JsonVal::Arr(vec![entry]));
                Ok(res)
            }
            "docx4://commands" => {
                let arr: Vec<JsonVal> = COMMAND_SPECS_688
                    .iter()
                    .map(|c| JsonVal::Str(c.id.to_string()))
                    .collect();
                let mut entry = JsonVal::obj();
                entry.insert("uri", JsonVal::Str(uri.to_string()));
                entry.insert("mimeType", JsonVal::Str("application/json".to_string()));
                entry.insert("text", JsonVal::Str(JsonVal::Arr(arr).to_json_string()));
                let mut res = JsonVal::obj();
                res.insert("contents", JsonVal::Arr(vec![entry]));
                Ok(res)
            }
            _ => Err((-32602, format!("Unknown MCP resource '{}'", uri))),
        }
    }

    pub fn call_tool_19(
        &mut self,
        tool_name: &str,
        args: &JsonVal,
    ) -> Result<JsonVal, crate::McpError> {
        self.call_tool_19_inner(tool_name, args)
            .map_err(crate::McpError::from)
    }

    fn call_tool_19_inner(&mut self, tool_name: &str, args: &JsonVal) -> Result<JsonVal, String> {
        match tool_name {
            "list_commands" => {
                let prefix_filter = args.get("prefix").and_then(JsonVal::as_str);
                let mut cmds = Vec::new();
                for spec in &COMMAND_SPECS_688 {
                    if let Some(pf) = prefix_filter {
                        if spec.prefix != pf {
                            continue;
                        }
                    }
                    let mut o = JsonVal::obj();
                    o.insert("id", JsonVal::Str(spec.id.to_string()));
                    o.insert("prefix", JsonVal::Str(spec.prefix.to_string()));
                    o.insert("tab", JsonVal::Str(spec.ribbon_tab.to_string()));
                    o.insert("mutates", JsonVal::Bool(spec.mutates_document));
                    cmds.push(o);
                }
                let mut out = JsonVal::obj();
                out.insert("count", JsonVal::Int(cmds.len() as i64));
                out.insert("commands", JsonVal::Arr(cmds));
                Ok(out)
            }
            "execute" => {
                let cmd_id = args
                    .get("command")
                    .or_else(|| args.get("id"))
                    .and_then(JsonVal::as_str)
                    .ok_or_else(|| "execute requires 'command'".to_string())?;
                let cmd_args = extract_cmd_args(args.get("args").unwrap_or(args));
                let res = self
                    .workspace
                    .execute_command(cmd_id, &cmd_args)
                    .map_err(|e| e.to_string())?;
                Ok(cmd_result_to_json(&res))
            }
            "insert_table" => {
                let mut cargs = BTreeMap::new();
                cargs.insert(
                    "rows".to_string(),
                    CmdVal::Int(args.get("rows").and_then(JsonVal::as_i64).unwrap_or(2)),
                );
                cargs.insert(
                    "cols".to_string(),
                    CmdVal::Int(args.get("cols").and_then(JsonVal::as_i64).unwrap_or(2)),
                );
                let res = self
                    .workspace
                    .execute_command("table.insert", &cargs)
                    .map_err(|e| e.to_string())?;
                Ok(cmd_result_to_json(&res))
            }
            "batch" => {
                let steps = args
                    .get("commands")
                    .and_then(JsonVal::as_arr)
                    .ok_or_else(|| "batch requires 'commands' array".to_string())?;
                if steps.len() > MAX_BATCH_MESSAGES {
                    return Err("batch commands exceed 1000 cap".to_string());
                }
                let mut calls = Vec::with_capacity(steps.len());
                for step in steps {
                    let cid = step
                        .get("command")
                        .or_else(|| step.get("id"))
                        .and_then(JsonVal::as_str)
                        .ok_or_else(|| "batch item missing 'command'".to_string())?;
                    let cargs = extract_cmd_args(step.get("args").unwrap_or(step));
                    calls.push((cid.to_string(), cargs));
                }
                let results = self.workspace.execute_batch(&calls)?;
                let mut out = JsonVal::obj();
                out.insert("executed", JsonVal::Int(results.len() as i64));
                out.insert(
                    "results",
                    JsonVal::Arr(results.iter().map(cmd_result_to_json).collect()),
                );
                Ok(out)
            }
            "new_document" => {
                let ttl = args.get("title").and_then(JsonVal::as_str);
                let id = self.workspace.create_new_tab(ttl)?;
                let mut out = JsonVal::obj();
                out.insert("doc_id", JsonVal::Str(id));
                Ok(out)
            }
            "open_document" => {
                let path_str = args
                    .get("path")
                    .and_then(JsonVal::as_str)
                    .ok_or_else(|| "open_document requires 'path'".to_string())?;
                let pw = args.get("password").and_then(JsonVal::as_str);
                let safe_path = self.confinement.resolve_read_path(path_str)?;
                let bytes = fs::read(&safe_path).map_err(|e| format!("read error: {}", e))?;
                let fmt = DocumentFormat::from_extension(path_str);
                let title = safe_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Document");
                let id = self
                    .workspace
                    .open_bytes_in_new_tab(title, &bytes, fmt, pw)?;
                self.workspace.active_tab_mut().path =
                    Some(safe_path.to_string_lossy().into_owned());
                let mut out = JsonVal::obj();
                out.insert("doc_id", JsonVal::Str(id));
                out.insert(
                    "blocks",
                    JsonVal::Int(self.workspace.active_tab().session.doc.body.blocks.len() as i64),
                );
                Ok(out)
            }
            "list_documents" => {
                let active_id = self.workspace.active_tab().doc_id.clone();
                let mut arr = Vec::new();
                for tab in &self.workspace.tabs {
                    let mut o = JsonVal::obj();
                    o.insert("doc_id", JsonVal::Str(tab.doc_id.clone()));
                    o.insert("title", JsonVal::Str(tab.title.clone()));
                    o.insert("active", JsonVal::Bool(tab.doc_id == active_id));
                    arr.push(o);
                }
                let mut out = JsonVal::obj();
                out.insert("documents", JsonVal::Arr(arr));
                Ok(out)
            }
            "save_document" => {
                let path_str = args
                    .get("path")
                    .and_then(JsonVal::as_str)
                    .ok_or_else(|| "save_document requires 'path'".to_string())?;
                let pw = args.get("password").and_then(JsonVal::as_str);
                let lower = path_str.to_ascii_lowercase();
                let out_bytes = if lower.ends_with(".pdf") {
                    let mut layout = LayoutEngine::default();
                    let tab = self.workspace.active_tab();
                    let pages =
                        layout.layout_document(&tab.session.doc, &tab.session.styles, &self.fonts);
                    export_pages_to_pdf(&pages, &self.fonts, &PdfExportOptions::default())?
                } else {
                    let fmt =
                        DocumentFormat::from_extension(path_str).unwrap_or(DocumentFormat::Docx);
                    self.workspace.active_tab_mut().sync_and_export(fmt, pw)?
                };
                let saved = self.confinement.atomic_write_bytes(path_str, &out_bytes)?;
                let mut out = JsonVal::obj();
                out.insert("path", JsonVal::Str(saved.to_string_lossy().into_owned()));
                out.insert("bytes", JsonVal::Int(out_bytes.len() as i64));
                Ok(out)
            }
            "type_text" => {
                let txt = args.get("text").and_then(JsonVal::as_str).unwrap_or("");
                let mut cargs = BTreeMap::new();
                cargs.insert("text".to_string(), CmdVal::Str(txt.to_string()));
                let res = self
                    .workspace
                    .execute_command("text.insert", &cargs)
                    .map_err(|e| e.to_string())?;
                Ok(cmd_result_to_json(&res))
            }
            "select_text" => {
                let cmd = if args.get("all").and_then(JsonVal::as_bool) == Some(true) {
                    "select.all"
                } else {
                    "select.paragraph"
                };
                let cargs = extract_cmd_args(args);
                let res = self
                    .workspace
                    .execute_command(cmd, &cargs)
                    .map_err(|e| e.to_string())?;
                Ok(cmd_result_to_json(&res))
            }
            "get_text" => {
                let mut out = JsonVal::obj();
                out.insert(
                    "text",
                    JsonVal::Str(self.workspace.active_tab().plain_text()),
                );
                Ok(out)
            }
            "inspect_document" => {
                let docx = self
                    .workspace
                    .active_tab_mut()
                    .sync_and_export(DocumentFormat::Docx, None)?;
                let vrep = validate_docx_bytes(&docx);
                let tab = self.workspace.active_tab();
                let mut layout = LayoutEngine::default();
                let pages =
                    layout.layout_document(&tab.session.doc, &tab.session.styles, &self.fonts);
                let mut out = JsonVal::obj();
                out.insert("doc_id", JsonVal::Str(tab.doc_id.clone()));
                out.insert(
                    "blocks",
                    JsonVal::Int(tab.session.doc.body.blocks.len() as i64),
                );
                out.insert("pages", JsonVal::Int(pages.len() as i64));
                out.insert(
                    "validation_findings",
                    JsonVal::Int(vrep.findings.len() as i64),
                );
                out.insert(
                    "editable_clean",
                    JsonVal::Bool(vrep.is_word_editable_clean()),
                );
                Ok(out)
            }
            "parity" => {
                let sum = compute_parity_summary();
                let mut out = JsonVal::obj();
                out.insert(
                    "total_catalog_features",
                    JsonVal::Int(sum.total_catalog_features as i64),
                );
                out.insert(
                    "applicable_headless_features",
                    JsonVal::Int(sum.applicable_headless_features as i64),
                );
                out.insert(
                    "implemented_headless_features",
                    JsonVal::Int(sum.implemented_headless_features as i64),
                );
                out.insert(
                    "not_applicable_os_window",
                    JsonVal::Int(sum.not_applicable_os_window as i64),
                );
                out.insert(
                    "headless_coverage_percent",
                    JsonVal::Num(sum.headless_coverage_percent),
                );
                out.insert(
                    "total_commands",
                    JsonVal::Int(COMMAND_SPECS_688.len() as i64),
                );
                Ok(out)
            }
            "render_page" | "screenshot" => {
                let page_no = args
                    .get("page")
                    .and_then(JsonVal::as_i64)
                    .unwrap_or(1)
                    .max(1) as usize;
                let dpi = args
                    .get("dpi")
                    .and_then(JsonVal::as_i64)
                    .unwrap_or(150)
                    .clamp(36, 600) as u32;
                let tab = self.workspace.active_tab();
                let mut layout = LayoutEngine::default();
                let pages =
                    layout.layout_document(&tab.session.doc, &tab.session.styles, &self.fonts);
                let idx = (page_no - 1).min(pages.len().saturating_sub(1));
                let pix = render_page_parallel_tiles(&pages[idx], dpi, &self.fonts, 4);
                let png = pix.encode_png()?;
                let mut out = JsonVal::obj();
                out.insert("page", JsonVal::Int((idx + 1) as i64));
                out.insert("width", JsonVal::Int(pix.width as i64));
                out.insert("height", JsonVal::Int(pix.height as i64));
                out.insert("png_base64", JsonVal::Str(b64_encode(&png)));
                Ok(out)
            }
            "click" => {
                let x = args.get("x").and_then(JsonVal::as_i64).unwrap_or(100) as f64;
                let y = args.get("y").and_then(JsonVal::as_i64).unwrap_or(100) as f64;
                let tab = self.workspace.active_tab_mut();
                let mut layout = LayoutEngine::default();
                let pages =
                    layout.layout_document(&tab.session.doc, &tab.session.styles, &self.fonts);
                if let Some(p0) = pages.first() {
                    let hidx = PageHitIndex::build(p0);
                    let _ = tab.session.click_page_pixel(
                        &pages,
                        &hidx,
                        0,
                        x,
                        y,
                        150,
                        "2026-12-23T00:00:00Z",
                    );
                }
                let caret = tab.session.selection.caret();
                let mut out = JsonVal::obj();
                out.insert("block", JsonVal::Int(caret.block_index as i64));
                out.insert("offset", JsonVal::Int(caret.utf8_offset as i64));
                Ok(out)
            }
            "key" => {
                let key_name = args.get("key").and_then(JsonVal::as_str).unwrap_or("");
                match key_name {
                    "Enter" | "Return" => {
                        let _ = self
                            .workspace
                            .execute_command("para.insertBreak", &BTreeMap::new())
                            .map_err(|e| e.to_string())?;
                    }
                    "Backspace" => {
                        self.workspace
                            .active_tab_mut()
                            .session
                            .backspace_key("2026-12-23T00:00:00Z");
                    }
                    other if other.chars().count() == 1 => {
                        let mut cargs = BTreeMap::new();
                        cargs.insert("text".to_string(), CmdVal::Str(other.to_string()));
                        let _ = self
                            .workspace
                            .execute_command("text.insert", &cargs)
                            .map_err(|e| e.to_string())?;
                    }
                    _ => {}
                }
                let mut out = JsonVal::obj();
                out.insert("handled_key", JsonVal::Str(key_name.to_string()));
                Ok(out)
            }
            "ui_inspect" => {
                let tab = self.workspace.active_tab();
                let caret = tab.session.selection.caret();
                let mut out = JsonVal::obj();
                out.insert("active_doc_id", JsonVal::Str(tab.doc_id.clone()));
                out.insert("view_mode", JsonVal::Str(tab.view.mode.clone()));
                out.insert("zoom_percent", JsonVal::Int(tab.view.zoom_percent as i64));
                out.insert("caret_block", JsonVal::Int(caret.block_index as i64));
                out.insert("caret_offset", JsonVal::Int(caret.utf8_offset as i64));
                Ok(out)
            }
            "agent_folders" => {
                let mut out = JsonVal::obj();
                out.insert(
                    "read_root",
                    match &self.confinement.read_root {
                        Some(p) => JsonVal::Str(p.to_string_lossy().into_owned()),
                        None => JsonVal::Null,
                    },
                );
                out.insert(
                    "write_root",
                    match &self.confinement.write_root {
                        Some(p) => JsonVal::Str(p.to_string_lossy().into_owned()),
                        None => JsonVal::Null,
                    },
                );
                Ok(out)
            }
            other => Err(format!("Unknown MCP tool '{}'", other)),
        }
    }
}

fn extract_cmd_args(val: &JsonVal) -> BTreeMap<String, CmdVal> {
    let mut out = BTreeMap::new();
    if let Some(obj) = val.as_obj() {
        for (k, v) in obj {
            if k != "command" && k != "id" && k != "controlKey" && k != "control_key" {
                out.insert(k.clone(), v.to_cmd_val());
            }
        }
    }
    out
}

fn cmd_result_to_json(res: &docx4_engine::CmdResult) -> JsonVal {
    let mut o = JsonVal::obj();
    o.insert("command_id", JsonVal::Str(res.command_id.clone()));
    o.insert("ok", JsonVal::Bool(res.ok));
    o.insert("message", JsonVal::Str(res.message.clone()));
    let mut data_obj = JsonVal::obj();
    for (k, v) in &res.data {
        data_obj.insert(k.clone(), JsonVal::from_cmd_val(v));
    }
    o.insert("data", data_obj);
    o
}

fn jsonrpc_error(id: JsonVal, code: i64, message: &str) -> String {
    jsonrpc_error_val(id, code, message).to_json_string()
}

fn jsonrpc_error_val(id: JsonVal, code: i64, message: &str) -> JsonVal {
    let mut err = JsonVal::obj();
    err.insert("code", JsonVal::Int(code));
    err.insert("message", JsonVal::Str(message.to_string()));
    let mut wrap = JsonVal::obj();
    wrap.insert("jsonrpc", JsonVal::Str("2.0".to_string()));
    wrap.insert("id", id);
    wrap.insert("error", err);
    wrap
}

pub fn mcp_tool_input_schema(tool_name: &str) -> Option<JsonVal> {
    crate::tool_schemas_inspector::build_mcp_tool_json_schema(tool_name)
}
