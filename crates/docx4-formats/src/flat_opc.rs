// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust bidirectional Flat OPC XML (`pkg:package` / `http://schemas.microsoft.com/office/2006/xmlPackage`)
//! serializer and parser supporting XML parts (`pkg:xmlData`), Base64 binary parts (`pkg:binaryData`),
//! strict path-traversal rejection, and Fail-Closed resource bounds.

use crate::ir::{docx_bytes_to_ir, ir_to_docx_bytes, unpack_zip_entries, IntermediateDoc};
use docx4_crypto::{b64_decode, b64_encode};
use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_xml::{parse_xml_bytes, serialize_element, XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeSet;

const FLAT_OPC_NS: &str = "http://schemas.microsoft.com/office/2006/xmlPackage";

/// Fail-Closed security bounds for Flat OPC XML parsing and serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatOpcLimits {
    pub max_input_bytes: usize,
    pub max_parts: usize,
    pub max_part_decoded_bytes: usize,
    pub max_total_decoded_bytes: usize,
    pub max_xml_depth: usize,
    pub max_xml_elements: usize,
}

impl Default for FlatOpcLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 128 * 1024 * 1024,
            max_parts: 2_048,
            max_part_decoded_bytes: 32 * 1024 * 1024,
            max_total_decoded_bytes: 128 * 1024 * 1024,
            max_xml_depth: 128,
            max_xml_elements: 250_000,
        }
    }
}

/// Error returned when parsing or serializing a Flat OPC XML package fails.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlatOpcError {
    InputTooLarge {
        bytes: usize,
        limit: usize,
    },
    InvalidXml(String),
    InvalidRootElement(String),
    TooManyParts {
        count: usize,
        limit: usize,
    },
    InvalidPartName(String),
    DuplicatePart(String),
    MissingPartPayload(String),
    InvalidBase64(String),
    PartTooLarge {
        part: String,
        bytes: usize,
        limit: usize,
    },
    TotalDecodedTooLarge {
        bytes: usize,
        limit: usize,
    },
    ZipBridge(String),
}

impl std::fmt::Display for FlatOpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge { bytes, limit } => {
                write!(f, "Flat OPC input {} exceeds limit {}", bytes, limit)
            }
            Self::InvalidXml(s) => write!(f, "Flat OPC XML error: {}", s),
            Self::InvalidRootElement(s) => write!(f, "Expected pkg:package root, got {}", s),
            Self::TooManyParts { count, limit } => {
                write!(f, "Flat OPC part count {} exceeds limit {}", count, limit)
            }
            Self::InvalidPartName(p) => write!(f, "Invalid or unsafe Flat OPC part path: {}", p),
            Self::DuplicatePart(p) => write!(f, "Duplicate Flat OPC part: {}", p),
            Self::MissingPartPayload(p) => {
                write!(f, "Flat OPC part missing xmlData/binaryData: {}", p)
            }
            Self::InvalidBase64(p) => write!(f, "Invalid Base64 binaryData in part {}", p),
            Self::PartTooLarge { part, bytes, limit } => {
                write!(f, "Part {} decoded size {} exceeds {}", part, bytes, limit)
            }
            Self::TotalDecodedTooLarge { bytes, limit } => {
                write!(f, "Total decoded bytes {} exceed {}", bytes, limit)
            }
            Self::ZipBridge(s) => write!(f, "Flat OPC ZIP bridge error: {}", s),
        }
    }
}

impl std::error::Error for FlatOpcError {}

/// Payload variant of a single `pkg:part` inside a Flat OPC XML package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlatOpcPartPayload {
    Xml(XmlElement),
    Binary(Vec<u8>),
}

/// Single OPC part stored inside a Flat OPC XML package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatOpcPart {
    pub name: String,
    pub content_type: String,
    pub padding: Option<u32>,
    pub payload: FlatOpcPartPayload,
}

impl FlatOpcPart {
    /// Returns the normalized ZIP archive entry path (stripped of leading `/`).
    pub(crate) fn zip_entry_name(&self) -> &str {
        self.name.trim_start_matches('/')
    }

