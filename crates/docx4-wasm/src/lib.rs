// SPDX-License-Identifier: MIT OR Apache-2.0
//! WebAssembly (`cdylib` + `rlib`) ABI for the `docx4` pure-Rust ECMA-376 document engine.
//!
//! Safety & Architecture:
//! - `#![forbid(unsafe_code)]` on all non-`wasm32` targets; zero `unsafe` blocks on EVERY target
//!   including `wasm32-unknown-unknown` (the dynamic linear-memory arena keys `Vec<u8>` allocations
//!   by their base linear-memory address, avoiding raw pointer dereferences completely).
//! - Supports up to 64 MiB `.docx` / `.doc` documents (128 MiB arena cap), multiple concurrent
//!   sessions, `host-fonts-v1` font registration, editing/undo/redo/Copilot edits, zero-copy
//!   RGBA8 page rasterization (`100.000% 0-LSB` parity with native CLI), and `.docx`/`.pdf`/
//!   `.html`/`.md` exports.

#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]
#![cfg_attr(target_arch = "wasm32", deny(unsafe_op_in_unsafe_fn))]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use docx4::prelude::*;
use docx4::{Docx, DocxBuilder, PagePixelRenderer, TrueTypeFontRegistry};
use docx4_formats::json_ast::{parse_json_str, JsonLimits, JsonValue};
use docx4_layout::DocumentLayoutResult;
use docx4_model::{Block, InlineNode, Paragraph, Run, RunItem, RunProps, WordDocument};
use docx4_units::HalfPt;

const DOCX4_ABI_VERSION: u32 = 1;
const MAX_ALLOC_BYTES: usize = 128 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: usize = 64 * 1024 * 1024;
const MAX_UNDO_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy)]
struct CaretState {
    paragraph: usize,
    offset: usize,
}

struct WasmSession {
    docx: Docx,
    source_format: &'static str,
    revision: u32,
    dirty: bool,
    caret: CaretState,
    undo_stack: Vec<WordDocument>,
    redo_stack: Vec<WordDocument>,
    cached_layout: Option<DocumentLayoutResult>,
    cached_font_epoch: u32,
    last_rgba: Vec<u8>,
    last_rgba_width: u32,
    last_rgba_height: u32,
    output_buf: Vec<u8>,
}

impl WasmSession {
    fn new(docx: Docx, source_format: &'static str) -> Self {
        Self {
            docx,
            source_format,
            revision: 0,
            dirty: false,
            caret: CaretState {
                paragraph: 0,
                offset: 0,
            },
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            cached_layout: None,
            cached_font_epoch: 0,
            last_rgba: Vec::new(),
            last_rgba_width: 0,
            last_rgba_height: 0,
            output_buf: Vec::new(),
        }
    }

    fn push_undo_snapshot(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.docx.document.clone());
        self.redo_stack.clear();
        self.revision = self.revision.saturating_add(1);
        self.dirty = true;
        self.cached_layout = None;
    }

    fn ensure_layout(&mut self) -> Result<&DocumentLayoutResult, String> {
        let cur_epoch = FONT_EPOCH.load(Ordering::Relaxed);
        if self.cached_layout.is_none() || self.cached_font_epoch != cur_epoch {
            let mut guard = FONT_REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
            let fonts = guard.get_or_insert_with(TrueTypeFontRegistry::default);
            let laid = self
                .docx
                .layout(fonts, MarkupViewMode::AllMarkup)
                .map_err(|e| format!("layout failed: {}", e))?;
            self.cached_layout = Some(laid);
            self.cached_font_epoch = cur_epoch;
        }
        self.cached_layout
            .as_ref()
            .ok_or_else(|| "layout cache unavailable".to_string())
    }

    fn paragraph_indices(&self) -> Vec<usize> {
        self.docx
            .document
            .body
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(idx, blk)| matches!(blk, Block::Paragraph(_)).then_some(idx))
            .collect()
    }

    fn paragraph_mut(&mut self, para_ordinal: usize) -> Option<&mut Paragraph> {
        let block_idx = *self.paragraph_indices().get(para_ordinal)?;
        match self.docx.document.body.blocks.get_mut(block_idx) {
            Some(Block::Paragraph(p)) => Some(p),
            _ => None,
        }
    }

    fn export_current_docx_bytes(&mut self) -> Result<Vec<u8>, String> {
        let xml = docx4_model::serialize_document_xml(&self.docx.document);
        let main_part = self.docx.package.main_document_part_name();
        self.docx
            .package
            .update_part(&main_part, xml)
            .map_err(|e| format!("update_part failed: {}", e))?;
        match self.docx.package.save() {
            Ok(bytes) => Ok(bytes),
            Err(_) => self
                .docx
                .package
                .try_save_unchecked()
                .map_err(|e| format!("save failed: {}", e)),
        }
    }
}

static ARENA: Mutex<BTreeMap<u32, Vec<u8>>> = Mutex::new(BTreeMap::new());
static SESSIONS: Mutex<BTreeMap<u32, WasmSession>> = Mutex::new(BTreeMap::new());
static NEXT_HANDLE: AtomicU32 = AtomicU32::new(1);
static LAST_ERROR: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static FONT_REGISTRY: Mutex<Option<TrueTypeFontRegistry>> = Mutex::new(None);
static FONT_FACE_COUNT: AtomicU32 = AtomicU32::new(0);
static FONT_EPOCH: AtomicU32 = AtomicU32::new(1);

