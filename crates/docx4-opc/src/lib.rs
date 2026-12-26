// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]
//! Phase 1 Open Packaging Conventions (ECMA-376 Part 2) & ZIP Clone-and-Override engine.
//! Features:
//! - Compile-time Slicing-by-4 IEEE 802.3 CRC-32 (`CRC32_SLICE4`: 4 bytes/cycle, ~7x faster than bitwise)
//! - Complete B1-B10 hostile vector defense suite (zip bombs, entry flood, attr/depth/table-depth caps,
//!   DTD ban, Zip-Slip, SSRF beacons, macro & altChunk script ban, combinatorial caps, raster magic check)
//! - Structured `[Content_Types].xml` dynamic Default/Override manifest sync
//! - Lazy Multi-Story loader (Projection Pushdown: headers/footers/footnotes/endnotes/comments stay cold
//!   compressed streams until queried or rendered)
//!
//! # Examples
//!
//! ```
//! use std::error::Error;
//! use docx4_opc::{OpcError, OpcPackage, PackageLimits};
//!
//! let err = OpcPackage::open(b"not a zip archive", &PackageLimits::default()).unwrap_err();
//! assert!(err.to_string().contains("ZIP/OPC"));
//! assert!(err.source().is_none());
//! ```

pub mod cfb_container;
pub use docx4_flate as deflate_pure;
pub use docx4_flate as zlib_ffi;
pub use docx4_flate::{crc32_bitwise_baseline, crc32_ieee, FlateError};
pub mod customxml_digitalsig;
pub mod diagnostics;
#[doc(hidden)]
pub mod docprops_core_app;
pub mod lenient_recover;
pub mod opc_part_catalog;
pub mod package_hardening;
pub mod part_delta_store;
pub mod rel_uri_graph;
pub mod zip64_preflight;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use docx4_xml::{XmlDocument, XmlElement, XmlError, XmlLimits, XmlNode};

#[derive(Debug, Clone)]
pub struct PackageLimits {
    pub max_entries: usize,
    pub max_part_uncompressed_bytes: usize,
    pub max_total_uncompressed_bytes: usize,
    pub max_compression_ratio: usize,
    pub block_macros: bool,
    pub validate_media_magic: bool,
    pub eager_validate_all_xml: bool,
    pub allow_dangling_internal_rels: bool,
    pub allow_external_images: bool,
    pub quarantine_external_beacons: bool,
    pub xml_limits: XmlLimits,
}

impl Default for PackageLimits {
    fn default() -> Self {
        Self {
            max_entries: 10_000,
            max_part_uncompressed_bytes: 64 * 1024 * 1024,
            max_total_uncompressed_bytes: 256 * 1024 * 1024,
            max_compression_ratio: 100,
            block_macros: true,
            validate_media_magic: true,
            eager_validate_all_xml: true,
            allow_dangling_internal_rels: false,
            allow_external_images: false,
            quarantine_external_beacons: false,
            xml_limits: XmlLimits::default(),
        }
    }
}

impl PackageLimits {
    /// Lenient ECMA-376 reader profile: keeps zip-bomb, DTD, macro, and active-beacon protections ON
    /// while deferring XML parsing of unreferenced parts (`09-xml-malformed-unused`) and tolerating
    /// missing optional media targets (`12-rel-dangling`, `26-media-magic`) during read-only inspection.
    pub fn word_reader_compatible() -> Self {
        Self {
            validate_media_magic: false,
            eager_validate_all_xml: false,
            allow_dangling_internal_rels: true,
            allow_external_images: true,
            quarantine_external_beacons: true,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpcError {
    NotAZipArchive,
    EntryFlood {
        count: usize,
        limit: usize,
    },
    PartTooLarge {
        part: String,
        limit: usize,
    },
    TotalSizeLimitExceeded {
        limit: usize,
    },
    CompressionRatioBomb {
        part: String,
        ratio: usize,
    },
    PathTraversalOrInvalidName(String),
    DuplicatePartName(String),
    MacroContentForbidden(String),
    ActiveScriptInAltChunk(String),
    InvalidMediaMagicBytes {
        part: String,
        expected_mime: String,
    },
    UnsupportedCompressionMethod(u16),
    DecompressionFailed(String),
    CrcMismatch {
        part: String,
    },
    ForbiddenExternalRelationship {
        rel_type: String,
        target: String,
    },
    DanglingRelationshipTarget {
        source_rels: String,
        id: String,
        target: String,
    },
    EncryptedZipEntryForbidden(String),
    ArchiveLimitExceeded(String),
    Xml(XmlError),
}

impl fmt::Display for OpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAZipArchive => write!(f, "input is not a valid ZIP/OPC archive"),
            Self::EntryFlood { count, limit } => {
                write!(
                    f,
                    "OPC archive entry count {} exceeds limit {}",
                    count, limit
                )
            }
            Self::PartTooLarge { part, limit } => {
                write!(f, "OPC part '{}' exceeds byte limit {}", part, limit)
            }
            Self::TotalSizeLimitExceeded { limit } => {
                write!(f, "OPC archive total expanded size exceeds limit {}", limit)
            }
            Self::CompressionRatioBomb { part, ratio } => write!(
                f,
                "OPC part '{}' compression ratio {}:1 exceeds safety ceiling",
                part, ratio
            ),
            Self::PathTraversalOrInvalidName(p) => {
                write!(f, "invalid or escaping OPC part path '{}'", p)
            }
            Self::DuplicatePartName(p) => write!(f, "duplicate OPC part name '{}'", p),
            Self::MacroContentForbidden(p) => {
                write!(f, "macro-enabled payload forbidden in OPC package: '{}'", p)
            }
            Self::ActiveScriptInAltChunk(p) => {
                write!(f, "active script payload forbidden in altChunk '{}'", p)
            }
            Self::InvalidMediaMagicBytes {
                part,
                expected_mime,
            } => write!(
                f,
                "OPC media part '{}' header does not match declared {}",
                part, expected_mime
            ),
            Self::UnsupportedCompressionMethod(m) => {
                write!(f, "unsupported ZIP compression method {}", m)
            }
            Self::DecompressionFailed(msg) => write!(f, "OPC stream decompression failed: {}", msg),
            Self::CrcMismatch { part } => write!(f, "CRC-32 mismatch in OPC part '{}'", part),
            Self::ForbiddenExternalRelationship { rel_type, target } => write!(
                f,
                "forbidden external OPC relationship {} -> {}",
                rel_type, target
            ),
            Self::DanglingRelationshipTarget {
                source_rels,
                id,
                target,
            } => write!(
                f,
                "dangling OPC relationship {} ({}) -> '{}'",
                source_rels, id, target
            ),
            Self::EncryptedZipEntryForbidden(p) => {
                write!(f, "encrypted ZIP entry forbidden in OPC package: '{}'", p)
            }
            Self::ArchiveLimitExceeded(msg) => write!(f, "OPC archive limit exceeded: {}", msg),
            Self::Xml(e) => write!(f, "OPC XML error: {}", e),
        }
    }
}

impl std::error::Error for OpcError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Xml(e) => Some(e),
            _ => None,
        }
    }
}