    /// Returns true if this part carries XML content.
    pub fn is_xml(&self) -> bool {
        matches!(self.payload, FlatOpcPartPayload::Xml(_))
    }
}

/// Complete Flat OPC XML (`pkg:package`) document container.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlatOpcPackage {
    pub prog_id: Option<String>,
    pub parts: Vec<FlatOpcPart>,
}

impl FlatOpcPackage {
    /// Finds a part by normalized path (ignoring any leading `/`).
    pub fn find_part(&self, name: &str) -> Option<&FlatOpcPart> {
        let target = name.trim_start_matches('/');
        self.parts
            .iter()
            .find(|p| p.zip_entry_name().eq_ignore_ascii_case(target))
    }

    /// Counts XML parts and binary parts within the package.
    pub fn part_counts(&self) -> (usize, usize) {
        let xml = self.parts.iter().filter(|p| p.is_xml()).count();
        (xml, self.parts.len().saturating_sub(xml))
    }
}

/// Validates and normalizes a Flat OPC part name, rejecting traversal or illegal characters.
pub fn normalize_flat_opc_part_name(raw: &str) -> Result<String, FlatOpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err(FlatOpcError::InvalidPartName(raw.to_string()));
    }
    if trimmed.contains('\\') || trimmed.contains('\0') || trimmed.contains(':') {
        return Err(FlatOpcError::InvalidPartName(raw.to_string()));
    }
    let clean = trimmed.trim_start_matches('/');
    if clean.is_empty() || clean.ends_with('/') {
        return Err(FlatOpcError::InvalidPartName(raw.to_string()));
    }
    for seg in clean.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(FlatOpcError::InvalidPartName(raw.to_string()));
        }
    }
    Ok(format!("/{}", clean))
}

/// Parses a Flat OPC XML (`pkg:package`) byte buffer into a `FlatOpcPackage` with Fail-Closed bounds.
pub fn parse_flat_opc_package(
    xml_bytes: &[u8],
    limits: FlatOpcLimits,
) -> Result<FlatOpcPackage, FlatOpcError> {
    if xml_bytes.len() > limits.max_input_bytes {
        return Err(FlatOpcError::InputTooLarge {
            bytes: xml_bytes.len(),
            limit: limits.max_input_bytes,
        });
    }
    let xml_lim = XmlLimits {
        max_depth: limits.max_xml_depth,
        max_nodes: limits.max_xml_elements,
        ..XmlLimits::default()
    };

    let doc = parse_xml_bytes(xml_bytes, &xml_lim)
        .map_err(|e| FlatOpcError::InvalidXml(format!("{:?}", e)))?;
    if doc.root.local_name() != "package" {
        return Err(FlatOpcError::InvalidRootElement(doc.root.qname.clone()));
    }

    let mut seen = BTreeSet::new();
    let mut parts = Vec::new();
    let mut total_decoded = 0usize;

    for child in doc.root.child_elements() {
        if child.local_name() != "part" {
            continue;
        }
        if parts.len() >= limits.max_parts {
            return Err(FlatOpcError::TooManyParts {
                count: parts.len() + 1,
                limit: limits.max_parts,
            });
        }
        let part = parse_flat_opc_part(child, limits, &mut total_decoded)?;
        let key = part.zip_entry_name().to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(FlatOpcError::DuplicatePart(part.name));
        }
        parts.push(part);
    }

    Ok(FlatOpcPackage {
        prog_id: Some("Word.Document".to_string()),
        parts,
    })
}

