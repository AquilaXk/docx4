// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    crc32_ieee,
    rel_uri_graph::{
        make_opc_relative_target, owner_part_from_rels_path, resolve_opc_relative_target,
    },
    EntryPayload, OpcPackage,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartOverlayOp {
    Upsert(Vec<u8>),
    Tombstone,
}

#[derive(Debug, Clone, Default)]
pub struct PartDeltaStore {
    overlays: BTreeMap<String, PartOverlayOp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaDeduplicationSummary {
    pub scanned_media_parts: usize,
    pub removed_duplicate_parts: usize,
    pub rewritten_relationships: usize,
    pub reclaimed_bytes: usize,
}

impl PartDeltaStore {
    pub fn new() -> Self {
        Self {
            overlays: BTreeMap::new(),
        }
    }

    pub fn stage_upsert(&mut self, part_name: impl Into<String>, bytes: Vec<u8>) {
        let norm = part_name.into().trim_start_matches('/').to_string();
        self.overlays.insert(norm, PartOverlayOp::Upsert(bytes));
    }

    pub fn stage_delete(&mut self, part_name: &str) {
        let norm = part_name.trim_start_matches('/').to_string();
        self.overlays.insert(norm, PartOverlayOp::Tombstone);
    }

    pub fn staged_count(&self) -> usize {
        self.overlays.len()
    }

    pub fn is_empty(&self) -> bool {
        self.overlays.is_empty()
    }

    pub fn resolve_part<'a>(&'a self, base: &'a OpcPackage, part_name: &str) -> Option<&'a [u8]> {
        let norm = part_name.trim_start_matches('/');
        match self.overlays.get(norm) {
            Some(PartOverlayOp::Upsert(buf)) => Some(buf.as_slice()),
            Some(PartOverlayOp::Tombstone) => None,
            None => base.part_bytes(norm),
        }
    }

    pub fn effective_part_names(&self, base: &OpcPackage) -> Vec<String> {
        let mut names: BTreeSet<String> = base.entries.keys().cloned().collect();
        for (k, op) in &self.overlays {
            match op {
                PartOverlayOp::Upsert(_) => {
                    names.insert(k.clone());
                }
                PartOverlayOp::Tombstone => {
                    names.remove(k);
                }
            }
        }
        names.into_iter().collect()
    }

