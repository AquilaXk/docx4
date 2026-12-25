// SPDX-License-Identifier: MIT OR Apache-2.0
//! Loopback citation wire-protocol bridge and CSL processor for managing bibliography
//! fields in `docx4` documents.

#![forbid(unsafe_code)]

pub mod csl_processor;

use docx4_engine::EngineWorkspace;
use docx4_model::{Block, InlineNode, Paragraph, Run, RunItem, RunProps};
use docx4_xml::{XmlElement, XmlNode};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};

pub const ZOTERO_DEFAULT_PORT: u16 = 23116;
pub const ZOTERO_PROTOCOL_VERSION: u32 = 3;
pub const ZOTERO_PREF_CHUNK_CHARS: usize = 255;

/// Typed error returned by the Zotero v3 loopback protocol bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ZoteroError {
    Protocol(String),
}

impl std::fmt::Display for ZoteroError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Protocol(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for ZoteroError {}

impl From<ZoteroError> for String {
    fn from(e: ZoteroError) -> Self {
        e.to_string()
    }
}

impl From<String> for ZoteroError {
    fn from(s: String) -> Self {
        Self::Protocol(s)
    }
}

impl From<&str> for ZoteroError {
    fn from(s: &str) -> Self {
        Self::Protocol(s.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoteroCommandKind {
    AddEditCitation,
    AddEditBibliography,
    AddNote,
    Refresh,
    RemoveCodes,
    SetDocPrefs,
}

impl ZoteroCommandKind {
    pub const ALL_6: [Self; 6] = [
        Self::AddEditCitation,
        Self::AddEditBibliography,
        Self::AddNote,
        Self::Refresh,
        Self::RemoveCodes,
        Self::SetDocPrefs,
    ];

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::AddEditCitation => "addEditCitation",
            Self::AddEditBibliography => "addEditBibliography",
            Self::AddNote => "addNote",
            Self::Refresh => "refresh",
            Self::RemoveCodes => "removeCodes",
            Self::SetDocPrefs => "setDocPrefs",
        }
    }

    pub fn from_wire_name(s: &str) -> Option<Self> {
        match s.trim() {
            "addEditCitation" => Some(Self::AddEditCitation),
            "addEditBibliography" => Some(Self::AddEditBibliography),
            "addNote" => Some(Self::AddNote),
            "refresh" => Some(Self::Refresh),
            "removeCodes" => Some(Self::RemoveCodes),
            "setDocPrefs" => Some(Self::SetDocPrefs),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoteroWireFrame {
    pub version: u32,
    pub command: ZoteroCommandKind,
    pub doc_id: String,
    pub csl_json: String,
    pub rich_text: String,
    pub prefs_xml: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoteroWireResponse {
    pub version: u32,
    pub ok: bool,
    pub status: String,
    pub field_count: usize,
    pub prefs_xml: String,
}

pub fn encode_zotero_frame(frame: &ZoteroWireFrame) -> Vec<u8> {
    let payload = format!(
        "CMD={}\nDOC={}\nCSL={}\nRICH={}\nPREFS={}",
        frame.command.wire_name(),
        escape_nl(&frame.doc_id),
        escape_nl(&frame.csl_json),
        escape_nl(&frame.rich_text),
        escape_nl(&frame.prefs_xml),
    );
    let pb = payload.as_bytes();
    let mut out = Vec::with_capacity(8 + pb.len());
    out.extend_from_slice(&frame.version.to_be_bytes());
    out.extend_from_slice(&(pb.len() as u32).to_be_bytes());
    out.extend_from_slice(pb);
    out
}

pub fn decode_zotero_frame(bytes: &[u8]) -> Result<ZoteroWireFrame, ZoteroError> {
    decode_zotero_frame_inner(bytes).map_err(ZoteroError::Protocol)
}

fn decode_zotero_frame_inner(bytes: &[u8]) -> Result<ZoteroWireFrame, String> {
    if bytes.len() < 8 {
        return Err("Zotero frame header < 8 bytes".to_string());
    }
    let version = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if version != ZOTERO_PROTOCOL_VERSION {
        return Err(format!("Unsupported Zotero wire version {}", version));
    }
    let len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if len > 16 * 1024 * 1024 || 8 + len > bytes.len() {
        return Err("Zotero frame payload length out of bounds".to_string());
    }
    let text = String::from_utf8_lossy(&bytes[8..8 + len]);
    let mut cmd_opt: Option<ZoteroCommandKind> = None;
    let mut doc_id = String::new();
    let mut csl_json = String::new();
    let mut rich_text = String::new();
    let mut prefs_xml = String::new();

    for line in text.lines() {
        if let Some(v) = line.strip_prefix("CMD=") {
            cmd_opt = ZoteroCommandKind::from_wire_name(v);
        } else if let Some(v) = line.strip_prefix("DOC=") {
            doc_id = unescape_nl(v);
        } else if let Some(v) = line.strip_prefix("CSL=") {
            csl_json = unescape_nl(v);
        } else if let Some(v) = line.strip_prefix("RICH=") {
            rich_text = unescape_nl(v);
        } else if let Some(v) = line.strip_prefix("PREFS=") {
            prefs_xml = unescape_nl(v);
        }
    }
    let command = cmd_opt.ok_or_else(|| "Unknown or missing Zotero command".to_string())?;
    Ok(ZoteroWireFrame {
        version,
        command,
        doc_id,
        csl_json,
        rich_text,
        prefs_xml,
    })
}

pub fn encode_zotero_response(resp: &ZoteroWireResponse) -> Vec<u8> {
    let payload = format!(
        "OK={}\nSTATUS={}\nFIELDS={}\nPREFS={}",
        if resp.ok { "1" } else { "0" },
        escape_nl(&resp.status),
        resp.field_count,
        escape_nl(&resp.prefs_xml),
    );
    let pb = payload.as_bytes();
    let mut out = Vec::with_capacity(8 + pb.len());
    out.extend_from_slice(&resp.version.to_be_bytes());
    out.extend_from_slice(&(pb.len() as u32).to_be_bytes());
    out.extend_from_slice(pb);
    out
}

pub fn decode_zotero_response(bytes: &[u8]) -> Result<ZoteroWireResponse, ZoteroError> {
    decode_zotero_response_inner(bytes).map_err(ZoteroError::Protocol)
}

fn decode_zotero_response_inner(bytes: &[u8]) -> Result<ZoteroWireResponse, String> {
    if bytes.len() < 8 {
        return Err("Zotero response header < 8 bytes".to_string());
    }
    let version = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if 8 + len > bytes.len() {
        return Err("Truncated Zotero response".to_string());
    }
    let text = String::from_utf8_lossy(&bytes[8..8 + len]);
    let mut ok = false;
    let mut status = String::new();
    let mut field_count = 0usize;
    let mut prefs_xml = String::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("OK=") {
            ok = v == "1";
        } else if let Some(v) = line.strip_prefix("STATUS=") {
            status = unescape_nl(v);
        } else if let Some(v) = line.strip_prefix("FIELDS=") {
            field_count = v.parse::<usize>().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("PREFS=") {
            prefs_xml = unescape_nl(v);
        }
    }
    Ok(ZoteroWireResponse {
        version,
        ok,
        status,
        field_count,
        prefs_xml,
    })
}

fn escape_nl(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescape_nl(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek().copied() {
                Some('n') => {
                    out.push('\n');
                    chars.next();
                    continue;
                }
                Some('r') => {
                    out.push('\r');
                    chars.next();
                    continue;
                }
                Some('\\') => {
                    out.push('\\');
                    chars.next();
                    continue;
                }
                _ => {}
            }
        }
        out.push(c);
    }
    out
}

pub struct ZoteroIntegrationBridge {
    pub custom_properties: BTreeMap<String, String>,
}

impl Default for ZoteroIntegrationBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl ZoteroIntegrationBridge {
    pub fn new() -> Self {
        Self {
            custom_properties: BTreeMap::new(),
        }
    }

    pub fn set_chunked_prefs(&mut self, prefs: &str) {
        let stale: Vec<String> = self
            .custom_properties
            .keys()
            .filter(|k| k.starts_with("ZOTERO_PREF_"))
            .cloned()
            .collect();
        for k in stale {
            self.custom_properties.remove(&k);
        }
        let chars: Vec<char> = prefs.chars().collect();
        for (idx, chunk) in chars.chunks(ZOTERO_PREF_CHUNK_CHARS).enumerate() {
            let s: String = chunk.iter().collect();
            self.custom_properties
                .insert(format!("ZOTERO_PREF_{}", idx + 1), s);
        }
    }

    pub fn get_chunked_prefs(&self) -> String {
        let mut out = String::new();
        let mut idx = 1usize;
        loop {
            let key = format!("ZOTERO_PREF_{}", idx);
            if let Some(part) = self.custom_properties.get(&key) {
                out.push_str(part);
                idx += 1;
            } else {
                break;
            }
        }
        out
    }

    pub fn apply_frame(
        &mut self,
        ws: &mut EngineWorkspace,
        frame: &ZoteroWireFrame,
    ) -> ZoteroWireResponse {
        if !frame.doc_id.is_empty() {
            let _ = ws.switch_to_doc_id(&frame.doc_id);
        }
        let tab = ws.active_tab_mut();
        match frame.command {
            ZoteroCommandKind::SetDocPrefs => {
                self.set_chunked_prefs(&frame.prefs_xml);
            }
            ZoteroCommandKind::AddEditCitation => {
                tab.push_structural_undo("Zotero");
                let instr = format!(" ADDIN ZOTERO_ITEM CSL_CITATION {} ", frame.csl_json.trim());
                let display = if frame.rich_text.is_empty() {
                    "(Citation)".to_string()
                } else {
                    strip_rich_tags(&frame.rich_text)
                };
                let fld = build_zotero_fld_simple(&instr, &frame.rich_text, &display);
                let blk_idx = tab
                    .session
                    .selection
                    .caret()
                    .block_index
                    .min(tab.session.doc.body.blocks.len().saturating_sub(1));
                if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(blk_idx) {
                    p.inlines.push(InlineNode::Opaque(fld));
                    p.recompute_summary_mask();
                }
            }
            ZoteroCommandKind::AddEditBibliography => {
                tab.push_structural_undo("Zotero");
                let instr = format!(
                    " ADDIN ZOTERO_BIBL {} CSL_BIBLIOGRAPHY ",
                    if frame.csl_json.is_empty() {
                        "{}"
                    } else {
                        frame.csl_json.trim()
                    }
                );
                let display = if frame.rich_text.is_empty() {
                    "Bibliography".to_string()
                } else {
                    strip_rich_tags(&frame.rich_text)
                };
                let fld = build_zotero_fld_simple(&instr, &frame.rich_text, &display);
                let mut p = Paragraph::default();
                p.inlines.push(InlineNode::Opaque(fld));
                p.recompute_summary_mask();
                tab.session.doc.body.blocks.push(Block::Paragraph(p));
            }
            ZoteroCommandKind::AddNote => {
                tab.push_structural_undo("Zotero");
                let instr = format!(" ADDIN ZOTERO_NOTE {} ", frame.csl_json.trim());
                let display = strip_rich_tags(&frame.rich_text);
                let fld = build_zotero_fld_simple(&instr, &frame.rich_text, &display);
                let mut p = Paragraph::default();
                p.inlines.push(InlineNode::Opaque(fld));
                p.recompute_summary_mask();
                tab.session.doc.body.blocks.push(Block::Paragraph(p));
            }
            ZoteroCommandKind::Refresh => {
                if !frame.rich_text.is_empty() {
                    tab.push_structural_undo("Zotero");
                    refresh_zotero_fields(&mut tab.session.doc, &frame.rich_text);
                }
            }
            ZoteroCommandKind::RemoveCodes => {
                tab.push_structural_undo("Zotero");
                unlink_all_zotero_fields(&mut tab.session.doc);
                self.set_chunked_prefs("");
            }
        }

        let cnt = count_zotero_fields(&tab.session.doc);
        ZoteroWireResponse {
            version: ZOTERO_PROTOCOL_VERSION,
            ok: true,
            status: format!("executed {}", frame.command.wire_name()),
            field_count: cnt,
            prefs_xml: self.get_chunked_prefs(),
        }
    }
}

pub fn serve_zotero_once_on_listener(
    listener: &TcpListener,
    bridge: &mut ZoteroIntegrationBridge,
    ws: &mut EngineWorkspace,
) -> Result<ZoteroWireResponse, ZoteroError> {
    let (mut stream, peer) = listener
        .accept()
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    if !is_strict_loopback(peer.ip()) {
        return Err(ZoteroError::Protocol(format!(
            "Rejected non-loopback Zotero peer {}",
            peer
        )));
    }
    handle_zotero_stream(&mut stream, bridge, ws)
}

pub fn send_zotero_client_frame(
    addr: &str,
    frame: &ZoteroWireFrame,
) -> Result<ZoteroWireResponse, ZoteroError> {
    let mut stream = TcpStream::connect(addr).map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    let wire = encode_zotero_frame(frame);
    stream
        .write_all(&wire)
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    stream
        .flush()
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;

    let mut hdr = [0u8; 8];
    stream
        .read_exact(&mut hdr)
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    let len = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    let mut full = Vec::with_capacity(8 + len);
    full.extend_from_slice(&hdr);
    let mut body = vec![0u8; len];
    stream
        .read_exact(&mut body)
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    full.extend_from_slice(&body);
    decode_zotero_response(&full)
}

pub fn handle_zotero_rw<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    bridge: &mut ZoteroIntegrationBridge,
    ws: &mut EngineWorkspace,
) -> Result<ZoteroWireResponse, ZoteroError> {
    let mut hdr = [0u8; 8];
    reader
        .read_exact(&mut hdr)
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    let len = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    if len > 16 * 1024 * 1024 {
        return Err(ZoteroError::Protocol(
            "Zotero frame exceeds 16 MiB cap".to_string(),
        ));
    }
    let mut full = Vec::with_capacity(8 + len);
    full.extend_from_slice(&hdr);
    let mut body = vec![0u8; len];
    reader
        .read_exact(&mut body)
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    full.extend_from_slice(&body);

    let frame = decode_zotero_frame(&full)?;
    let resp = bridge.apply_frame(ws, &frame);
    let out = encode_zotero_response(&resp);
    writer
        .write_all(&out)
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    writer
        .flush()
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    Ok(resp)
}

fn handle_zotero_stream(
    stream: &mut TcpStream,
    bridge: &mut ZoteroIntegrationBridge,
    ws: &mut EngineWorkspace,
) -> Result<ZoteroWireResponse, ZoteroError> {
    let mut reader = stream
        .try_clone()
        .map_err(|e| ZoteroError::Protocol(e.to_string()))?;
    handle_zotero_rw(&mut reader, stream, bridge, ws)
}

pub fn is_strict_loopback(ip: IpAddr) -> bool {
    ip.is_loopback()
}

fn build_zotero_fld_simple(instr: &str, rich: &str, fallback_plain: &str) -> XmlElement {
    let mut fld = XmlElement::new("w:fldSimple");
    fld.set_attr("w:instr", instr);
    let segments = parse_rich_citation_runs(if rich.is_empty() {
        fallback_plain
    } else {
        rich
    });
    for (txt, bold, italic) in segments {
        let mut r = XmlElement::new("w:r");
        if bold || italic {
            let mut rpr = XmlElement::new("w:rPr");
            if bold {
                rpr.children.push(XmlNode::Element(XmlElement::new("w:b")));
            }
            if italic {
                rpr.children.push(XmlNode::Element(XmlElement::new("w:i")));
            }
            r.children.push(XmlNode::Element(rpr));
        }
        let mut t = XmlElement::new("w:t");
        t.set_attr("xml:space", "preserve");
        t.children.push(XmlNode::Text(txt));
        r.children.push(XmlNode::Element(t));
        fld.children.push(XmlNode::Element(r));
    }
    fld
}

pub fn parse_rich_citation_runs(src: &str) -> Vec<(String, bool, bool)> {
    let mut out = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut cur = String::new();
    let mut rest = src;

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<i>") {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), bold, italic));
            }
            italic = true;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("</i>") {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), bold, italic));
            }
            italic = false;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("<b>") {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), bold, italic));
            }
            bold = true;
            rest = after;
        } else if let Some(after) = rest.strip_prefix("</b>") {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), bold, italic));
            }
            bold = false;
            rest = after;
        } else {
            let ch = rest.chars().next().unwrap_or(' ');
            cur.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    if !cur.is_empty() {
        out.push((cur, bold, italic));
    }
    out
}