fn parse_flat_opc_part(
    el: &XmlElement,
    limits: FlatOpcLimits,
    total_decoded: &mut usize,
) -> Result<FlatOpcPart, FlatOpcError> {
    let raw_name = el
        .attr("pkg:name")
        .or_else(|| el.attr_by_local("name"))
        .ok_or_else(|| FlatOpcError::InvalidPartName(String::new()))?;
    let name = normalize_flat_opc_part_name(raw_name)?;
    let content_type = el
        .attr("pkg:contentType")
        .or_else(|| el.attr_by_local("contentType"))
        .unwrap_or("application/octet-stream")
        .to_string();
    let padding = el
        .attr("pkg:padding")
        .or_else(|| el.attr_by_local("padding"))
        .and_then(|v| v.parse::<u32>().ok());

    for sub in el.child_elements() {
        match sub.local_name() {
            "xmlData" => {
                let inner = sub
                    .child_elements()
                    .next()
                    .cloned()
                    .ok_or_else(|| FlatOpcError::MissingPartPayload(name.clone()))?;
                let mut est = String::new();
                serialize_element(&inner, &mut est);
                check_decoded_budgets(&name, est.len(), limits, total_decoded)?;
                return Ok(FlatOpcPart {
                    name,
                    content_type,
                    padding,
                    payload: FlatOpcPartPayload::Xml(inner),
                });
            }
            "binaryData" => {
                let raw_b64 = collect_element_text(sub);
                let compact = strip_ascii_ws(&raw_b64);
                let decoded =
                    b64_decode(&compact).map_err(|_| FlatOpcError::InvalidBase64(name.clone()))?;
                check_decoded_budgets(&name, decoded.len(), limits, total_decoded)?;
                return Ok(FlatOpcPart {
                    name,
                    content_type,
                    padding,
                    payload: FlatOpcPartPayload::Binary(decoded),
                });
            }
            _ => {}
        }
    }
    Err(FlatOpcError::MissingPartPayload(name))
}

fn check_decoded_budgets(
    part_name: &str,
    size: usize,
    limits: FlatOpcLimits,
    total_decoded: &mut usize,
) -> Result<(), FlatOpcError> {
    if size > limits.max_part_decoded_bytes {
        return Err(FlatOpcError::PartTooLarge {
            part: part_name.to_string(),
            bytes: size,
            limit: limits.max_part_decoded_bytes,
        });
    }
    let next_total = total_decoded.saturating_add(size);
    if next_total > limits.max_total_decoded_bytes {
        return Err(FlatOpcError::TotalDecodedTooLarge {
            bytes: next_total,
            limit: limits.max_total_decoded_bytes,
        });
    }
    *total_decoded = next_total;
    Ok(())
}

fn collect_element_text(el: &XmlElement) -> String {
    let mut out = String::new();
    for node in &el.children {
        if let XmlNode::Text(t) = node {
            out.push_str(t);
        }
    }
    out
}

fn strip_ascii_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if !ch.is_ascii_whitespace() {
            out.push(ch);
        }
    }
    out
}

/// Formats Base64 text wrapped at 76 columns per RFC 2045 / MS-OPC conventions.
pub(crate) fn wrap_base64_76(bytes: &[u8]) -> String {
    let b64 = b64_encode(bytes);
    if b64.len() <= 76 {
        return b64;
    }
    let mut out = String::with_capacity(b64.len() + (b64.len() / 76) + 2);
    let raw = b64.as_bytes();
    let mut pos = 0usize;
    while pos < raw.len() {
        if pos > 0 {
            out.push('\n');
        }
        let end = (pos + 76).min(raw.len());
        out.push_str(&b64[pos..end]);
        pos = end;
    }
    out
}

/// Serializes a `FlatOpcPackage` into canonical Flat OPC XML bytes (`pkg:package`).
pub fn serialize_flat_opc_package(pkg: &FlatOpcPackage) -> Vec<u8> {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    if let Some(pid) = &pkg.prog_id {
        out.push_str(&format!(
            "<?mso-application progid=\"{}\"?>\n",
            escape_attr(pid)
        ));
    }
    out.push_str(&format!("<pkg:package xmlns:pkg=\"{}\">\n", FLAT_OPC_NS));
    for part in &pkg.parts {
        serialize_flat_opc_part(&mut out, part);
    }
    out.push_str("</pkg:package>\n");
    out.into_bytes()
}