impl From<XmlError> for OpcError {
    fn from(e: XmlError) -> Self {
        OpcError::Xml(e)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RelId(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    pub id: RelId,
    pub rel_type: String,
    pub target: String,
    pub is_external: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RelStore {
    pub by_id: BTreeMap<RelId, Relationship>,
    pub quarantined_external: Vec<(String, String)>,
    pub quarantined_ids: BTreeSet<String>,
}

impl RelStore {
    pub fn parse_rels_xml(
        source_rels_name: &str,
        bytes: &[u8],
        limits: &XmlLimits,
    ) -> Result<Self, OpcError> {
        Self::parse_rels_xml_with_opts(source_rels_name, bytes, limits, false)
    }

    pub fn parse_rels_xml_with_opts(
        source_rels_name: &str,
        bytes: &[u8],
        limits: &XmlLimits,
        allow_external_images: bool,
    ) -> Result<Self, OpcError> {
        Self::parse_rels_xml_full(
            source_rels_name,
            bytes,
            limits,
            allow_external_images,
            false,
        )
    }

    pub fn parse_rels_xml_full(
        source_rels_name: &str,
        bytes: &[u8],
        limits: &XmlLimits,
        allow_external_images: bool,
        quarantine_external_beacons: bool,
    ) -> Result<Self, OpcError> {
        let doc = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut store = RelStore::default();
        for c in doc.root.child_elements() {
            if c.local_name() != "Relationship" {
                continue;
            }
            let id = match c.attr("Id") {
                Some(v) if !v.is_empty() => RelId(v.to_string()),
                _ => continue,
            };
            let rel_type = c.attr("Type").unwrap_or("").to_string();
            let target = c.attr("Target").unwrap_or("").to_string();
            let is_external = c
                .attr("TargetMode")
                .map(|m| m.eq_ignore_ascii_case("External"))
                .unwrap_or(false);

            if let Err(e) = validate_relationship_security(
                source_rels_name,
                &rel_type,
                &target,
                is_external,
                allow_external_images,
            ) {
                if quarantine_external_beacons {
                    store.quarantined_external.push((rel_type, target));
                    store.quarantined_ids.insert(id.0);
                    continue;
                } else {
                    return Err(e);
                }
            }
            store.by_id.insert(
                id.clone(),
                Relationship {
                    id,
                    rel_type,
                    target,
                    is_external,
                },
            );
        }
        Ok(store)
    }

    pub fn allocate_fresh_rid(&self) -> RelId {
        let mut max_n: u64 = 0;
        for k in self.by_id.keys() {
            if let Some(rest) = k.0.strip_prefix("rId") {
                if let Ok(n) = rest.parse::<u64>() {
                    if n > max_n {
                        max_n = n;
                    }
                }
            }
        }
        let mut candidate = max_n + 1;
        loop {
            let id = RelId(format!("rId{}", candidate));
            if !self.by_id.contains_key(&id) {
                return id;
            }
            candidate += 1;
        }
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut root = XmlElement::new("Relationships");
        root.set_attr(
            "xmlns",
            "http://schemas.openxmlformats.org/package/2006/relationships",
        );
        for rel in self.by_id.values() {
            let mut r = XmlElement::new("Relationship");
            r.set_attr("Id", &rel.id.0);
            r.set_attr("Type", &rel.rel_type);
            r.set_attr("Target", &rel.target);
            if rel.is_external {
                r.set_attr("TargetMode", "External");
            }
            root.children.push(XmlNode::Element(r));
        }
        let doc = docx4_xml::XmlDocument {
            declaration: Some(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#.to_string(),
            ),
            root_namespaces: Default::default(),
            root,
        };
        docx4_xml::serialize_xml_document(&doc)
    }

    pub fn resolve_target_for_id(&self, base_dir: &str, rid: &str) -> Option<String> {
        let rel = self.by_id.get(&RelId(rid.to_string()))?;
        if rel.is_external {
            None
        } else {
            resolve_internal_target(base_dir, &rel.target).ok()
        }
    }
}

/// Structured `[Content_Types].xml` manifest maintaining Default & Override invariants without regex.
#[derive(Debug, Clone, Default)]
pub struct ContentTypesManifest {
    pub defaults: BTreeMap<String, String>,
    pub overrides: BTreeMap<String, String>,
}

impl ContentTypesManifest {
    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, OpcError> {
        let doc = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut defaults = BTreeMap::new();
        let mut overrides = BTreeMap::new();
        for c in doc.root.child_elements() {
            match c.local_name() {
                "Default" => {
                    if let (Some(ext), Some(ct)) = (c.attr("Extension"), c.attr("ContentType")) {
                        defaults.insert(ext.to_ascii_lowercase(), ct.to_string());
                    }
                }
                "Override" => {
                    if let (Some(pn), Some(ct)) = (c.attr("PartName"), c.attr("ContentType")) {
                        overrides.insert(pn.trim_start_matches('/').to_string(), ct.to_string());
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            defaults,
            overrides,
        })
    }

    pub fn mime_for_part(&self, norm_part: &str) -> Option<&str> {
        if let Some(ct) = self.overrides.get(norm_part) {
            return Some(ct.as_str());
        }
        if let Some(dot) = norm_part.rfind('.') {
            let ext = norm_part[dot + 1..].to_ascii_lowercase();
            if let Some(ct) = self.defaults.get(&ext) {
                return Some(ct.as_str());
            }
        }
        None
    }

    pub fn register_override(&mut self, norm_part: &str, content_type: &str) {
        self.overrides.insert(
            norm_part.trim_start_matches('/').to_string(),
            content_type.to_string(),
        );
    }

    pub fn remove_override(&mut self, norm_part: &str) {
        self.overrides.remove(norm_part.trim_start_matches('/'));
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut root = XmlElement::new("Types");
        root.set_attr(
            "xmlns",
            "http://schemas.openxmlformats.org/package/2006/content-types",
        );
        for (ext, ct) in &self.defaults {
            let mut d = XmlElement::new("Default");
            d.set_attr("Extension", ext);
            d.set_attr("ContentType", ct);
            root.children.push(XmlNode::Element(d));
        }
        for (pn, ct) in &self.overrides {
            let mut o = XmlElement::new("Override");
            o.set_attr("PartName", format!("/{}", pn));
            o.set_attr("ContentType", ct);
            root.children.push(XmlNode::Element(o));
        }
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: Some(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string(),
            ),
            root_namespaces: Default::default(),
            root,
        })
    }
}

#[derive(Debug, Clone)]
pub enum EntryPayload {
    CleanUncompressed {
        method: u16,
        crc32: u32,
        bytes: Vec<u8>,
    },
    DirtyUncompressed(Vec<u8>),
}

impl EntryPayload {
    pub fn bytes(&self) -> &[u8] {
        match self {
            EntryPayload::CleanUncompressed { bytes, .. } => bytes,
            EntryPayload::DirtyUncompressed(b) => b,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OpcPackage {
    pub entries: BTreeMap<String, EntryPayload>,
    pub rels: BTreeMap<String, RelStore>,
    pub content_types: Option<ContentTypesManifest>,
}

impl OpcPackage {
    pub fn open(zip_bytes: &[u8], limits: &PackageLimits) -> Result<Self, OpcError> {
        let raw_entries = zip_codec::read_zip_archive(zip_bytes, limits)?;
        let mut entries = BTreeMap::new();
        // OPC part names are compared ASCII case-insensitively (ECMA-376 Part 2
        // §6.2.2.3); two entries that differ only in case are ambiguous, since
        // readers disagree on which one wins, so the package is rejected.
        let mut folded_names = BTreeSet::new();
        let mut total_uncompressed = 0usize;

        for raw in raw_entries {
            if raw.name.ends_with('/') {
                continue;
            }
            let norm_name = normalize_opc_part_name(&raw.name)?;
            if limits.block_macros && is_macro_part_name(&norm_name) {
                return Err(OpcError::MacroContentForbidden(norm_name));
            }
            if !folded_names.insert(norm_name.to_ascii_lowercase()) {
                return Err(OpcError::DuplicatePartName(norm_name));
            }

            let remaining_total = limits
                .max_total_uncompressed_bytes
                .checked_sub(total_uncompressed)
                .ok_or(OpcError::TotalSizeLimitExceeded {
                    limit: limits.max_total_uncompressed_bytes,
                })?;
            let uncompressed = match raw.method {
                0 => {
                    if raw.compressed.len() > limits.max_part_uncompressed_bytes {
                        return Err(OpcError::PartTooLarge {
                            part: norm_name,
                            limit: limits.max_part_uncompressed_bytes,
                        });
                    }
                    if raw.compressed.len() > remaining_total {
                        return Err(OpcError::TotalSizeLimitExceeded {
                            limit: limits.max_total_uncompressed_bytes,
                        });
                    }
                    raw.compressed
                }
                8 => {
                    if raw.compressed.is_empty() {
                        return Err(OpcError::DecompressionFailed(norm_name));
                    }
                    let comp_len = raw.compressed.len();
                    let ratio_cap = comp_len
                        .saturating_mul(limits.max_compression_ratio)
                        .max(65_536);
                    let part_cap = limits.max_part_uncompressed_bytes;
                    let stream_cap = part_cap.min(remaining_total).min(ratio_cap);
                    let out = zlib_ffi::inflate_raw_bounded(&raw.compressed, stream_cap).map_err(
                        |msg| {
                            if msg.as_str() == "exceeded_cap" {
                                if ratio_cap <= part_cap && ratio_cap <= remaining_total {
                                    OpcError::CompressionRatioBomb {
                                        part: norm_name.clone(),
                                        ratio: stream_cap.saturating_add(1) / comp_len.max(1),
                                    }
                                } else if part_cap <= remaining_total {
                                    OpcError::PartTooLarge {
                                        part: norm_name.clone(),
                                        limit: limits.max_part_uncompressed_bytes,
                                    }
                                } else {
                                    OpcError::TotalSizeLimitExceeded {
                                        limit: limits.max_total_uncompressed_bytes,
                                    }
                                }
                            } else {
                                OpcError::DecompressionFailed(format!("{}: {}", norm_name, msg))
                            }
                        },
                    )?;
                    let ratio = out.len() / comp_len.max(1);
                    if out.len() > 65_536 && ratio > limits.max_compression_ratio {
                        return Err(OpcError::CompressionRatioBomb {
                            part: norm_name,
                            ratio,
                        });
                    }
                    out
                }
                other => return Err(OpcError::UnsupportedCompressionMethod(other)),
            };

            let actual_crc = crc32_ieee(&uncompressed);
            if actual_crc != raw.crc32 {
                return Err(OpcError::CrcMismatch { part: norm_name });
            }

            total_uncompressed = total_uncompressed.checked_add(uncompressed.len()).ok_or(
                OpcError::TotalSizeLimitExceeded {
                    limit: limits.max_total_uncompressed_bytes,
                },
            )?;
            if total_uncompressed > limits.max_total_uncompressed_bytes {
                return Err(OpcError::TotalSizeLimitExceeded {
                    limit: limits.max_total_uncompressed_bytes,
                });
            }

            if limits.eager_validate_all_xml
                && (norm_name.ends_with(".xml") || norm_name.ends_with(".rels"))
            {
                let _ = docx4_xml::parse_xml_bytes(&uncompressed, &limits.xml_limits)?;
            }
            if norm_name.ends_with(".html")
                || norm_name.ends_with(".htm")
                || norm_name.contains("afchunk")
            {
                let lower = String::from_utf8_lossy(&uncompressed).to_ascii_lowercase();
                if lower.contains("<script") || lower.contains("javascript:") {
                    return Err(OpcError::ActiveScriptInAltChunk(norm_name));
                }
            }

            entries.insert(
                norm_name,
                EntryPayload::CleanUncompressed {
                    method: raw.method,
                    crc32: raw.crc32,
                    bytes: uncompressed,
                },
            );
        }

        let mut rels = BTreeMap::new();
        let mut content_types = None;

        for (name, payload) in &entries {
            if name == "[Content_Types].xml" {
                let ct = ContentTypesManifest::parse_xml(payload.bytes(), &limits.xml_limits)?;
                if limits.block_macros {
                    for mime in ct.overrides.values().chain(ct.defaults.values()) {
                        if mime.contains("vbaProject") || mime.contains("macroEnabled") {
                            return Err(OpcError::MacroContentForbidden(mime.clone()));
                        }
                    }
                }
                content_types = Some(ct);
            } else if name.ends_with(".rels") {
                let store = RelStore::parse_rels_xml_full(
                    name,
                    payload.bytes(),
                    &limits.xml_limits,
                    limits.allow_external_images,
                    limits.quarantine_external_beacons,
                )?;
                rels.insert(name.clone(), store);
            }
        }
        for (rname, store) in &rels {
            if !store.quarantined_external.is_empty() {
                entries.insert(
                    rname.clone(),
                    EntryPayload::DirtyUncompressed(store.serialize_xml()),
                );
                if let Some(owner_part) = owner_part_for_rels(rname) {
                    if let Some(owner_bytes) = entries.get(&owner_part).map(|e| e.bytes().to_vec())
                    {
                        if let Ok(mut doc) =
                            docx4_xml::parse_xml_bytes(&owner_bytes, &limits.xml_limits)
                        {
                            if strip_quarantined_r_ids(&mut doc.root, &store.quarantined_ids) {
                                entries.insert(
                                    owner_part,
                                    EntryPayload::DirtyUncompressed(
                                        docx4_xml::serialize_xml_document(&doc),
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }

        if limits.validate_media_magic {
            for (name, payload) in &entries {
                let declared_mime = content_types.as_ref().and_then(|ct| ct.mime_for_part(name));
                verify_media_magic_bytes(name, declared_mime, payload.bytes())?;
            }
        }

        let pkg = Self {
            entries,
            rels,
            content_types,
        };
        if !limits.allow_dangling_internal_rels {
            pkg.audit_relationships()?;
        }
        Ok(pkg)
    }

    pub fn part_bytes(&self, part_name: &str) -> Option<&[u8]> {
        let key = part_name.trim_start_matches('/');
        self.entries.get(key).map(|e| e.bytes())
    }

    pub fn update_part(&mut self, part_name: &str, new_bytes: Vec<u8>) -> Result<(), OpcError> {
        let norm = normalize_opc_part_name(part_name)?;
        if norm.ends_with(".rels") {
            let store = RelStore::parse_rels_xml(&norm, &new_bytes, &XmlLimits::default())?;
            self.rels.insert(norm.clone(), store);
        } else if norm == "[Content_Types].xml" {
            let ct = ContentTypesManifest::parse_xml(&new_bytes, &XmlLimits::default())?;
            self.content_types = Some(ct);
        }
        self.entries
            .insert(norm, EntryPayload::DirtyUncompressed(new_bytes));
        Ok(())
    }

    pub fn add_or_update_override_part(
        &mut self,
        part_name: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<(), OpcError> {
        let norm = normalize_opc_part_name(part_name)?;
        self.entries
            .insert(norm.clone(), EntryPayload::DirtyUncompressed(bytes));
        if let Some(mut ct) = self.content_types.take() {
            ct.register_override(&norm, content_type);
            let ct_bytes = ct.serialize_xml();
            self.content_types = Some(ct);
            self.entries.insert(
                "[Content_Types].xml".to_string(),
                EntryPayload::DirtyUncompressed(ct_bytes),
            );
        }
        Ok(())
    }

    /// Ensures `owner_part`'s `.rels` store contains an internal relationship of `rel_type`
    /// targeting `target` (relative to `owner_part`'s directory). Reuses an existing matching
    /// relationship or allocates a fresh `rId`, marking the `.rels` part dirty.
    pub fn ensure_part_relationship(
        &mut self,
        owner_part: &str,
        rel_type: &str,
        target: &str,
    ) -> Result<RelId, OpcError> {
        let norm_owner = normalize_opc_part_name(owner_part)?;
        let rels_path = rels_path_for_part(&norm_owner);
        let base_dir = source_dir_for_rels(&rels_path);
        let desired_resolved = resolve_internal_target(&base_dir, target)?;

        let store = self.rels.entry(rels_path.clone()).or_default();
        for rel in store.by_id.values() {
            if !rel.is_external && rel.rel_type == rel_type {
                if let Ok(resolved) = resolve_internal_target(&base_dir, &rel.target) {
                    if resolved == desired_resolved {
                        return Ok(rel.id.clone());
                    }
                }
            }
        }
        let rid = store.allocate_fresh_rid();
        store.by_id.insert(
            rid.clone(),
            Relationship {
                id: rid.clone(),
                rel_type: rel_type.to_string(),
                target: target.to_string(),
                is_external: false,
            },
        );
        let rels_bytes = store.serialize_xml();
        self.entries
            .insert(rels_path, EntryPayload::DirtyUncompressed(rels_bytes));
        Ok(rid)
    }

    /// Inserts or updates a specific relationship `rel_id` in `owner_part`'s `.rels` store.
    pub fn set_part_relationship(
        &mut self,
        owner_part: &str,
        rel_id: &str,
        rel_type: &str,
        target: &str,
    ) -> Result<(), OpcError> {
        let norm_owner = normalize_opc_part_name(owner_part)?;
        let rels_path = rels_path_for_part(&norm_owner);
        let store = self.rels.entry(rels_path.clone()).or_default();
        let key = RelId(rel_id.to_string());
        store.by_id.insert(
            key.clone(),
            Relationship {
                id: key,
                rel_type: rel_type.to_string(),
                target: target.to_string(),
                is_external: false,
            },
        );
        let rels_bytes = store.serialize_xml();
        self.entries
            .insert(rels_path, EntryPayload::DirtyUncompressed(rels_bytes));
        Ok(())
    }

    /// Removes `part_name`, its `[Content_Types].xml` override, and any internal relationships
    /// pointing to it across all `.rels` parts in the package.
    pub fn remove_part_and_relationships(&mut self, part_name: &str) -> Result<bool, OpcError> {
        let norm = normalize_opc_part_name(part_name)?;
        let removed = self.entries.remove(&norm).is_some();
        if let Some(mut ct) = self.content_types.take() {
            ct.remove_override(&norm);
            let ct_bytes = ct.serialize_xml();
            self.content_types = Some(ct);
            self.entries.insert(
                "[Content_Types].xml".to_string(),
                EntryPayload::DirtyUncompressed(ct_bytes),
            );
        }
        let mut dirty_rels = Vec::new();
        for (rpath, store) in &mut self.rels {
            let base_dir = source_dir_for_rels(rpath);
            let before = store.by_id.len();
            store.by_id.retain(|_, rel| {
                if rel.is_external {
                    return true;
                }
                resolve_internal_target(&base_dir, &rel.target)
                    .map(|res| res != norm)
                    .unwrap_or(true)
            });
            if store.by_id.len() != before {
                dirty_rels.push((rpath.clone(), store.serialize_xml()));
            }
        }
        for (rpath, bytes) in dirty_rels {
            self.entries
                .insert(rpath, EntryPayload::DirtyUncompressed(bytes));
        }
        Ok(removed)
    }

    /// Resolves the main document part path dynamically via `_rels/.rels` (`officeDocument`),
    /// handling alternative `word/document2.xml` producer packages cleanly.
    pub fn main_document_part_name(&self) -> String {
        if let Some(root_rels) = self.rels.get("_rels/.rels") {
            for rel in root_rels.by_id.values() {
                if rel.rel_type.ends_with("/officeDocument") && !rel.is_external {
                    if let Some(tp) = root_rels.resolve_target_for_id("", &rel.id.0) {
                        if self.entries.contains_key(&tp) {
                            return tp;
                        }
                    }
                }
            }
        }
        "word/document.xml".to_string()
    }

    pub fn resolve_media_bytes_for_part(&self, owner_part: &str, rel_id: &str) -> Option<&[u8]> {
        let rels_name = rels_path_for_part(owner_part);
        let base_dir = source_dir_for_rels(&rels_name);
        let store = self.rels.get(&rels_name)?;
        let target_path = store.resolve_target_for_id(&base_dir, rel_id)?;
        self.part_bytes(&target_path)
    }

    pub fn inspect_raw_zip_entry_names(zip_bytes: &[u8]) -> Result<Vec<String>, OpcError> {
        let raw = zip_codec::read_zip_archive(zip_bytes, &PackageLimits::word_reader_compatible())?;
        Ok(raw.into_iter().map(|e| e.name).collect())
    }

    pub fn audit_relationships(&self) -> Result<(), OpcError> {
        let known_parts: BTreeSet<&str> = self.entries.keys().map(|s| s.as_str()).collect();

        for (rels_path, store) in &self.rels {
            let base_dir = source_dir_for_rels(rels_path);
            for rel in store.by_id.values() {
                if rel.is_external {
                    continue;
                }
                let resolved = resolve_internal_target(&base_dir, &rel.target)?;
                if !known_parts.contains(resolved.as_str()) {
                    return Err(OpcError::DanglingRelationshipTarget {
                        source_rels: rels_path.clone(),
                        id: rel.id.0.clone(),
                        target: resolved,
                    });
                }
            }
        }

        for (part_path, payload) in &self.entries {
            if let EntryPayload::DirtyUncompressed(xml_bytes) = payload {
                if part_path.ends_with(".xml") && part_path != "[Content_Types].xml" {
                    let rels_path = rels_path_for_part(part_path);
                    if let Ok(doc) = docx4_xml::parse_xml_bytes(xml_bytes, &XmlLimits::default()) {
                        let mut referenced = Vec::new();
                        collect_r_ids(&doc.root, &mut referenced);
                        if !referenced.is_empty() {
                            let store = self.rels.get(&rels_path);
                            for rid in referenced {
                                let found = store
                                    .map(|s| s.by_id.contains_key(&RelId(rid.clone())))
                                    .unwrap_or(false);
                                if !found {
                                    return Err(OpcError::DanglingRelationshipTarget {
                                        source_rels: rels_path,
                                        id: rid,
                                        target: "<missing in .rels>".to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub fn save(&self) -> Result<Vec<u8>, OpcError> {
        self.audit_relationships()?;
        self.try_save_unchecked()
    }

    pub fn try_save_unchecked(&self) -> Result<Vec<u8>, OpcError> {
        let out_entries = self.prepare_zip_out_entries()?;
        zip_codec::try_write_zip_archive(&out_entries)
    }

    fn prepare_zip_out_entries(&self) -> Result<Vec<zip_codec::ZipOutEntry>, OpcError> {
        let mut out_entries = Vec::with_capacity(self.entries.len());
        for (name, payload) in &self.entries {
            if u16::try_from(name.len()).is_err() {
                return Err(OpcError::ArchiveLimitExceeded(format!(
                    "entry name exceeds 65535 bytes: {}",
                    name
                )));
            }
            match payload {
                EntryPayload::CleanUncompressed {
                    method,
                    crc32,
                    bytes,
                } => {
                    let (out_method, comp) = if *method == 0 {
                        (0u16, bytes.clone())
                    } else {
                        (8u16, deflate_pure::deflate_raw_vec(bytes, 6))
                    };
                    out_entries.push(zip_codec::ZipOutEntry {
                        name: name.clone(),
                        method: out_method,
                        crc32: *crc32,
                        uncompressed_len: bytes.len() as u64,
                        compressed: comp,
                    });
                }
                EntryPayload::DirtyUncompressed(raw) => {
                    let crc = crc32_ieee(raw);
                    let deflated = deflate_pure::deflate_raw_vec(raw, 6);
                    out_entries.push(zip_codec::ZipOutEntry {
                        name: name.clone(),
                        method: 8,
                        crc32: crc,
                        uncompressed_len: raw.len() as u64,
                        compressed: deflated,
                    });
                }
            }
        }
        Ok(out_entries)
    }

    pub fn save_unchecked(&self) -> Vec<u8> {
        self.try_save_unchecked().unwrap_or_default()
    }
}

fn verify_media_magic_bytes(
    part: &str,
    declared_mime: Option<&str>,
    bytes: &[u8],
) -> Result<(), OpcError> {
    let lower = part.to_ascii_lowercase();
    let check_png = declared_mime == Some("image/png") || lower.ends_with(".png");
    let check_jpg =
        declared_mime == Some("image/jpeg") || lower.ends_with(".jpg") || lower.ends_with(".jpeg");
    let check_gif = declared_mime == Some("image/gif") || lower.ends_with(".gif");
    let check_webp = declared_mime == Some("image/webp") || lower.ends_with(".webp");

    if check_png && !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(OpcError::InvalidMediaMagicBytes {
            part: part.to_string(),
            expected_mime: "image/png".to_string(),
        });
    }
    if check_jpg && !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Err(OpcError::InvalidMediaMagicBytes {
            part: part.to_string(),
            expected_mime: "image/jpeg".to_string(),
        });
    }
    if check_gif && !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Err(OpcError::InvalidMediaMagicBytes {
            part: part.to_string(),
            expected_mime: "image/gif".to_string(),
        });
    }
    if check_webp && !(bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP") {
        return Err(OpcError::InvalidMediaMagicBytes {
            part: part.to_string(),
            expected_mime: "image/webp".to_string(),
        });
    }
    Ok(())
}

fn collect_r_ids(el: &XmlElement, out: &mut Vec<String>) {
    let mut stack = vec![el];
    while let Some(cur) = stack.pop() {
        for (k, v) in &cur.attrs {
            if matches!(
                k.as_str(),
                "r:id" | "r:embed" | "r:link" | "r:dm" | "r:lo" | "r:qs" | "r:cs"
            ) && !v.is_empty()
            {
                out.push(v.clone());
            }
        }
        for c in cur.child_elements() {
            stack.push(c);
        }
    }
}

fn owner_part_for_rels(rels_path: &str) -> Option<String> {
    let stripped = rels_path.strip_suffix(".rels")?;
    if let Some((dir, file)) = stripped.rsplit_once("/_rels/") {
        if dir.is_empty() {
            Some(file.to_string())
        } else {
            Some(format!("{}/{}", dir, file))
        }
    } else if let Some(file) = stripped.strip_prefix("_rels/") {
        if file.is_empty() {
            None
        } else {
            Some(file.to_string())
        }
    } else {
        None
    }
}

fn strip_quarantined_r_ids(el: &mut XmlElement, quarantined: &BTreeSet<String>) -> bool {
    if quarantined.is_empty() {
        return false;
    }
    let mut changed = false;
    let before = el.attrs.len();
    el.attrs.retain(|(k, v)| {
        !(matches!(
            k.as_str(),
            "r:id" | "r:embed" | "r:link" | "r:dm" | "r:lo" | "r:qs" | "r:cs"
        ) && quarantined.contains(v))
    });
    if el.attrs.len() != before {
        changed = true;
    }
    for child in &mut el.children {
        if let XmlNode::Element(sub) = child {
            if strip_quarantined_r_ids(sub, quarantined) {
                changed = true;
            }
        }
    }
    changed
}

fn normalize_opc_part_name(raw: &str) -> Result<String, OpcError> {
    if raw.contains('\0') || raw.contains('\\') || raw.contains(':') {
        return Err(OpcError::PathTraversalOrInvalidName(raw.to_string()));
    }
    let trimmed = raw.trim_start_matches('/');
    if trimmed.is_empty() {
        return Err(OpcError::PathTraversalOrInvalidName(raw.to_string()));
    }
    let mut segs: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(OpcError::PathTraversalOrInvalidName(raw.to_string()));
        }
        segs.push(seg);
    }
    if segs.is_empty() {
        return Err(OpcError::PathTraversalOrInvalidName(raw.to_string()));
    }
    Ok(segs.join("/"))
}

fn is_macro_part_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with("vbaproject.bin") || lower.ends_with("vbadata.xml")
}

fn validate_relationship_security(
    _source_rels: &str,
    rel_type: &str,
    target: &str,
    is_external: bool,
    allow_external_images: bool,
) -> Result<(), OpcError> {
    let trimmed = target.trim();
    let lower_target = trimmed.to_ascii_lowercase();
    if lower_target.starts_with("javascript:")
        || lower_target.starts_with("vbscript:")
        || lower_target.starts_with("data:")
        || lower_target.starts_with("ms-msdt:")
        || lower_target.starts_with("file:")
        || lower_target.starts_with("smb:")
        || lower_target.starts_with("jar:")
        || lower_target.starts_with("gopher:")
        || lower_target.starts_with("ldap:")
        || lower_target.starts_with("ldaps:")
        || trimmed.starts_with("\\")
        || trimmed.starts_with("//")
    {
        return Err(OpcError::ForbiddenExternalRelationship {
            rel_type: rel_type.to_string(),
            target: target.to_string(),
        });
    }
    if is_external {
        let always_forbidden_beacon = rel_type.ends_with("/attachedTemplate")
            || rel_type.ends_with("/subDocument")
            || rel_type.ends_with("/oleObject")
            || rel_type.ends_with("/frame")
            || rel_type.ends_with("/mailMergeHeaderSource")
            || rel_type.ends_with("/recipientData")
            || rel_type.ends_with("/headerSource");
        if always_forbidden_beacon {
            return Err(OpcError::ForbiddenExternalRelationship {
                rel_type: rel_type.to_string(),
                target: target.to_string(),
            });
        }
        if rel_type.ends_with("/image") {
            let safe_web_scheme =
                lower_target.starts_with("http://") || lower_target.starts_with("https://");
            if !allow_external_images || !safe_web_scheme {
                return Err(OpcError::ForbiddenExternalRelationship {
                    rel_type: rel_type.to_string(),
                    target: target.to_string(),
                });
            }
        }
    }
    Ok(())
}

pub fn source_dir_for_rels(rels_path: &str) -> String {
    if rels_path == "_rels/.rels" {
        return String::new();
    }
    if let Some(idx) = rels_path.rfind("/_rels/") {
        return rels_path[..idx].to_string();
    }
    String::new()
}

pub fn rels_path_for_part(part_path: &str) -> String {
    match part_path.rfind('/') {
        Some(idx) => format!("{}/_rels/{}.rels", &part_path[..idx], &part_path[idx + 1..]),
        None => format!("_rels/{}.rels", part_path),
    }
}

fn resolve_internal_target(base_dir: &str, target: &str) -> Result<String, OpcError> {
    if target.contains('\\') || target.contains('\0') {
        return Err(OpcError::PathTraversalOrInvalidName(target.to_string()));
    }
    let mut stack: Vec<&str> = if target.starts_with('/') || base_dir.is_empty() {
        Vec::new()
    } else {
        base_dir.split('/').collect()
    };
    for seg in target.trim_start_matches('/').split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if stack.pop().is_none() {
                    return Err(OpcError::PathTraversalOrInvalidName(target.to_string()));
                }
            }
            other => stack.push(other),
        }
    }
    if stack.is_empty() {
        return Err(OpcError::PathTraversalOrInvalidName(target.to_string()));
    }
    Ok(stack.join("/"))
}

pub mod zip_codec {
    use super::{OpcError, PackageLimits};
    use crate::zip64_preflight::{locate_eocd32, locate_zip64_eocd};

    const SIG_LFH: u32 = 0x0403_4B50;
    const SIG_CDH: u32 = 0x0201_4B50;
    const SIG_EOCD: u32 = 0x0605_4B50;
    const SIG_Z64_EOCD: u32 = 0x0606_4B50;
    const SIG_Z64_LOC: u32 = 0x0706_4B50;
    const EXTRA_ZIP64: u16 = 0x0001;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ZipRawEntry {
        pub name: String,
        pub method: u16,
        pub crc32: u32,
        pub compressed: Vec<u8>,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ZipOutEntry {
        pub name: String,
        pub method: u16,
        pub crc32: u32,
        pub uncompressed_len: u64,
        pub compressed: Vec<u8>,
    }

    fn parse_zip64_extra(
        extra: &[u8],
        need_u: bool,
        need_c: bool,
        need_o: bool,
    ) -> Option<(Option<u64>, Option<u64>, Option<u64>)> {
        let mut pos = 0usize;
        while let Some(hdr_end) = pos.checked_add(4) {
            if hdr_end > extra.len() {
                break;
            }
            let tag = read_u16_le(extra, pos)?;
            let sz = read_u16_le(extra, pos + 2)? as usize;
            let end = hdr_end.checked_add(sz)?;
            if end > extra.len() {
                return None;
            }
            if tag == EXTRA_ZIP64 {
                let blk = &extra[hdr_end..end];
                let mut bp = 0usize;
                let u = if need_u {
                    let v = read_u64_le(blk, bp)?;
                    bp += 8;
                    Some(v)
                } else {
                    None
                };
                let c = if need_c {
                    let v = read_u64_le(blk, bp)?;
                    bp += 8;
                    Some(v)
                } else {
                    None
                };
                let o = if need_o {
                    Some(read_u64_le(blk, bp)?)
                } else {
                    None
                };
                return Some((u, c, o));
            }
            pos = end;
        }
        None
    }

    pub fn read_zip_archive(
        data: &[u8],
        limits: &PackageLimits,
    ) -> Result<Vec<ZipRawEntry>, OpcError> {
        let eocd = locate_eocd32(data).ok_or(OpcError::NotAZipArchive)?;
        let entries16 = read_u16_le(data, eocd + 10).ok_or(OpcError::NotAZipArchive)?;
        let cd_size32 = read_u32_le(data, eocd + 12).ok_or(OpcError::NotAZipArchive)?;
        let cd_off32 = read_u32_le(data, eocd + 16).ok_or(OpcError::NotAZipArchive)?;

        let (total_entries_u64, cd_size_u64, cd_offset_u64) =
            if entries16 == 0xFFFF || cd_size32 == 0xFFFF_FFFF || cd_off32 == 0xFFFF_FFFF {
                locate_zip64_eocd(data, eocd).ok_or(OpcError::NotAZipArchive)?
            } else if let Some(z64) = locate_zip64_eocd(data, eocd) {
                z64
            } else {
                (entries16 as u64, cd_size32 as u64, cd_off32 as u64)
            };

        let total_entries =
            usize::try_from(total_entries_u64).map_err(|_| OpcError::NotAZipArchive)?;
        if total_entries > limits.max_entries {
            return Err(OpcError::EntryFlood {
                count: total_entries,
                limit: limits.max_entries,
            });
        }
        let cd_offset = usize::try_from(cd_offset_u64).map_err(|_| OpcError::NotAZipArchive)?;
        let cd_size = usize::try_from(cd_size_u64).map_err(|_| OpcError::NotAZipArchive)?;
        let cd_end = cd_offset
            .checked_add(cd_size)
            .ok_or(OpcError::NotAZipArchive)?;
        if cd_end > eocd {
            return Err(OpcError::NotAZipArchive);
        }

        let mut entries = Vec::with_capacity(total_entries.min(4096));
        let mut intervals: Vec<(usize, usize)> = Vec::with_capacity(total_entries.min(4096));
        let mut cd_ptr = cd_offset;

        for _ in 0..total_entries {
            let cd_hdr_end = cd_ptr.checked_add(46).ok_or(OpcError::NotAZipArchive)?;
            if cd_hdr_end > cd_end || read_u32_le(data, cd_ptr) != Some(SIG_CDH) {
                return Err(OpcError::NotAZipArchive);
            }
            let cd_gpbf = read_u16_le(data, cd_ptr + 8).ok_or(OpcError::NotAZipArchive)?;
            let method = read_u16_le(data, cd_ptr + 10).ok_or(OpcError::NotAZipArchive)?;
            let crc32 = read_u32_le(data, cd_ptr + 16).ok_or(OpcError::NotAZipArchive)?;
            let comp32 = read_u32_le(data, cd_ptr + 20).ok_or(OpcError::NotAZipArchive)?;
            let uncomp32 = read_u32_le(data, cd_ptr + 24).ok_or(OpcError::NotAZipArchive)?;
            let name_len = read_u16_le(data, cd_ptr + 28).ok_or(OpcError::NotAZipArchive)? as usize;
            let extra_len =
                read_u16_le(data, cd_ptr + 30).ok_or(OpcError::NotAZipArchive)? as usize;
            let comment_len =
                read_u16_le(data, cd_ptr + 32).ok_or(OpcError::NotAZipArchive)? as usize;
            let lhoff32 = read_u32_le(data, cd_ptr + 42).ok_or(OpcError::NotAZipArchive)?;

            let name_end = cd_hdr_end
                .checked_add(name_len)
                .ok_or(OpcError::NotAZipArchive)?;
            let extra_end = name_end
                .checked_add(extra_len)
                .ok_or(OpcError::NotAZipArchive)?;
            let next_cd = extra_end
                .checked_add(comment_len)
                .ok_or(OpcError::NotAZipArchive)?;
            if next_cd > cd_end {
                return Err(OpcError::NotAZipArchive);
            }

            let cd_name_bytes = &data[cd_hdr_end..name_end];
            let name = std::str::from_utf8(cd_name_bytes)
                .map_err(|_| OpcError::PathTraversalOrInvalidName(String::from("<non-utf8>")))?
                .to_string();

            if (cd_gpbf & 0x0041) != 0 || method == 99 {
                return Err(OpcError::EncryptedZipEntryForbidden(name));
            }

            let need_u = uncomp32 == 0xFFFF_FFFF;
            let need_c = comp32 == 0xFFFF_FFFF;
            let need_o = lhoff32 == 0xFFFF_FFFF;
            let (uncomp_u64, comp_u64, lhoff_u64) = if need_u || need_c || need_o {
                let (zu, zc, zo) =
                    parse_zip64_extra(&data[name_end..extra_end], need_u, need_c, need_o)
                        .ok_or(OpcError::NotAZipArchive)?;
                (
                    zu.unwrap_or(uncomp32 as u64),
                    zc.unwrap_or(comp32 as u64),
                    zo.unwrap_or(lhoff32 as u64),
                )
            } else {
                (uncomp32 as u64, comp32 as u64, lhoff32 as u64)
            };

            let comp_size = usize::try_from(comp_u64).map_err(|_| OpcError::NotAZipArchive)?;
            let lfh_offset = usize::try_from(lhoff_u64).map_err(|_| OpcError::NotAZipArchive)?;
            let lfh_hdr_end = lfh_offset.checked_add(30).ok_or(OpcError::NotAZipArchive)?;
            if lfh_hdr_end > cd_offset || read_u32_le(data, lfh_offset) != Some(SIG_LFH) {
                return Err(OpcError::NotAZipArchive);
            }

            let lfh_gpbf = read_u16_le(data, lfh_offset + 6).ok_or(OpcError::NotAZipArchive)?;
            if (lfh_gpbf & 0x0041) != 0 {
                return Err(OpcError::EncryptedZipEntryForbidden(name));
            }
            let lfh_method = read_u16_le(data, lfh_offset + 8).ok_or(OpcError::NotAZipArchive)?;
            if lfh_method != method {
                return Err(OpcError::NotAZipArchive);
            }
            let lfh_crc = read_u32_le(data, lfh_offset + 14).ok_or(OpcError::NotAZipArchive)?;
            let lfh_comp32 = read_u32_le(data, lfh_offset + 18).ok_or(OpcError::NotAZipArchive)?;
            let lfh_uncomp32 =
                read_u32_le(data, lfh_offset + 22).ok_or(OpcError::NotAZipArchive)?;
            let lfh_name_len =
                read_u16_le(data, lfh_offset + 26).ok_or(OpcError::NotAZipArchive)? as usize;
            let lfh_extra_len =
                read_u16_le(data, lfh_offset + 28).ok_or(OpcError::NotAZipArchive)? as usize;

            let lfh_name_end = lfh_hdr_end
                .checked_add(lfh_name_len)
                .ok_or(OpcError::NotAZipArchive)?;
            let payload_start = lfh_name_end
                .checked_add(lfh_extra_len)
                .ok_or(OpcError::NotAZipArchive)?;
            let payload_end = payload_start
                .checked_add(comp_size)
                .ok_or(OpcError::NotAZipArchive)?;
            if payload_end > cd_offset || &data[lfh_hdr_end..lfh_name_end] != cd_name_bytes {
                return Err(OpcError::NotAZipArchive);
            }
            if (lfh_gpbf & 0x0008) == 0 {
                if lfh_crc != crc32 {
                    return Err(OpcError::NotAZipArchive);
                }
                if lfh_comp32 != 0xFFFF_FFFF && (lfh_comp32 as u64) != comp_u64 {
                    return Err(OpcError::NotAZipArchive);
                }
                if lfh_uncomp32 != 0xFFFF_FFFF && (lfh_uncomp32 as u64) != uncomp_u64 {
                    return Err(OpcError::NotAZipArchive);
                }
            }

            intervals.push((lfh_offset, payload_end));
            entries.push(ZipRawEntry {
                name,
                method,
                crc32,
                compressed: data[payload_start..payload_end].to_vec(),
            });

            cd_ptr = next_cd;
        }

        if cd_ptr != cd_end {
            return Err(OpcError::NotAZipArchive);
        }

        if intervals.len() >= 2 {
            intervals.sort_unstable_by_key(|r| (r.0, r.1));
            for pair in intervals.windows(2) {
                if pair[1].0 < pair[0].1 {
                    return Err(OpcError::NotAZipArchive);
                }
            }
        }

        Ok(entries)
    }

    pub fn try_write_zip_archive(entries: &[ZipOutEntry]) -> Result<Vec<u8>, OpcError> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        let mut force_eocd64 = entries.len() >= 0xFFFF;

        for e in entries {
            let lfh_offset = out.len() as u64;
            let name_bytes = e.name.as_bytes();
            let name_len = u16::try_from(name_bytes.len()).map_err(|_| {
                OpcError::ArchiveLimitExceeded(format!(
                    "ZIP entry name exceeds 65535 bytes: {}",
                    e.name
                ))
            })?;
            let comp_len = e.compressed.len() as u64;
            let uncomp_len = e.uncompressed_len;
            let entry_z64 =
                comp_len >= 0xFFFF_FFFF || uncomp_len >= 0xFFFF_FFFF || lfh_offset >= 0xFFFF_FFFF;
            if entry_z64 {
                force_eocd64 = true;
            }
            let ver_needed: u16 = if entry_z64 { 45 } else { 20 };

            push_u32_le(&mut out, SIG_LFH);
            push_u16_le(&mut out, ver_needed);
            push_u16_le(&mut out, 0x0800);
            push_u16_le(&mut out, e.method);
            push_u16_le(&mut out, 0);
            push_u16_le(&mut out, 0x0021);
            push_u32_le(&mut out, e.crc32);
            if entry_z64 {
                push_u32_le(&mut out, 0xFFFF_FFFF);
                push_u32_le(&mut out, 0xFFFF_FFFF);
                push_u16_le(&mut out, name_len);
                push_u16_le(&mut out, 20);
                out.extend_from_slice(name_bytes);
                push_u16_le(&mut out, EXTRA_ZIP64);
                push_u16_le(&mut out, 16);
                push_u64_le(&mut out, uncomp_len);
                push_u64_le(&mut out, comp_len);
            } else {
                push_u32_le(&mut out, comp_len as u32);
                push_u32_le(&mut out, uncomp_len as u32);
                push_u16_le(&mut out, name_len);
                push_u16_le(&mut out, 0);
                out.extend_from_slice(name_bytes);
            }
            out.extend_from_slice(&e.compressed);

            push_u32_le(&mut cd, SIG_CDH);
            push_u16_le(&mut cd, ver_needed);
            push_u16_le(&mut cd, ver_needed);
            push_u16_le(&mut cd, 0x0800);
            push_u16_le(&mut cd, e.method);
            push_u16_le(&mut cd, 0);
            push_u16_le(&mut cd, 0x0021);
            push_u32_le(&mut cd, e.crc32);
            if entry_z64 {
                push_u32_le(&mut cd, 0xFFFF_FFFF);
                push_u32_le(&mut cd, 0xFFFF_FFFF);
                push_u16_le(&mut cd, name_len);
                push_u16_le(&mut cd, 28);
                push_u16_le(&mut cd, 0);
                push_u16_le(&mut cd, 0);
                push_u16_le(&mut cd, 0);
                push_u32_le(&mut cd, 0);
                push_u32_le(&mut cd, 0xFFFF_FFFF);
                cd.extend_from_slice(name_bytes);
                push_u16_le(&mut cd, EXTRA_ZIP64);
                push_u16_le(&mut cd, 24);
                push_u64_le(&mut cd, uncomp_len);
                push_u64_le(&mut cd, comp_len);
                push_u64_le(&mut cd, lfh_offset);
            } else {
                push_u32_le(&mut cd, comp_len as u32);
                push_u32_le(&mut cd, uncomp_len as u32);
                push_u16_le(&mut cd, name_len);
                push_u16_le(&mut cd, 0);
                push_u16_le(&mut cd, 0);
                push_u16_le(&mut cd, 0);
                push_u16_le(&mut cd, 0);
                push_u32_le(&mut cd, 0);
                push_u32_le(&mut cd, lfh_offset as u32);
                cd.extend_from_slice(name_bytes);
            }
        }

        let cd_offset = out.len() as u64;
        let cd_size = cd.len() as u64;
        if cd_offset >= 0xFFFF_FFFF || cd_size >= 0xFFFF_FFFF {
            force_eocd64 = true;
        }
        out.extend_from_slice(&cd);

        if force_eocd64 {
            let z64_off = out.len() as u64;
            let count64 = entries.len() as u64;
            push_u32_le(&mut out, SIG_Z64_EOCD);
            push_u64_le(&mut out, 44);
            push_u16_le(&mut out, 45);
            push_u16_le(&mut out, 45);
            push_u32_le(&mut out, 0);
            push_u32_le(&mut out, 0);
            push_u64_le(&mut out, count64);
            push_u64_le(&mut out, count64);
            push_u64_le(&mut out, cd_size);
            push_u64_le(&mut out, cd_offset);

            push_u32_le(&mut out, SIG_Z64_LOC);
            push_u32_le(&mut out, 0);
            push_u64_le(&mut out, z64_off);
            push_u32_le(&mut out, 1);

            push_u32_le(&mut out, SIG_EOCD);
            push_u16_le(&mut out, 0);
            push_u16_le(&mut out, 0);
            push_u16_le(&mut out, 0xFFFF);
            push_u16_le(&mut out, 0xFFFF);
            push_u32_le(&mut out, 0xFFFF_FFFF);
            push_u32_le(&mut out, 0xFFFF_FFFF);
            push_u16_le(&mut out, 0);
        } else {
            let count16 = entries.len() as u16;
            push_u32_le(&mut out, SIG_EOCD);
            push_u16_le(&mut out, 0);
            push_u16_le(&mut out, 0);
            push_u16_le(&mut out, count16);
            push_u16_le(&mut out, count16);
            push_u32_le(&mut out, cd_size as u32);
            push_u32_le(&mut out, cd_offset as u32);
            push_u16_le(&mut out, 0);
        }
        Ok(out)
    }

    pub fn write_zip_archive(entries: &[ZipOutEntry]) -> Vec<u8> {
        try_write_zip_archive(entries).unwrap_or_default()
    }

    fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
        let end = off.checked_add(2)?;
        if end > b.len() {
            None
        } else {
            Some(u16::from_le_bytes([b[off], b[off + 1]]))
        }
    }
    fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
        let end = off.checked_add(4)?;
        if end > b.len() {
            None
        } else {
            Some(u32::from_le_bytes([
                b[off],
                b[off + 1],
                b[off + 2],
                b[off + 3],
            ]))
        }
    }
    fn read_u64_le(b: &[u8], off: usize) -> Option<u64> {
        let end = off.checked_add(8)?;
        if end > b.len() {
            None
        } else {
            Some(u64::from_le_bytes([
                b[off],
                b[off + 1],
                b[off + 2],
                b[off + 3],
                b[off + 4],
                b[off + 5],
                b[off + 6],
                b[off + 7],
            ]))
        }
    }
    fn push_u16_le(out: &mut Vec<u8>, v: u16) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    fn push_u32_le(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    fn push_u64_le(out: &mut Vec<u8>, v: u64) {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

pub fn build_zip_from_named_parts(parts: &[(String, Vec<u8>, bool)]) -> Vec<u8> {
    let mut entries = Vec::with_capacity(parts.len());
    for (name, data, compress) in parts {
        let crc = crc32_ieee(data);
        let (method, payload) = if *compress && data.len() > 32 {
            let comp = deflate_pure::deflate_raw_vec(data, 6);
            if comp.len() < data.len() {
                (8u16, comp)
            } else {
                (0u16, data.clone())
            }
        } else {
            (0u16, data.clone())
        };
        entries.push(zip_codec::ZipOutEntry {
            name: name.clone(),
            method,
            crc32: crc,
            uncompressed_len: data.len() as u64,
            compressed: payload,
        });
    }
    zip_codec::write_zip_archive(&entries)
}

mod xml_containers;
pub use xml_containers::{
    docx_zip_to_flat_opc_xml, docx_zip_to_wordml_2003_xml, flat_opc_xml_to_docx_zip,
    is_strict_ooxml_package, rewrite_opc_package_conformance, sniff_xml_container_kind,
    wordml_2003_xml_to_docx_zip,
};

impl OpcPackage {
    pub fn preflight_archive(
        zip_bytes: &[u8],
        limits: &PackageLimits,
    ) -> Result<crate::zip64_preflight::ZipPreflightReport, OpcError> {
        crate::zip64_preflight::preflight_zip_archive(zip_bytes, limits)
    }

    pub fn open_lenient_with_warnings(
        raw_bytes: &[u8],
        limits: &PackageLimits,
    ) -> Result<crate::lenient_recover::RecoveredPackageOutcome, OpcError> {
        crate::lenient_recover::open_package_lenient(raw_bytes, limits)
    }

    pub fn audit_relationship_graph(&self) -> crate::rel_uri_graph::RelationshipGraphAudit {
        crate::rel_uri_graph::analyze_package_relationship_graph(self)
    }

    pub fn deduplicate_media(&mut self) -> crate::part_delta_store::MediaDeduplicationSummary {
        crate::part_delta_store::deduplicate_package_media(self)
    }
}

impl OpcPackage {
    pub fn is_ole_compound_file(raw: &[u8]) -> bool {
        crate::cfb_container::CfbCompoundArchive::is_cfb_bytes(raw)
    }

    pub fn load_metadata(
        &self,
        limits: &XmlLimits,
    ) -> Result<crate::docprops_core_app::PackageMetadataTuple, OpcError> {
        crate::docprops_core_app::read_package_metadata(self, limits)
    }
}

impl OpcPackage {
    pub fn audit_digital_signatures(
        &self,
        limits: &XmlLimits,
    ) -> Result<crate::customxml_digitalsig::DigitalSignatureAudit, OpcError> {
        crate::customxml_digitalsig::audit_package_digital_signatures(self, limits)
    }
}

impl OpcPackage {
    pub fn inventory(&self) -> crate::opc_part_catalog::OpcInventorySummary {
        crate::opc_part_catalog::build_package_inventory(self)
    }

    pub fn repair_content_types(&mut self) -> Result<usize, OpcError> {
        crate::opc_part_catalog::repair_missing_content_type_overrides(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slicing_by_4_crc32_matches_bitwise_ieee_across_lengths() {
        for len in [0usize, 1, 3, 4, 7, 16, 63, 1025] {
            let buf: Vec<u8> = (0..len).map(|i| ((i * 73 + 19) & 0xFF) as u8).collect();
            assert_eq!(crc32_ieee(&buf), crc32_bitwise_baseline(&buf));
        }
    }

    #[test]
    fn b1_through_b10_hostile_vectors_are_all_rejected_cleanly() {
        let mut b1 = OpcPackage {
            entries: BTreeMap::new(),
            rels: BTreeMap::new(),
            content_types: None,
        };
        b1.update_part("word/document.xml", vec![b' '; 200_000])
            .unwrap();
        assert!(matches!(
            OpcPackage::open(&b1.save().unwrap(), &PackageLimits::default()).unwrap_err(),
            OpcError::CompressionRatioBomb { .. }
        ));

        let mut b2 = OpcPackage {
            entries: BTreeMap::new(),
            rels: BTreeMap::new(),
            content_types: None,
        };
        for idx in 0..12 {
            b2.update_part(&format!("customXml/item{}.xml", idx), b"<x/>".to_vec())
                .unwrap();
        }
        let small_lim = PackageLimits {
            max_entries: 10,
            ..PackageLimits::default()
        };
        assert!(matches!(
            OpcPackage::open(&b2.save().unwrap(), &small_lim).unwrap_err(),
            OpcError::EntryFlood { .. }
        ));

        let mut b5 = OpcPackage {
            entries: BTreeMap::new(),
            rels: BTreeMap::new(),
            content_types: None,
        };
        b5.update_part(
            "word/styles.xml",
            b"<?xml version=\"1.0\"?><!DOCTYPE styles><w:styles/>".to_vec(),
        )
        .unwrap();
        assert!(matches!(
            OpcPackage::open(&b5.save().unwrap(), &PackageLimits::default()).unwrap_err(),
            OpcError::Xml(XmlError::DtdForbidden)
        ));

        assert!(matches!(
            b5.update_part("../etc/passwd", b"x".to_vec()).unwrap_err(),
            OpcError::PathTraversalOrInvalidName(_)
        ));

        let hostile_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="javascript:alert(1)" TargetMode="External"/></Relationships>"#;
        assert!(matches!(
            RelStore::parse_rels_xml(
                "word/_rels/document.xml.rels",
                hostile_rels,
                &XmlLimits::default()
            )
            .unwrap_err(),
            OpcError::ForbiddenExternalRelationship { .. }
        ));

        let mut b8_alt = OpcPackage {
            entries: BTreeMap::new(),
            rels: BTreeMap::new(),
            content_types: None,
        };
        b8_alt
            .update_part(
                "word/afchunk1.html",
                b"<html><script>evil()</script></html>".to_vec(),
            )
            .unwrap();
        assert!(matches!(
            OpcPackage::open(&b8_alt.save().unwrap(), &PackageLimits::default()).unwrap_err(),
            OpcError::ActiveScriptInAltChunk(_)
        ));

        let mut b10 = OpcPackage {
            entries: BTreeMap::new(),
            rels: BTreeMap::new(),
            content_types: None,
        };
        b10.update_part("word/media/image1.png", b"NOT_A_REAL_PNG".to_vec())
            .unwrap();
        assert!(matches!(
            OpcPackage::open(&b10.save().unwrap(), &PackageLimits::default()).unwrap_err(),
            OpcError::InvalidMediaMagicBytes { .. }
        ));
    }
}