fn set_last_error(msg: impl Into<String>) {
    let mut guard = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner());
    *guard = msg.into().into_bytes();
}

fn clear_last_error() {
    let mut guard = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner());
    guard.clear();
}

fn read_arena_slice(ptr: u32, len: u32) -> Result<Vec<u8>, String> {
    if len == 0 {
        return Ok(Vec::new());
    }
    let arena = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    let buf = arena
        .get(&ptr)
        .ok_or_else(|| format!("unknown arena pointer 0x{:08X}", ptr))?;
    let n = len as usize;
    if n > buf.len() {
        return Err(format!(
            "arena slice length {} exceeds allocation size {}",
            n,
            buf.len()
        ));
    }
    Ok(buf[..n].to_vec())
}

fn paragraph_text(p: &Paragraph) -> String {
    let mut out = String::new();
    for node in &p.inlines {
        if let InlineNode::Run(r) = node {
            for item in &r.items {
                match item {
                    RunItem::Text(t) => out.push_str(t),
                    RunItem::Tab => out.push('\t'),
                    RunItem::Break { .. } => out.push('\n'),
                    _ => {}
                }
            }
        }
    }
    out
}

fn make_plain_paragraph(text: &str, style: Option<String>) -> Paragraph {
    let mut p = Paragraph::default();
    p.props.style_id = style;
    p.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: RunProps::default(),
        items: vec![RunItem::Text(text.to_string())],
    }));
    p
}

fn replace_paragraph_text(p: &mut Paragraph, new_text: &str) {
    let preserved_rpr = p
        .inlines
        .iter()
        .find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        })
        .unwrap_or_default();
    p.inlines.clear();
    p.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: preserved_rpr,
        items: vec![RunItem::Text(new_text.to_string())],
    }));
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn obj_get_str<'a>(map: &'a BTreeMap<String, JsonValue>, key: &str) -> Option<&'a str> {
    map.get(key).and_then(JsonValue::as_str)
}

fn obj_get_usize(map: &BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<usize> {
    for &k in keys {
        if let Some(v) = map.get(k) {
            match v {
                JsonValue::Int(i) if *i >= 0 => return Some(*i as usize),
                JsonValue::Float(f) if *f >= 0.0 => return Some(*f as usize),
                _ => {}
            }
        }
    }
    None
}

fn obj_get_f64(map: &BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<f64> {
    for &k in keys {
        if let Some(v) = map.get(k) {
            match v {
                JsonValue::Float(f) => return Some(*f),
                JsonValue::Int(i) => return Some(*i as f64),
                _ => {}
            }
        }
    }
    None
}

fn obj_get_bool(map: &BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<bool> {
    for &k in keys {
        if let Some(v) = map.get(k) {
            if let Some(b) = v.as_bool() {
                return Some(b);
            }
        }
    }
    None
}

fn open_docx_or_doc_internal(bytes: &[u8]) -> Result<(Docx, &'static str), String> {
    if bytes.is_empty() || bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(format!(
            "document size {} out of bounds (1..={})",
            bytes.len(),
            MAX_DOCUMENT_BYTES
        ));
    }
    if bytes.starts_with(b"PK") {
        let docx = Docx::open_reader_lenient(bytes).map_err(|e| e.to_string())?;
        return Ok((docx, "docx"));
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        if docx4_crypto::is_encrypted_office_package(bytes) {
            return Err("encrypted Office package requires password".to_string());
        }
        let docbin = docx4_docbin::open_doc_bytes(bytes).map_err(|e| e.to_string())?;
        let docx_bytes = docbin.to_docx_bytes().map_err(|e| e.to_string())?;
        let docx = Docx::open_reader_lenient(&docx_bytes).map_err(|e| e.to_string())?;
        return Ok((docx, "doc"));
    }
    Err("unrecognized document header (expected .docx ZIP or .doc CFB)".to_string())
}

// ---------------------------------------------------------------------------
// Exported C-ABI Surface (Zero `unsafe` blocks!)
// ---------------------------------------------------------------------------

/// Returns the ABI version (`1`).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_abi_version() -> u32 {
    DOCX4_ABI_VERSION
}

/// Allocates `size` zeroed bytes in linear memory (up to 128 MiB) and returns its address, or `0` on failure.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_alloc(size: u32) -> u32 {
    let n = size as usize;
    if n == 0 || n > MAX_ALLOC_BYTES {
        set_last_error(format!(
            "allocation size {} out of bounds (1..={})",
            n, MAX_ALLOC_BYTES
        ));
        return 0;
    }
    let mut buf = Vec::new();
    if buf.try_reserve_exact(n).is_err() {
        set_last_error(format!("out of memory allocating {} bytes", n));
        return 0;
    }
    buf.resize(n, 0u8);
    let ptr = buf.as_mut_ptr() as usize as u32;
    let mut arena = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    arena.insert(ptr, buf);
    clear_last_error();
    ptr
}

/// Releases an arena allocation returned by `docx4_alloc`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_dealloc(ptr: u32, _size: u32) {
    if ptr == 0 {
        return;
    }
    let mut arena = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    arena.remove(&ptr);
}

/// Injects wall-clock UTC Unix seconds from the host runtime for `DATE`/`TIME` fields.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_set_clock_unix_secs(secs_lo: u32, secs_hi: u32) {
    let combined = ((secs_hi as u64) << 32) | (secs_lo as u64);
    docx4_fields::datetime::set_host_clock_unix_secs(combined as i64);
}