fn serialize_flat_opc_part(out: &mut String, part: &FlatOpcPart) {
    out.push_str(&format!(
        "  <pkg:part pkg:name=\"{}\" pkg:contentType=\"{}\"",
        escape_attr(&part.name),
        escape_attr(&part.content_type)
    ));
    if let Some(pad) = part.padding {
        out.push_str(&format!(" pkg:padding=\"{}\"", pad));
    }
    out.push_str(">\n");
    match &part.payload {
        FlatOpcPartPayload::Xml(el) => {
            out.push_str("    <pkg:xmlData>\n      ");
            serialize_element(el, out);
            out.push_str("\n    </pkg:xmlData>\n");
        }
        FlatOpcPartPayload::Binary(bytes) => {
            out.push_str("    <pkg:binaryData>");
            out.push_str(&wrap_base64_76(bytes));
            out.push_str("</pkg:binaryData>\n");
        }
    }
    out.push_str("  </pkg:part>\n");
}

/// Converts a `.docx` ZIP package into a structured `FlatOpcPackage` and canonical XML bytes.
pub fn docx_bytes_to_flat_opc_xml(
    docx_bytes: &[u8],
    limits: FlatOpcLimits,
) -> Result<Vec<u8>, FlatOpcError> {
    let pkg = docx_bytes_to_flat_opc_package(docx_bytes, limits)?;
    Ok(serialize_flat_opc_package(&pkg))
}

/// Unpacks a `.docx` ZIP package into a structured `FlatOpcPackage`.
pub fn docx_bytes_to_flat_opc_package(
    docx_bytes: &[u8],
    limits: FlatOpcLimits,
) -> Result<FlatOpcPackage, FlatOpcError> {
    if docx_bytes.len() > limits.max_input_bytes {
        return Err(FlatOpcError::InputTooLarge {
            bytes: docx_bytes.len(),
            limit: limits.max_input_bytes,
        });
    }
    let entries =
        unpack_zip_entries(docx_bytes).map_err(|e| FlatOpcError::ZipBridge(e.to_string()))?;
    let opc = OpcPackage::open(docx_bytes, &PackageLimits::word_reader_compatible())
        .map_err(|e| FlatOpcError::ZipBridge(format!("{:?}", e)))?;
    let xml_lim = XmlLimits {
        max_depth: limits.max_xml_depth,
        max_nodes: limits.max_xml_elements,
        ..XmlLimits::default()
    };

    let mut parts = Vec::new();
    let mut total_decoded = 0usize;
    for (entry_name, data) in entries {
        if entry_name == "[Content_Types].xml" {
            continue;
        }
        if parts.len() >= limits.max_parts {
            return Err(FlatOpcError::TooManyParts {
                count: parts.len() + 1,
                limit: limits.max_parts,
            });
        }
        let norm_name = normalize_flat_opc_part_name(&entry_name)?;
        check_decoded_budgets(&norm_name, data.len(), limits, &mut total_decoded)?;
        let content_type = resolve_part_content_type(&opc, &entry_name);
        let is_xml_ct = is_xml_content_type(&content_type)
            || entry_name.ends_with(".xml")
            || entry_name.ends_with(".rels");
        let payload = if is_xml_ct {
            match parse_xml_bytes(&data, &xml_lim) {
                Ok(parsed) => FlatOpcPartPayload::Xml(parsed.root),
                Err(_) => FlatOpcPartPayload::Binary(data),
            }
        } else {
            FlatOpcPartPayload::Binary(data)
        };
        parts.push(FlatOpcPart {
            name: norm_name,
            content_type,
            padding: None,
            payload,
        });
    }
    Ok(FlatOpcPackage {
        prog_id: Some("Word.Document".to_string()),
        parts,
    })
}

fn resolve_part_content_type(opc: &OpcPackage, entry_name: &str) -> String {
    if let Some(ct) = opc
        .content_types
        .as_ref()
        .and_then(|c| c.mime_for_part(entry_name))
    {
        return ct.to_string();
    }
    infer_mime_from_extension(entry_name).to_string()
}

fn infer_mime_from_extension(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "rels" => "application/vnd.openxmlformats-package.relationships+xml",
        "xml" => "application/xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn is_xml_content_type(ct: &str) -> bool {
    let lower = ct.to_ascii_lowercase();
    lower.ends_with("+xml") || lower == "application/xml" || lower == "text/xml"
}