fn strip_rich_tags(s: &str) -> String {
    s.replace("<i>", "")
        .replace("</i>", "")
        .replace("<b>", "")
        .replace("</b>", "")
}

pub fn count_zotero_fields(doc: &docx4_model::WordDocument) -> usize {
    let mut count = 0usize;
    for blk in &doc.body.blocks {
        if let Block::Paragraph(p) = blk {
            for n in &p.inlines {
                if let InlineNode::Opaque(el) = n {
                    if el.local_name() == "fldSimple"
                        && el
                            .attr("w:instr")
                            .map(|s| s.contains("ZOTERO_"))
                            .unwrap_or(false)
                    {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

fn refresh_zotero_fields(doc: &mut docx4_model::WordDocument, updated_rich: &str) {
    for blk in &mut doc.body.blocks {
        if let Block::Paragraph(p) = blk {
            for n in &mut p.inlines {
                if let InlineNode::Opaque(el) = n {
                    if el.local_name() == "fldSimple" {
                        if let Some(instr) = el.attr("w:instr").map(str::to_string) {
                            if instr.contains("ZOTERO_ITEM") {
                                *el = build_zotero_fld_simple(&instr, updated_rich, updated_rich);
                            }
                        }
                    }
                }
            }
            p.recompute_summary_mask();
        }
    }
}

fn unlink_all_zotero_fields(doc: &mut docx4_model::WordDocument) {
    for blk in &mut doc.body.blocks {
        if let Block::Paragraph(p) = blk {
            let mut rebuilt = Vec::with_capacity(p.inlines.len());
            for n in &p.inlines {
                if let InlineNode::Opaque(el) = n {
                    if el.local_name() == "fldSimple"
                        && el
                            .attr("w:instr")
                            .map(|s| s.contains("ZOTERO_"))
                            .unwrap_or(false)
                    {
                        let mut txt = String::new();
                        for r in el.child_elements() {
                            for c in r.child_elements() {
                                if c.local_name() == "t" {
                                    txt.push_str(&c.text_concat());
                                }
                            }
                        }
                        rebuilt.push(InlineNode::Run(Run {
                            attrs: Vec::new(),
                            props: RunProps::default(),
                            items: vec![RunItem::Text(txt)],
                        }));
                        continue;
                    }
                }
                rebuilt.push(n.clone());
            }
            p.inlines = rebuilt;
            p.recompute_summary_mask();
        }
    }
}

pub fn format_fallback_csl_cluster(
    style: &str,
    items: &[crate::csl_processor::CslCiteItem],
) -> String {
    crate::csl_processor::format_csl_citation_cluster(style, items)
}