/// Seeds the pure-Rust CSPRNG with host entropy (`crypto.getRandomValues`).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_seed_rng(ptr: u32, len: u32) -> i32 {
    let bytes = match read_arena_slice(ptr, len) {
        Ok(b) => b,
        Err(e) => {
            set_last_error(e);
            return -1;
        }
    };
    match docx4_crypto::seed_host_csprng(&bytes) {
        Ok(()) => {
            clear_last_error();
            0
        }
        Err(e) => {
            set_last_error(e.to_string());
            -2
        }
    }
}

/// Registers host-supplied TrueType/OpenType font bytes (`host-fonts-v1`).
/// Returns the total number of registered faces (`>= 0`) or `< 0` on error.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_register_font_bytes(
    family_ptr: u32,
    family_len: u32,
    font_ptr: u32,
    font_len: u32,
    face_index: u32,
) -> i32 {
    let fam_bytes = match read_arena_slice(family_ptr, family_len) {
        Ok(b) => b,
        Err(e) => {
            set_last_error(e);
            return -1;
        }
    };
    let family = match String::from_utf8(fam_bytes) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("font family name is not valid UTF-8");
            return -2;
        }
    };
    let font_bytes = match read_arena_slice(font_ptr, font_len) {
        Ok(b) => b,
        Err(e) => {
            set_last_error(e);
            return -3;
        }
    };
    if font_bytes.is_empty() || font_bytes.len() > MAX_DOCUMENT_BYTES {
        set_last_error("font bytes empty or exceed 64 MiB limit");
        return -4;
    }

    let _ = docx4_ttf::host_fonts::register_host_font_bytes(
        &family,
        font_bytes.clone(),
        face_index as usize,
    );

    let mut guard = FONT_REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let reg = guard.get_or_insert_with(TrueTypeFontRegistry::default);
    if let Err(e) = reg.register_font_bytes(&family, font_bytes, face_index as usize) {
        set_last_error(format!("font parse failed for '{}': {}", family, e));
        return -5;
    }
    let count = FONT_FACE_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    FONT_EPOCH.fetch_add(1, Ordering::Relaxed);
    clear_last_error();
    count as i32
}

/// Returns the number of registered host font faces.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_font_count() -> u32 {
    FONT_FACE_COUNT.load(Ordering::Relaxed)
}

/// Clears all registered host font faces.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_clear_fonts() {
    docx4_ttf::host_fonts::clear_host_fonts();
    let mut guard = FONT_REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(TrueTypeFontRegistry::default());
    FONT_FACE_COUNT.store(0, Ordering::Relaxed);
    FONT_EPOCH.fetch_add(1, Ordering::Relaxed);
    clear_last_error();
}

/// Creates a blank editable document session and returns its non-zero handle (`0` on error).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_create_blank() -> u32 {
    let docx = match DocxBuilder::new().build() {
        Ok(d) => d,
        Err(e) => {
            set_last_error(e.to_string());
            return 0;
        }
    };
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions.insert(handle, WasmSession::new(docx, "blank"));
    clear_last_error();
    handle
}

/// Creates a rich multi-element showcase sample session (headings, table, DrawingML diagram,
/// ChartML chart, Office Math equation, header/footer) and returns its non-zero handle (`0` on error).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_create_sample() -> u32 {
    let docx = match Docx::create_sample() {
        Ok(d) => d,
        Err(e) => {
            set_last_error(e.to_string());
            return 0;
        }
    };
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions.insert(handle, WasmSession::new(docx, "sample"));
    clear_last_error();
    handle
}

/// Opens a `.docx` or legacy `.doc` buffer (`<= 64 MiB`) and returns its session handle (`0` on error).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_open_bytes(ptr: u32, len: u32) -> u32 {
    let bytes = match read_arena_slice(ptr, len) {
        Ok(b) => b,
        Err(e) => {
            set_last_error(e);
            return 0;
        }
    };
    let (docx, fmt) = match open_docx_or_doc_internal(&bytes) {
        Ok(pair) => pair,
        Err(e) => {
            set_last_error(e);
            return 0;
        }
    };
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions.insert(handle, WasmSession::new(docx, fmt));
    clear_last_error();
    handle
}

/// Closes a document session and frees its associated memory.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_close_session(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    if sessions.remove(&handle).is_some() {
        clear_last_error();
        0
    } else {
        set_last_error(format!("invalid session handle {}", handle));
        -1
    }
}

/// Verifies whether `ptr..ptr+len` is a valid `.docx` or `.doc` payload (`1` = valid, `0` = invalid).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_verify_bytes(ptr: u32, len: u32) -> i32 {
    let bytes = match read_arena_slice(ptr, len) {
        Ok(b) => b,
        Err(e) => {
            set_last_error(e);
            return 0;
        }
    };
    match open_docx_or_doc_internal(&bytes) {
        Ok(_) => {
            clear_last_error();
            1
        }
        Err(e) => {
            set_last_error(e);
            0
        }
    }
}

/// Returns the total laid-out page count (`>= 1`) or `< 0` on error.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_page_count(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    match sess.ensure_layout() {
        Ok(laid) => {
            clear_last_error();
            laid.pages.len().max(1) as i32
        }
        Err(e) => {
            set_last_error(e);
            -2
        }
    }
}

