// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for host-injected `SharedFontDb` and isolated (filesystem-free) font registries.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use docx4_layout::{
    FontMetricsProvider, LayoutEngine, SharedFontDb, SharedFontFace, TrueTypeFontRegistry,
    MAX_SHARED_FONT_FAMILIES,
};
use docx4_style::StyleSheet;

struct MapFontDb {
    faces: HashMap<(String, bool, bool), SharedFontFace>,
    fallback: Option<SharedFontFace>,
    queries: AtomicUsize,
}

impl MapFontDb {
    fn new() -> Self {
        Self {
            faces: HashMap::new(),
            fallback: None,
            queries: AtomicUsize::new(0),
        }
    }

    fn insert(&mut self, family: &str, bold: bool, italic: bool, bytes: Arc<[u8]>, idx: usize) {
        self.faces
            .insert((family.to_ascii_lowercase(), bold, italic), (bytes, idx));
    }
}

impl SharedFontDb for MapFontDb {
    fn query_font(&self, family: &str, bold: bool, italic: bool) -> Option<SharedFontFace> {
        self.queries.fetch_add(1, Ordering::Relaxed);
        self.faces
            .get(&(family.to_ascii_lowercase(), bold, italic))
            .cloned()
    }

    fn query_fallback(&self, _ch: char, _bold: bool) -> Option<SharedFontFace> {
        self.queries.fetch_add(1, Ordering::Relaxed);
        self.fallback.clone()
    }
}

fn asset_font(name: &str) -> Arc<[u8]> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/fonts")
        .join(name);
    Arc::from(std::fs::read(&p).expect("read bundled test font"))
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn shared_font_db_trait_is_send_sync_and_isolated_registry_has_no_faces() {
    assert_send_sync::<Arc<dyn SharedFontDb>>();
    let reg = TrueTypeFontRegistry::isolated();
    assert!(reg.latin_regular.is_none());
    assert!(reg.latin_bold.is_none());
    assert!(reg.latin_italic.is_none());
    assert!(reg.latin_bold_italic.is_none());
    assert!(reg.east_asia_regular.is_none());
    assert!(reg.east_asia_bold.is_none());
    assert!(reg.named.is_empty());

    // Isolated layout still works deterministically via fallback metrics.
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>Isolated fallback layout text</w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#;
    let doc = docx4_model::parse_document_xml(xml, &Default::default()).unwrap();
    let mut eng = LayoutEngine::default();
    let res = eng.layout_document(&doc, &StyleSheet::default(), &reg);
    assert_eq!(res.len(), 1);
    assert!(reg.resolve_ttf("Calibri", false, 'A').is_none());
}

#[test]
fn shared_font_db_injects_styled_faces_and_skips_corrupt_bytes() {
    let reg_bytes = asset_font("Carlito-Regular.ttf");
    let bold_bytes = asset_font("Carlito-Bold.ttf");
    let serif_bytes = asset_font("LiberationSerif-Regular.ttf");

    let mut db = MapFontDb::new();
    db.insert("HostSans", false, false, reg_bytes, 0);
    db.insert("HostSans", true, false, bold_bytes, 0);
    db.insert("CorruptFont", false, false, Arc::from(&b"not-a-ttf"[..]), 0);
    db.fallback = Some((serif_bytes, 0));

    let reg = TrueTypeFontRegistry::from_shared_font_db(
        &db,
        ["HostSans", "hostsans", "CorruptFont", "MissingFont", "  "],
    );
    assert!(reg.latin_regular.is_some());
    assert!(reg.named.contains_key("HostSans"));
    assert!(reg.named.contains_key("HostSans::bold"));
    assert!(!reg.named.contains_key("CorruptFont"));
    assert!(reg.east_asia_regular.is_some());

    let (resolved_reg, synth_it) = reg.resolve_ttf_styled("HostSans", false, false, 'A');
    assert!(resolved_reg.is_some());
    assert!(!synth_it);
    let (resolved_bold, _) = reg.resolve_ttf_styled("HostSans", true, false, 'A');
    assert!(resolved_bold.is_some());
}

#[test]
fn shared_font_db_caps_family_queries_for_untrusted_documents() {
    let db = MapFontDb::new();
    let many: Vec<String> = (0..(MAX_SHARED_FONT_FAMILIES + 200))
        .map(|i| format!("UntrustedFamily{i}"))
        .collect();
    let reg = TrueTypeFontRegistry::from_shared_font_db(&db, many.iter().map(String::as_str));
    assert!(reg.named.is_empty());
    // 4 style slots per family + 2 fallback probes (regular + bold).
    assert_eq!(
        db.queries.load(Ordering::Relaxed),
        MAX_SHARED_FONT_FAMILIES * 4 + 2
    );
}
