// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tests for Windows font directory discovery and ECMA-376 Part 2 `.odttf` embedded font
//! de-obfuscation and automatic loading from `word/fontTable.xml`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use docx4::prelude::*;
use docx4::{EmbeddedFontSlot, TrueTypeFontRegistry};
use docx4_layout::font_registry::windows_font_search_dirs_from_env;
use docx4_ttf::woff_odttf::xor_odttf_font_bytes;

fn load_bundled_carlito(variant: &str) -> Vec<u8> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("assets")
        .join("fonts")
        .join(variant);
    std::fs::read(&path).unwrap_or_else(|e| panic!("failed reading {}: {}", path.display(), e))
}

#[test]
fn windows_font_dirs_resolve_windir_systemroot_and_local_appdata() {
    let dirs = windows_font_search_dirs_from_env(
        Some(OsStr::new(r"C:\Windows")),
        Some(OsStr::new(r"D:\WinSys")),
        Some(OsStr::new(r"C:\Users\Alice\AppData\Local")),
        true,
    );
    assert_eq!(dirs[0], PathBuf::from(r"C:\Windows").join("Fonts"));
    assert_eq!(dirs[1], PathBuf::from(r"D:\WinSys").join("Fonts"));
    assert_eq!(
        dirs[2],
        PathBuf::from(r"C:\Users\Alice\AppData\Local")
            .join("Microsoft")
            .join("Windows")
            .join("Fonts")
    );

    // Deduplicates identical WINDIR and SYSTEMROOT
    let dedup = windows_font_search_dirs_from_env(
        Some(OsStr::new(r"C:\Windows")),
        Some(OsStr::new(r"C:\Windows")),
        None,
        false,
    );
    assert_eq!(dedup.len(), 1);
}

#[test]
fn odttf_embedded_fonts_deobfuscate_and_load_into_registry_and_docx() {
    let reg_ttf = load_bundled_carlito("Carlito-Regular.ttf");
    let bold_ttf = load_bundled_carlito("Carlito-Bold.ttf");
    let guid_reg = "{12345678-9ABC-DEF0-1234-56789ABCDEF0}";
    let guid_bold = "{FEDCBA98-7654-3210-FEDC-BA9876543210}";

    let odttf_reg = xor_odttf_font_bytes(&reg_ttf, guid_reg).unwrap();
    let odttf_bold = xor_odttf_font_bytes(&bold_ttf, guid_bold).unwrap();
    assert_ne!(&odttf_reg[..32], &reg_ttf[..32]);

    // Direct registry registration + styled resolution
    let mut empty_reg = TrueTypeFontRegistry::default();
    empty_reg
        .register_embedded_font_bytes(
            "AcmeEmbeddedSans",
            EmbeddedFontSlot::Regular,
            &odttf_reg,
            Some(guid_reg),
        )
        .unwrap();
    empty_reg
        .register_embedded_font_bytes(
            "AcmeEmbeddedSans",
            EmbeddedFontSlot::Bold,
            &odttf_bold,
            Some(guid_bold),
        )
        .unwrap();

    let (resolved_reg, synth_it_reg) =
        empty_reg.select_font_styled("AcmeEmbeddedSans", false, false, 'A');
    assert!(resolved_reg.is_some());
    assert!(!synth_it_reg);
    let (resolved_bold, _) = empty_reg.select_font_styled("acmeembeddedsans", true, false, 'A');
    assert!(resolved_bold.is_some());

    // Fail-closed on invalid GUID or truncated .odttf
    assert!(empty_reg
        .register_embedded_font_bytes(
            "BrokenFont",
            EmbeddedFontSlot::Regular,
            &odttf_reg,
            Some("not-a-valid-guid"),
        )
        .is_err());
    assert!(empty_reg
        .register_embedded_font_bytes(
            "TooShort",
            EmbeddedFontSlot::Regular,
            &[0u8; 16],
            Some(guid_reg),
        )
        .is_err());

    // Embed into a real Docx package with word/fontTable.xml + word/_rels/fontTable.xml.rels
    let mut doc = Docx::builder()
        .paragraph("Embedded ODTTF font rendering check.")
        .build()
        .unwrap();

    let font_table_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:fonts xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:font w:name="AcmeEmbeddedSans">
    <w:embedRegular r:id="rId1" w:fontKey="{}"/>
    <w:embedBold r:id="rId2" w:fontKey="{}"/>
  </w:font>
</w:fonts>"#,
        guid_reg, guid_bold
    );
    let font_table_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/font" Target="fonts/font1.odttf"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/font" Target="fonts/font2.odttf"/>
</Relationships>"#;

    doc.package
        .add_or_update_override_part(
            "word/fontTable.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml",
            font_table_xml.into_bytes(),
        )
        .unwrap();
    doc.package
        .update_part(
            "word/_rels/fontTable.xml.rels",
            font_table_rels.as_bytes().to_vec(),
        )
        .unwrap();
    doc.package
        .add_or_update_override_part(
            "word/fonts/font1.odttf",
            "application/vnd.openxmlformats-officedocument.obfuscatedFont",
            odttf_reg,
        )
        .unwrap();
    doc.package
        .add_or_update_override_part(
            "word/fonts/font2.odttf",
            "application/vnd.openxmlformats-officedocument.obfuscatedFont",
            odttf_bold,
        )
        .unwrap();
    let main_part = doc.package.main_document_part_name();
    doc.package
        .ensure_part_relationship(
            &main_part,
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable",
            "fontTable.xml",
        )
        .unwrap();

    let saved = doc.save_bytes().unwrap();
    let reopened = Docx::open_bytes(&saved).unwrap();

    let mut fresh_reg = TrueTypeFontRegistry::default();
    let count = reopened.load_embedded_fonts_into(&mut fresh_reg);
    assert_eq!(count, 2, "expected Regular + Bold embedded .odttf faces");
    assert!(fresh_reg.named.contains_key("AcmeEmbeddedSans"));
    assert!(fresh_reg.named.contains_key("AcmeEmbeddedSans::bold"));

    // End-to-end render using an empty base registry (relying purely on embedded .odttf fonts!)
    let pngs = reopened
        .render_all_pages_png(RenderConfig::new(96), &TrueTypeFontRegistry::default())
        .unwrap();
    assert_eq!(pngs.len(), 1);
    assert!(pngs[0].starts_with(b"\x89PNG\r\n\x1a\n"));
}