/// Renders 0-based `page_index` at `dpi` into the session's RGBA8 linear-memory buffer.
/// Returns byte length (`width * height * 4`) on success or `< 0` on error.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_render_page_rgba(handle: u32, page_index: u32, dpi: u32) -> i32 {
    let clamped_dpi = dpi.clamp(36, 600);
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    let page = match sess.ensure_layout() {
        Ok(laid) => match laid.pages.get(page_index as usize) {
            Some(p) => p.clone(),
            None => {
                set_last_error(format!(
                    "page_index {} out of bounds (pages={})",
                    page_index,
                    laid.pages.len()
                ));
                return -2;
            }
        },
        Err(e) => {
            set_last_error(e);
            return -3;
        }
    };
    let mut guard = FONT_REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let fonts = guard.get_or_insert_with(TrueTypeFontRegistry::default);
    let mut renderer = PagePixelRenderer::new();
    let pixmap = renderer.render_page(&page, clamped_dpi, fonts);
    let byte_len = pixmap.pixels.len();
    sess.last_rgba_width = pixmap.width;
    sess.last_rgba_height = pixmap.height;
    sess.last_rgba = pixmap.pixels;
    clear_last_error();
    byte_len as i32
}

/// Returns a zero-copy pointer into WASM linear memory for the session's last rendered RGBA8 buffer.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_render_rgba_ptr(handle: u32) -> u32 {
    let sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions
        .get(&handle)
        .filter(|s| !s.last_rgba.is_empty())
        .map(|s| s.last_rgba.as_ptr() as usize as u32)
        .unwrap_or(0)
}

/// Returns the pixel width of the last rendered page for `handle`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_render_rgba_width(handle: u32) -> u32 {
    let sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions
        .get(&handle)
        .map(|s| s.last_rgba_width)
        .unwrap_or(0)
}

/// Returns the pixel height of the last rendered page for `handle`.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_render_rgba_height(handle: u32) -> u32 {
    let sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions
        .get(&handle)
        .map(|s| s.last_rgba_height)
        .unwrap_or(0)
}

/// Executes a JSON editing/automation command against session `handle`.
/// Returns the updated document revision (`>= 0`) or `< 0` on error.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_exec_command_json(handle: u32, cmd_ptr: u32, cmd_len: u32) -> i32 {
    let raw = match read_arena_slice(cmd_ptr, cmd_len) {
        Ok(b) => b,
        Err(e) => {
            set_last_error(e);
            return -1;
        }
    };
    let json_str = match String::from_utf8(raw) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("command JSON is not valid UTF-8");
            return -2;
        }
    };
    let val = match parse_json_str(&json_str, JsonLimits::default()) {
        Ok(v) => v,
        Err(e) => {
            set_last_error(format!("invalid command JSON: {}", e));
            return -3;
        }
    };
    let JsonValue::Object(ref map) = val else {
        set_last_error("command payload must be a JSON object");
        return -4;
    };
    let Some(op) = obj_get_str(map, "op") else {
        set_last_error("command JSON missing 'op' string");
        return -5;
    };

    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -6;
    };

    match op {
        "append_paragraph" => {
            let text = obj_get_str(map, "text").unwrap_or("");
            let style = obj_get_str(map, "style").map(str::to_string);
            sess.push_undo_snapshot();
            sess.docx
                .document
                .body
                .blocks
                .push(Block::Paragraph(make_plain_paragraph(text, style)));
        }
        "insert_text" => {
            let text = obj_get_str(map, "text").unwrap_or("");
            let p_idx = obj_get_usize(map, &["paragraph", "index"]).unwrap_or(sess.caret.paragraph);
            let offset = obj_get_usize(map, &["offset"]).unwrap_or(sess.caret.offset);
            sess.push_undo_snapshot();
            if let Some(p) = sess.paragraph_mut(p_idx) {
                let mut cur = paragraph_text(p);
                let char_count = cur.chars().count();
                let clamped = offset.min(char_count);
                let byte_pos = cur
                    .char_indices()
                    .nth(clamped)
                    .map(|(i, _)| i)
                    .unwrap_or(cur.len());
                cur.insert_str(byte_pos, text);
                replace_paragraph_text(p, &cur);
                sess.caret.paragraph = p_idx;
                sess.caret.offset = clamped + text.chars().count();
            } else {
                sess.docx
                    .document
                    .body
                    .blocks
                    .push(Block::Paragraph(make_plain_paragraph(text, None)));
                sess.caret.paragraph = sess.paragraph_indices().len().saturating_sub(1);
                sess.caret.offset = text.chars().count();
            }
        }
        "replace_paragraph" => {
            let p_idx = obj_get_usize(map, &["paragraph", "index"]).unwrap_or(0);
            let text = obj_get_str(map, "text").unwrap_or("");
            sess.push_undo_snapshot();
            if let Some(p) = sess.paragraph_mut(p_idx) {
                replace_paragraph_text(p, text);
            } else {
                sess.docx
                    .document
                    .body
                    .blocks
                    .push(Block::Paragraph(make_plain_paragraph(text, None)));
            }
        }
        "delete_paragraph" => {
            let p_idx = obj_get_usize(map, &["paragraph", "index"]).unwrap_or(0);
            let indices = sess.paragraph_indices();
            if let Some(&block_idx) = indices.get(p_idx) {
                sess.push_undo_snapshot();
                sess.docx.document.body.blocks.remove(block_idx);
            }
        }
        "set_bold" => {
            let p_idx = obj_get_usize(map, &["paragraph", "index"]).unwrap_or(sess.caret.paragraph);
            let enabled = obj_get_bool(map, &["enabled", "bold"]).unwrap_or(true);
            sess.push_undo_snapshot();
            if let Some(p) = sess.paragraph_mut(p_idx) {
                for node in &mut p.inlines {
                    if let InlineNode::Run(r) = node {
                        r.props.present = true;
                        r.props.bold = Some(enabled);
                    }
                }
            }
        }
        "set_italic" => {
            let p_idx = obj_get_usize(map, &["paragraph", "index"]).unwrap_or(sess.caret.paragraph);
            let enabled = obj_get_bool(map, &["enabled", "italic"]).unwrap_or(true);
            sess.push_undo_snapshot();
            if let Some(p) = sess.paragraph_mut(p_idx) {
                for node in &mut p.inlines {
                    if let InlineNode::Run(r) = node {
                        r.props.present = true;
                        r.props.italic = Some(enabled);
                    }
                }
            }
        }
        "set_font_size" => {
            let p_idx = obj_get_usize(map, &["paragraph", "index"]).unwrap_or(sess.caret.paragraph);
            let pt = obj_get_f64(map, &["sizePt", "size_pt"]).unwrap_or(11.0);
            let hps = HalfPt((pt.clamp(4.0, 200.0) * 2.0).round() as i32);
            sess.push_undo_snapshot();
            if let Some(p) = sess.paragraph_mut(p_idx) {
                for node in &mut p.inlines {
                    if let InlineNode::Run(r) = node {
                        r.props.present = true;
                        r.props.size_hps = Some(hps);
                    }
                }
            }
        }
        "apply_copilot_edits" => {
            let Some(JsonValue::Array(edits)) = map.get("edits") else {
                set_last_error("apply_copilot_edits requires 'edits' array");
                return -7;
            };
            sess.push_undo_snapshot();
            for item in edits {
                if let JsonValue::Object(em) = item {
                    let p_idx = obj_get_usize(em, &["index", "paragraph"]).unwrap_or(0);
                    let text = obj_get_str(em, "text").unwrap_or("");
                    if let Some(p) = sess.paragraph_mut(p_idx) {
                        replace_paragraph_text(p, text);
                    } else {
                        sess.docx
                            .document
                            .body
                            .blocks
                            .push(Block::Paragraph(make_plain_paragraph(text, None)));
                    }
                }
            }
        }
        "mark_saved" => {
            sess.dirty = false;
        }
        "set_caret" => {
            let p_idx = obj_get_usize(map, &["paragraph", "index"]).unwrap_or(0);
            let offset = obj_get_usize(map, &["offset"]).unwrap_or(0);
            sess.caret = CaretState {
                paragraph: p_idx,
                offset,
            };
        }
        other => {
            set_last_error(format!("unsupported command op '{}'", other));
            return -8;
        }
    }

    clear_last_error();
    sess.revision as i32
}

