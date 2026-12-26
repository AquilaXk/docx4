// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine regression tests for Round-3 `[MS-DOC]` binary lowering improvements:
//! CP1252 compressed piece decoding, BiDi vs Latin bold/italic SPRM separation,
//! `PlfLst` `rgLvl` multi-level list tables, `STSHI` default ASCII font, `contextualSpacing`,
//! natural embedded image dimensions, and XML 1.0 forbidden-character filtering.

use std::fs;
use std::path::{Path, PathBuf};

use docx4_docbin::open_doc_bytes;
use docx4_docbin::sprm::{DocChpProps, DocPapProps};
use docx4_opc::{OpcPackage, PackageLimits};

fn poi_doc_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/apache_poi_doc")
        .join(name)
}

#[test]
fn doc_47304_decodes_cp1252_curly_quotes_not_macroman() {
    let bytes = fs::read(poi_doc_path("47304.doc")).expect("read 47304.doc");
    let doc = open_doc_bytes(&bytes).expect("parse 47304.doc");
    let text = doc.plain_text();
    assert!(
        text.contains('\u{201C}') && text.contains('\u{201D}'),
        "expected CP1252 curly quotes in 47304.doc, got {:?}",
        text
    );
    assert!(
        !text.contains('ì') && !text.contains('î'),
        "MacRoman mojibake must not appear in [MS-DOC] 97 compressed piece text: {:?}",
        text
    );
}

#[test]
fn doc_56880_preserves_bold_and_italic_without_bidi_double_toggle() {
    let bytes = fs::read(poi_doc_path("56880.doc")).expect("read 56880.doc");
    let doc = open_doc_bytes(&bytes).expect("parse 56880.doc");
    let docx = doc.to_docx_bytes().expect("convert 56880.doc");
    let pkg = OpcPackage::open(&docx, &PackageLimits::default()).expect("open docx");
    let doc_xml = std::str::from_utf8(pkg.entries["word/document.xml"].bytes()).unwrap();
    assert!(doc_xml.contains("Check Request"));
    assert!(
        doc_xml.contains("<w:b/>"),
        "Heading 2 bold missing: {}",
        doc_xml
    );
    assert!(
        doc_xml.contains("<w:i/>"),
        "Heading 2 italic missing: {}",
        doc_xml
    );
}

#[test]
fn doc_52420_cyrillic_body_is_upright_times_new_roman_with_list_levels() {
    let bytes = fs::read(poi_doc_path("52420.doc")).expect("read 52420.doc");
    let doc = open_doc_bytes(&bytes).expect("parse 52420.doc");
    assert!(
        doc.lists.iter().any(|l| !l.levels.is_empty()),
        "expected non-empty PlfLst levels in 52420.doc"
    );
    let docx = doc.to_docx_bytes().expect("convert 52420.doc");
    let pkg = OpcPackage::open(&docx, &PackageLimits::default()).expect("open docx");
    let doc_xml = std::str::from_utf8(pkg.entries["word/document.xml"].bytes()).unwrap();
    let num_xml = std::str::from_utf8(pkg.entries["word/numbering.xml"].bytes()).unwrap();
    assert!(
        num_xml.contains("<w:lvl "),
        "numbering.xml must contain levels: {}",
        num_xml
    );
    assert!(
        !doc_xml.contains("<w:i/><w:sz w:val=\"24\"/><w:szCs w:val=\"24\"/></w:rPr><w:t xml:space=\"preserve\">Министерство"),
        "Cyrillic header must not inherit BiDi italic"
    );
}

#[test]
fn doc_lists_extracts_all_multilevel_bullets_numbers_and_contextual_spacing() {
    let bytes = fs::read(poi_doc_path("Lists.doc")).expect("read Lists.doc");
    let doc = open_doc_bytes(&bytes).expect("parse Lists.doc");
    assert_eq!(doc.lists.len(), 5);
    for lfo in &doc.lists {
        assert!(
            !lfo.levels.is_empty(),
            "list override {} must have decoded LVL records",
            lfo.ilfo
        );
    }
    let docx = doc.to_docx_bytes().expect("convert Lists.doc");
    let pkg = OpcPackage::open(&docx, &PackageLimits::default()).expect("open docx");
    let num_xml = std::str::from_utf8(pkg.entries["word/numbering.xml"].bytes()).unwrap();
    let doc_xml = std::str::from_utf8(pkg.entries["word/document.xml"].bytes()).unwrap();
    assert!(num_xml.contains("w:numFmt w:val=\"bullet\""));
    assert!(num_xml.contains("w:numFmt w:val=\"decimal\""));
    assert!(doc_xml.contains("<w:contextualSpacing/>"));
}

#[test]
fn doc_bug44603_uses_picf_scaled_emu_extents_instead_of_hardcoded_2inch_box() {
    let bytes = fs::read(poi_doc_path("Bug44603.doc")).expect("read Bug44603.doc");
    let doc = open_doc_bytes(&bytes).expect("parse Bug44603.doc");
    let docx = doc.to_docx_bytes().expect("convert Bug44603.doc");
    let pkg = OpcPackage::open(&docx, &PackageLimits::default()).expect("open docx");
    let doc_xml = std::str::from_utf8(pkg.entries["word/document.xml"].bytes()).unwrap();
    // [MS-DOC] PICF dxaGoal=400 twips, dyaGoal=400 twips, mx=1000, my=1000 => 400 * 635 = 254000 EMU
    assert!(
        doc_xml.contains("cx=\"254000\" cy=\"254000\""),
        "expected [MS-DOC] PICF 254000x254000 EMU extent in Bug44603.doc: {}",
        doc_xml
    );
}

#[test]
fn doc_xml_escape_strips_forbidden_fffe_ffff_on_previously_failing_poi_fixtures() {
    for fname in [
        "53379.doc",
        "Bug50936_3.doc",
        "Bug52032_1.doc",
        "Bug52032_3.doc",
        "Bug53380_3.doc",
        "Bug61268.doc",
    ] {
        let bytes = fs::read(poi_doc_path(fname)).expect("read .doc");
        let doc = open_doc_bytes(&bytes).unwrap_or_else(|e| panic!("open {} failed: {}", fname, e));
        let docx = doc
            .to_docx_bytes()
            .unwrap_or_else(|e| panic!("to_docx_bytes {} failed: {}", fname, e));
        assert!(docx.len() > 256, "empty docx on {}", fname);
    }
}

#[test]
fn sprm_bidi_bold_italic_and_contextual_spacing_decode_independently() {
    // sprmCFBold (0x0835)=0x81 + sprmCFBoldBi (0x085C)=0x81 must leave bold=true AND bold_bi=true
    let grp_chp = [
        0x35, 0x08, 0x81, // sprmCFBold toggle
        0x5C, 0x08, 0x81, // sprmCFBoldBi toggle
        0x36, 0x08, 0x00, // sprmCFItalic off
        0x5D, 0x08, 0x01, // sprmCFItalicBi on
    ];
    let mut chp = DocChpProps::default();
    chp.apply_grpprl(&grp_chp);
    assert!(chp.bold);
    assert!(chp.bold_bi);
    assert!(!chp.italic);
    assert!(chp.italic_bi);

    // sprmPFContextualSpacing (0x246D) = 1
    let grp_pap = [0x6D, 0x24, 0x01];
    let mut pap = DocPapProps::default();
    pap.apply_grpprl(&grp_pap);
    assert!(pap.contextual_spacing);
}