    pub fn commit_into_package(&mut self, pkg: &mut OpcPackage) -> usize {
        let ops = std::mem::take(&mut self.overlays);
        let mut applied = 0usize;
        for (part, op) in ops {
            match op {
                PartOverlayOp::Upsert(bytes) => {
                    pkg.entries
                        .insert(part, EntryPayload::DirtyUncompressed(bytes));
                    applied += 1;
                }
                PartOverlayOp::Tombstone => {
                    if pkg.entries.remove(&part).is_some() {
                        applied += 1;
                    }
                    if let Some(ct) = &mut pkg.content_types {
                        ct.remove_override(&part);
                    }
                }
            }
        }
        sync_content_types_entry(pkg);
        applied
    }
}

fn content_fingerprint_128(bytes: &[u8]) -> (u64, u32, usize) {
    let mut fnv: u64 = 0xCBF2_9CE4_8422_2325;
    for &b in bytes {
        fnv ^= b as u64;
        fnv = fnv.wrapping_mul(0x0100_0000_01B3);
    }
    (fnv, crc32_ieee(bytes), bytes.len())
}

pub fn deduplicate_package_media(pkg: &mut OpcPackage) -> MediaDeduplicationSummary {
    let mut canonical_by_hash: BTreeMap<(u64, u32, usize), String> = BTreeMap::new();
    let mut duplicate_to_canonical: BTreeMap<String, String> = BTreeMap::new();
    let mut scanned = 0usize;
    let mut reclaimed_bytes = 0usize;

    let media_names: Vec<String> = pkg
        .entries
        .keys()
        .filter(|k| k.starts_with("word/media/") || k.starts_with("media/"))
        .cloned()
        .collect();

    for name in media_names {
        let bytes = match pkg.entries.get(&name).map(EntryPayload::bytes) {
            Some(b) => b,
            None => continue,
        };
        scanned += 1;
        let fp = content_fingerprint_128(bytes);
        if let Some(existing) = canonical_by_hash.get(&fp) {
            if pkg.entries.get(existing).map(EntryPayload::bytes) == Some(bytes) {
                duplicate_to_canonical.insert(name.clone(), existing.clone());
                reclaimed_bytes += bytes.len();
                continue;
            }
        }
        canonical_by_hash.insert(fp, name);
    }

    if duplicate_to_canonical.is_empty() {
        return MediaDeduplicationSummary {
            scanned_media_parts: scanned,
            removed_duplicate_parts: 0,
            rewritten_relationships: 0,
            reclaimed_bytes: 0,
        };
    }

    let mut rewritten_rels = 0usize;
    let rel_paths: Vec<String> = pkg.rels.keys().cloned().collect();
    for rels_path in rel_paths {
        let owner = owner_part_from_rels_path(&rels_path);
        let mut changed = false;
        if let Some(store) = pkg.rels.get_mut(&rels_path) {
            for rel in store.by_id.values_mut() {
                if rel.is_external {
                    continue;
                }
                if let Ok(resolved) = resolve_opc_relative_target(&owner, &rel.target) {
                    if let Some(canon) = duplicate_to_canonical.get(&resolved) {
                        rel.target = make_opc_relative_target(&owner, canon);
                        rewritten_rels += 1;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            if let Some(store) = pkg.rels.get(&rels_path) {
                let xml = serialize_rel_store_xml(store);
                pkg.entries
                    .insert(rels_path, EntryPayload::DirtyUncompressed(xml));
            }
        }
    }

    let mut removed = 0usize;
    for dup in duplicate_to_canonical.keys() {
        if pkg.entries.remove(dup).is_some() {
            removed += 1;
        }
        if let Some(ct) = &mut pkg.content_types {
            ct.remove_override(dup);
        }
    }
    sync_content_types_entry(pkg);

    MediaDeduplicationSummary {
        scanned_media_parts: scanned,
        removed_duplicate_parts: removed,
        rewritten_relationships: rewritten_rels,
        reclaimed_bytes,
    }
}

pub fn prune_unreferenced_media_parts(pkg: &mut OpcPackage) -> usize {
    let mut referenced = BTreeSet::new();
    for (rels_path, store) in &pkg.rels {
        let owner = owner_part_from_rels_path(rels_path);
        for rel in store.by_id.values() {
            if !rel.is_external {
                if let Ok(resolved) = resolve_opc_relative_target(&owner, &rel.target) {
                    referenced.insert(resolved);
                }
            }
        }
    }

    let candidates: Vec<String> = pkg
        .entries
        .keys()
        .filter(|k| k.starts_with("word/media/") && !referenced.contains(*k))
        .cloned()
        .collect();

    let mut pruned = 0usize;
    for orphan in candidates {
        if pkg.entries.remove(&orphan).is_some() {
            pruned += 1;
        }
        if let Some(ct) = &mut pkg.content_types {
            ct.remove_override(&orphan);
        }
    }
    if pruned > 0 {
        sync_content_types_entry(pkg);
    }
    pruned
}

fn serialize_rel_store_xml(store: &crate::RelStore) -> Vec<u8> {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for rel in store.by_id.values() {
        out.push_str("<Relationship Id=\"");
        docx4_xml::stream_writer::push_escaped_xml_attr(&mut out, &rel.id.0);
        out.push_str("\" Type=\"");
        docx4_xml::stream_writer::push_escaped_xml_attr(&mut out, &rel.rel_type);
        out.push_str("\" Target=\"");
        docx4_xml::stream_writer::push_escaped_xml_attr(&mut out, &rel.target);
        if rel.is_external {
            out.push_str("\" TargetMode=\"External\"/>");
        } else {
            out.push_str("\"/>");
        }
    }
    out.push_str("</Relationships>");
    out.into_bytes()
}

fn sync_content_types_entry(pkg: &mut OpcPackage) {
    if let Some(ct) = &pkg.content_types {
        let bytes = ct.serialize_xml();
        pkg.entries.insert(
            String::from("[Content_Types].xml"),
            EntryPayload::DirtyUncompressed(bytes),
        );
    }
}