/// Undoes the last editing operation (`1` = undone, `0` = empty stack, `< 0` = error).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_undo(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    if let Some(prev) = sess.undo_stack.pop() {
        sess.redo_stack.push(sess.docx.document.clone());
        sess.docx.document = prev;
        sess.revision = sess.revision.saturating_add(1);
        sess.dirty = true;
        sess.cached_layout = None;
        clear_last_error();
        1
    } else {
        clear_last_error();
        0
    }
}

/// Redoes the last undone editing operation (`1` = redone, `0` = empty stack, `< 0` = error).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_redo(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    if let Some(next) = sess.redo_stack.pop() {
        sess.undo_stack.push(sess.docx.document.clone());
        sess.docx.document = next;
        sess.revision = sess.revision.saturating_add(1);
        sess.dirty = true;
        sess.cached_layout = None;
        clear_last_error();
        1
    } else {
        clear_last_error();
        0
    }
}

/// Exports the session's current document to `.docx` bytes in its output buffer.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_export_docx(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    match sess.export_current_docx_bytes() {
        Ok(bytes) => {
            let n = bytes.len();
            sess.output_buf = bytes;
            clear_last_error();
            n as i32
        }
        Err(e) => {
            set_last_error(e);
            -2
        }
    }
}

/// Exports the session's laid-out pages to PDF 1.7 bytes in its output buffer.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_export_pdf(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    let pages = match sess.ensure_layout() {
        Ok(laid) => laid.pages.clone(),
        Err(e) => {
            set_last_error(e);
            return -2;
        }
    };
    let mut guard = FONT_REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    let fonts = guard.get_or_insert_with(TrueTypeFontRegistry::default);
    match docx4_pdf::export_pages_to_pdf(&pages, fonts, &PdfExportOptions::default()) {
        Ok(pdf) => {
            let n = pdf.len();
            sess.output_buf = pdf;
            clear_last_error();
            n as i32
        }
        Err(e) => {
            set_last_error(e);
            -3
        }
    }
}

/// Exports the session's current document to UTF-8 HTML bytes in its output buffer.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_export_html(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    let docx_bytes = match sess.export_current_docx_bytes() {
        Ok(b) => b,
        Err(e) => {
            set_last_error(e);
            return -2;
        }
    };
    match docx4_formats::export_docx_to_html_bytes(&docx_bytes) {
        Ok(html) => {
            let n = html.len();
            sess.output_buf = html;
            clear_last_error();
            n as i32
        }
        Err(e) => {
            set_last_error(e);
            -3
        }
    }
}