/// Converts a Flat OPC XML (`pkg:package`) byte buffer into a validated `.docx` ZIP package.
pub fn flat_opc_xml_to_docx_bytes(
    flat_opc_bytes: &[u8],
    limits: FlatOpcLimits,
) -> Result<Vec<u8>, FlatOpcError> {
    let pkg = parse_flat_opc_package(flat_opc_bytes, limits)?;
    flat_opc_package_to_docx_bytes(&pkg)
}

/// Packs a parsed `FlatOpcPackage` into a `.docx` ZIP archive with synthesized `[Content_Types].xml`.
pub fn flat_opc_package_to_docx_bytes(pkg: &FlatOpcPackage) -> Result<Vec<u8>, FlatOpcError> {
    if pkg.parts.is_empty() {
        return Err(FlatOpcError::MissingPartPayload(
            "package has zero parts".to_string(),
        ));
    }
    let mut zip_parts: Vec<(String, Vec<u8>, bool)> = Vec::with_capacity(pkg.parts.len() + 1);
    let mut overrides: Vec<(&str, &str)> = Vec::new();
    let mut has_ct = false;

    for part in &pkg.parts {
        let entry_name = part.zip_entry_name().to_string();
        if entry_name == "[Content_Types].xml" {
            has_ct = true;
        }
        let (data, compress) = match &part.payload {
            FlatOpcPartPayload::Xml(el) => {
                let mut s =
                    String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
                serialize_element(el, &mut s);
                (s.into_bytes(), true)
            }
            FlatOpcPartPayload::Binary(raw) => (raw.clone(), false),
        };
        if !entry_name.ends_with(".rels") && entry_name != "[Content_Types].xml" {
            overrides.push((&part.name, &part.content_type));
        }
        zip_parts.push((entry_name, data, compress));
    }

    if !has_ct {
        let ct_xml = synthesize_content_types_xml(&overrides);
        zip_parts.insert(
            0,
            ("[Content_Types].xml".to_string(), ct_xml.into_bytes(), true),
        );
    }

    let zip_bytes = build_zip_from_named_parts(&zip_parts);
    let _verified = OpcPackage::open(&zip_bytes, &PackageLimits::word_reader_compatible())
        .map_err(|e| FlatOpcError::ZipBridge(format!("{:?}", e)))?;
    Ok(zip_bytes)
}

fn synthesize_content_types_xml(overrides: &[(&str, &str)]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n  <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n  <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n  <Default Extension=\"png\" ContentType=\"image/png\"/>\n  <Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\n  <Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>\n  <Default Extension=\"gif\" ContentType=\"image/gif\"/>\n  <Default Extension=\"bmp\" ContentType=\"image/bmp\"/>\n  <Default Extension=\"emf\" ContentType=\"image/x-emf\"/>\n  <Default Extension=\"wmf\" ContentType=\"image/x-wmf\"/>\n",
    );
    for &(part_name, mime) in overrides {
        s.push_str(&format!(
            "  <Override PartName=\"{}\" ContentType=\"{}\"/>\n",
            escape_attr(part_name),
            escape_attr(mime)
        ));
    }
    s.push_str("</Types>");
    s
}

/// Converts an `IntermediateDoc` directly to Flat OPC XML bytes via `.docx` packaging.
pub fn ir_to_flat_opc_xml(
    ir: &IntermediateDoc,
    limits: FlatOpcLimits,
) -> Result<Vec<u8>, FlatOpcError> {
    let docx = ir_to_docx_bytes(ir).map_err(|e| FlatOpcError::ZipBridge(e.to_string()))?;
    docx_bytes_to_flat_opc_xml(&docx, limits)
}

/// Parses Flat OPC XML bytes directly into an `IntermediateDoc`.
pub fn flat_opc_xml_to_ir(
    flat_opc_bytes: &[u8],
    limits: FlatOpcLimits,
) -> Result<IntermediateDoc, FlatOpcError> {
    let docx = flat_opc_xml_to_docx_bytes(flat_opc_bytes, limits)?;
    docx_bytes_to_ir(&docx).map_err(|e| FlatOpcError::ZipBridge(e.to_string()))
}

fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}