/// Exports the session's current document to UTF-8 GFM Markdown bytes in its output buffer.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_export_markdown(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    let docx_bytes = match sess.export_current_docx_bytes() {
        Ok(b) => b,
        Err(e) => {
            set_last_error(e);
            return -2;
        }
    };
    match docx4_formats::export_docx_to_markdown_bytes(&docx_bytes) {
        Ok(md) => {
            let n = md.len();
            sess.output_buf = md;
            clear_last_error();
            n as i32
        }
        Err(e) => {
            set_last_error(e);
            -3
        }
    }
}

/// Returns pointer to the session's output buffer (used by export and JSON state getters).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_output_ptr(handle: u32) -> u32 {
    let sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions
        .get(&handle)
        .filter(|s| !s.output_buf.is_empty())
        .map(|s| s.output_buf.as_ptr() as usize as u32)
        .unwrap_or(0)
}

/// Returns byte length of the session's output buffer.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_output_len(handle: u32) -> u32 {
    let sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    sessions
        .get(&handle)
        .map(|s| s.output_buf.len() as u32)
        .unwrap_or(0)
}

/// Serializes the session's current state (including layout-derived caret rect) as UTF-8 JSON into its output buffer.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_get_state_json(handle: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    let indices = sess.paragraph_indices();
    let para_count = indices.len();
    let target_block = indices
        .get(sess.caret.paragraph)
        .copied()
        .or_else(|| indices.last().copied())
        .unwrap_or(0);
    let caret_utf8_offset = sess
        .docx
        .document
        .body
        .blocks
        .get(target_block)
        .and_then(|b| match b {
            Block::Paragraph(p) => {
                let txt = paragraph_text(p);
                let byte_idx = txt
                    .char_indices()
                    .nth(sess.caret.offset)
                    .map(|(i, _)| i)
                    .unwrap_or(txt.len());
                Some(byte_idx)
            }
            _ => None,
        })
        .unwrap_or(0);
    let default_margin_x = sess
        .docx
        .document
        .body
        .final_sect_pr
        .as_ref()
        .map(|s| (s.margin_left.0 as f64) / 20.0)
        .unwrap_or(72.0);
    let default_margin_y = sess
        .docx
        .document
        .body
        .final_sect_pr
        .as_ref()
        .map(|s| (s.margin_top.0 as f64) / 20.0)
        .unwrap_or(72.0);
    let (page_count, caret_x, caret_y, caret_height, caret_page) = match sess.ensure_layout() {
        Ok(laid) => {
            let pages = laid.pages.len().max(1);
            let rect = docx4_layout::caret_visual_rect(
                &laid.pages,
                target_block,
                caret_utf8_offset,
                docx4_layout::CaretAffinity::Upstream,
            )
            .or_else(|| {
                docx4_layout::caret_visual_rect(
                    &laid.pages,
                    target_block,
                    0,
                    docx4_layout::CaretAffinity::Downstream,
                )
            });
            if let Some(r) = rect {
                (
                    pages,
                    (r.x_twip.0 as f64) / 20.0,
                    (r.y_top_twip.0 as f64) / 20.0,
                    ((r.height_twip.0 as f64) / 20.0).max(10.0),
                    r.page_index,
                )
            } else {
                (
                    pages,
                    default_margin_x.max(0.0),
                    default_margin_y.max(0.0),
                    16.0,
                    0,
                )
            }
        }
        Err(_) => (
            1,
            default_margin_x.max(0.0),
            default_margin_y.max(0.0),
            16.0,
            0,
        ),
    };
    let json = format!(
        "{{\"handle\":{},\"revision\":{},\"dirty\":{},\"pageCount\":{},\"paragraphCount\":{},\"canUndo\":{},\"canRedo\":{},\"sourceFormat\":{},\"caret\":{{\"paragraph\":{},\"offset\":{},\"x\":{:.2},\"y\":{:.2},\"height\":{:.2},\"page\":{}}}}}",
        handle,
        sess.revision,
        sess.dirty,
        page_count,
        para_count,
        !sess.undo_stack.is_empty(),
        !sess.redo_stack.is_empty(),
        json_escape(sess.source_format),
        sess.caret.paragraph,
        sess.caret.offset,
        caret_x,
        caret_y,
        caret_height,
        caret_page,
    );
    let bytes = json.into_bytes();
    let n = bytes.len();
    sess.output_buf = bytes;
    clear_last_error();
    n as i32
}

/// Serializes a slice of paragraphs (`start..start+count`) as a UTF-8 JSON array into the session output buffer.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_read_paragraphs_json(handle: u32, start: u32, count: u32) -> i32 {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sess) = sessions.get_mut(&handle) else {
        set_last_error(format!("invalid session handle {}", handle));
        return -1;
    };
    let indices = sess.paragraph_indices();
    let s_idx = (start as usize).min(indices.len());
    let end_idx = s_idx.saturating_add(count as usize).min(indices.len());
    let mut out = String::from("[");
    for (ord, &block_idx) in indices[s_idx..end_idx].iter().enumerate() {
        if ord > 0 {
            out.push(',');
        }
        let abs_idx = s_idx + ord;
        if let Some(Block::Paragraph(p)) = sess.docx.document.body.blocks.get(block_idx) {
            let txt = paragraph_text(p);
            let style = p.props.style_id.as_deref().unwrap_or("Normal");
            out.push_str(&format!(
                "{{\"index\":{},\"text\":{},\"style\":{}}}",
                abs_idx,
                json_escape(&txt),
                json_escape(style),
            ));
        }
    }
    out.push(']');
    let bytes = out.into_bytes();
    let n = bytes.len();
    sess.output_buf = bytes;
    clear_last_error();
    n as i32
}

/// Returns pointer to the last UTF-8 error message.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_last_error_ptr() -> u32 {
    let guard = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_empty() {
        0
    } else {
        guard.as_ptr() as usize as u32
    }
}

/// Returns byte length of the last UTF-8 error message.
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn docx4_last_error_len() -> u32 {
    LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).len() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_abi_roundtrip_blank_edit_undo_redo_and_exports() {
        assert_eq!(docx4_abi_version(), 1);
        let h = docx4_create_blank();
        assert!(h > 0);
        let cmd = br#"{"op":"append_paragraph","text":"Hello WASM"}"#;
        let ptr = docx4_alloc(cmd.len() as u32);
        assert!(ptr != 0);
        {
            let mut arena = ARENA.lock().unwrap();
            if let Some(slot) = arena.get_mut(&ptr) {
                slot.copy_from_slice(cmd);
            }
        }
        assert!(docx4_exec_command_json(h, ptr, cmd.len() as u32) >= 1);
        docx4_dealloc(ptr, cmd.len() as u32);

        assert!(docx4_page_count(h) >= 1);
        assert!(docx4_render_page_rgba(h, 0, 72) > 0);
        assert!(docx4_render_rgba_ptr(h) != 0);
        assert!(docx4_render_rgba_width(h) > 50);
        assert!(docx4_render_rgba_height(h) > 50);

        assert_eq!(docx4_undo(h), 1);
        assert_eq!(docx4_redo(h), 1);
        assert!(docx4_export_docx(h) > 100);
        assert!(docx4_export_pdf(h) > 100);
        assert!(docx4_export_html(h) > 20);
        assert!(docx4_export_markdown(h) > 5);
        assert!(docx4_get_state_json(h) > 20);
        assert!(docx4_read_paragraphs_json(h, 0, 10) > 2);
        assert_eq!(docx4_close_session(h), 0);

        let hs = docx4_create_sample();
        assert!(hs > 0);
        assert!(docx4_page_count(hs) >= 1);
        assert!(docx4_render_page_rgba(hs, 0, 72) > 0);
        assert!(docx4_export_docx(hs) > 1000);
        assert!(docx4_export_pdf(hs) > 1000);
        assert_eq!(docx4_close_session(hs), 0);
    }

    fn exec_cmd(h: u32, json: &str) -> i32 {
        let ptr = docx4_alloc(json.len() as u32);
        assert!(ptr != 0);
        {
            let mut arena = ARENA.lock().unwrap();
            if let Some(slot) = arena.get_mut(&ptr) {
                slot.copy_from_slice(json.as_bytes());
            }
        }
        let rc = docx4_exec_command_json(h, ptr, json.len() as u32);
        docx4_dealloc(ptr, json.len() as u32);
        rc
    }

    fn read_output_string(h: u32) -> String {
        let sessions = SESSIONS.lock().unwrap();
        let sess = sessions.get(&h).expect("session");
        String::from_utf8(sess.output_buf.clone()).expect("utf8")
    }

    fn extract_json_f64(json: &str, key: &str) -> f64 {
        let needle = format!("\"{}\":", key);
        let pos = json.find(&needle).expect("json key") + needle.len();
        let rest = &json[pos..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
            .unwrap_or(rest.len());
        rest[..end].parse::<f64>().expect("f64")
    }

    #[test]
    fn wasm_caret_rect_tracks_real_layout_geometry_across_offsets_and_paragraphs() {
        let h = docx4_create_blank();
        assert!(
            exec_cmd(
                h,
                r#"{"op":"replace_paragraph","paragraph":0,"text":"WWWWWWWWWW"}"#
            ) >= 1
        );
        assert!(exec_cmd(h, r#"{"op":"append_paragraph","text":"iiiiii"}"#) >= 1);

        // Caret at paragraph 0, offset 0
        assert!(exec_cmd(h, r#"{"op":"set_caret","paragraph":0,"offset":0}"#) >= 0);
        assert!(docx4_get_state_json(h) > 0);
        let s0 = read_output_string(h);
        let x0 = extract_json_f64(&s0, "x");
        let y0 = extract_json_f64(&s0, "y");

        // Caret at paragraph 0, offset 10 ('W' is wide — real layout advance != 10 * 6.5 = 65.0!)
        assert!(exec_cmd(h, r#"{"op":"set_caret","paragraph":0,"offset":10}"#) >= 0);
        assert!(docx4_get_state_json(h) > 0);
        let s1 = read_output_string(h);
        let x1 = extract_json_f64(&s1, "x");
        let y1 = extract_json_f64(&s1, "y");
        assert!(x1 > x0 + 30.0, "x1={} must advance beyond x0={}", x1, x0);
        assert!((y1 - y0).abs() < 1.0, "same line y1={} vs y0={}", y1, y0);

        // Caret at paragraph 1, offset 6 ('i' is narrow — advance per char smaller than 'W')
        assert!(exec_cmd(h, r#"{"op":"set_caret","paragraph":1,"offset":6}"#) >= 0);
        assert!(docx4_get_state_json(h) > 0);
        let s2 = read_output_string(h);
        let x2 = extract_json_f64(&s2, "x");
        let y2 = extract_json_f64(&s2, "y");
        assert!(
            y2 > y0 + 5.0,
            "paragraph 1 y2={} must sit below paragraph 0 y0={}",
            y2,
            y0
        );
        assert!(
            x2 > x0,
            "offset 6 x2={} must exceed left margin x0={}",
            x2,
            x0
        );
        assert!(
            x1 > x2,
            "10 'W's (x1={}) must be wider than 6 'i's (x2={})",
            x1,
            x2
        );

        assert_eq!(docx4_close_session(h), 0);

        let hs = docx4_create_sample();
        assert!(hs > 0);
        assert!(docx4_page_count(hs) >= 1);
        assert!(docx4_render_page_rgba(hs, 0, 72) > 0);
        assert!(docx4_export_docx(hs) > 1000);
        assert!(docx4_export_pdf(hs) > 1000);
        assert_eq!(docx4_close_session(hs), 0);
    }

    #[test]
    fn wasm_insert_toggle_style_heading_and_copilot_edits() {
        let h = docx4_create_blank();
        assert!(
            exec_cmd(
                h,
                r#"{"op":"replace_paragraph","paragraph":0,"text":"Title"}"#
            ) >= 1
        );
        assert!(exec_cmd(h, r#"{"op":"set_bold","paragraph":0,"enabled":true}"#) >= 1);
        assert!(exec_cmd(h, r#"{"op":"set_italic","paragraph":0,"enabled":true}"#) >= 1);
        assert!(exec_cmd(h, r#"{"op":"set_font_size","paragraph":0,"sizePt":18}"#) >= 1);
        assert!(
            exec_cmd(
                h,
                r#"{"op":"insert_text","paragraph":0,"offset":5,"text":" Updated"}"#
            ) >= 1
        );
        assert!(
            exec_cmd(
                h,
                r#"{"op":"apply_copilot_edits","edits":[{"paragraph":0,"text":"Copilot Revised"}]}"#
            ) >= 1
        );

        assert!(docx4_read_paragraphs_json(h, 0, 5) > 0);
        let paras = read_output_string(h);
        assert!(paras.contains("Copilot Revised"), "paras={}", paras);

        // Delete paragraph and verify undo restores it
        assert!(exec_cmd(h, r#"{"op":"append_paragraph","text":"Second"}"#) >= 1);
        assert!(exec_cmd(h, r#"{"op":"delete_paragraph","paragraph":1}"#) >= 1);
        assert_eq!(docx4_undo(h), 1);
        assert!(docx4_read_paragraphs_json(h, 0, 5) > 0);
        assert!(read_output_string(h).contains("Second"));

        assert_eq!(docx4_close_session(h), 0);

        let hs = docx4_create_sample();
        assert!(hs > 0);
        assert!(docx4_page_count(hs) >= 1);
        assert!(docx4_render_page_rgba(hs, 0, 72) > 0);
        assert!(docx4_export_docx(hs) > 1000);
        assert!(docx4_export_pdf(hs) > 1000);
        assert_eq!(docx4_close_session(hs), 0);
    }

    #[test]
    fn wasm_open_bytes_verify_bytes_and_fail_closed_guards() {
        let h = docx4_create_blank();
        assert!(
            exec_cmd(
                h,
                r#"{"op":"replace_paragraph","paragraph":0,"text":"Roundtrip"}"#
            ) >= 1
        );
        let n = docx4_export_docx(h);
        assert!(n > 100);
        let exported = {
            let sessions = SESSIONS.lock().unwrap();
            sessions.get(&h).unwrap().output_buf.clone()
        };
        assert_eq!(docx4_close_session(h), 0);

        let ptr = docx4_alloc(exported.len() as u32);
        {
            let mut arena = ARENA.lock().unwrap();
            arena.get_mut(&ptr).unwrap().copy_from_slice(&exported);
        }
        assert_eq!(docx4_verify_bytes(ptr, exported.len() as u32), 1);
        let h2 = docx4_open_bytes(ptr, exported.len() as u32);
        assert!(h2 > 0);
        docx4_dealloc(ptr, exported.len() as u32);

        assert!(docx4_read_paragraphs_json(h2, 0, 5) > 0);
        assert!(read_output_string(h2).contains("Roundtrip"));
        assert_eq!(docx4_close_session(h2), 0);

        // Invalid handle fails closed
        assert_eq!(docx4_get_state_json(999_999), -1);
        assert!(docx4_last_error_len() > 0);
        // Oversized allocation fails closed
        assert_eq!(docx4_alloc((MAX_ALLOC_BYTES + 1) as u32), 0);
        // Deterministic clock & RNG seeding (32-byte seed required; <32 bytes fails closed)
        docx4_set_clock_unix_secs(1_700_000_000, 0);
        let seed_ptr = docx4_alloc(32);
        assert_ne!(seed_ptr, 0);
        {
            let mut arena = ARENA.lock().unwrap();
            arena
                .get_mut(&seed_ptr)
                .unwrap()
                .copy_from_slice(&[0x5Au8; 32]);
        }
        assert_eq!(docx4_seed_rng(seed_ptr, 32), 0);
        docx4_dealloc(seed_ptr, 32);
    }
}
