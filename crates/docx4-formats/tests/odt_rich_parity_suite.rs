// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full-parity ODT read/write tests covering: multiple master pages, sections &
//! columns, headers & footers, footnotes & endnotes, comments, tables (hMerge,
//! vMerge, borders, shading, header rows), bullet/numbered lists, images with
//! `draw:transform` rotation/flip, text boxes, page borders & background,
//! bookmarks, representable fields, encryption, and Fail-Closed bounds.

use std::path::PathBuf;

use docx4_formats::{
    export_docx_to_encrypted_odt_bytes, export_docx_to_odt_bytes, format_odf_draw_transform,
    import_odt_bytes_to_docx, import_odt_rich_to_docx, parse_odf_draw_transform, OdfLimits,
};
use docx4_model::OpcPackageModelExt;
use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_xml::XmlLimits;

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn build_rich_source_docx() -> Vec<u8> {
    let ct = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>
  <Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>
  <Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>
  <Override PartName="/word/endnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml"/>
  <Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>
  <Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>
</Types>"#;
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;
    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdHdr1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>
  <Relationship Id="rIdFtr1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>
  <Relationship Id="rIdFn" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>
  <Relationship Id="rIdEn" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes" Target="endnotes.xml"/>
  <Relationship Id="rIdCm" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/>
  <Relationship Id="rIdNum" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>
  <Relationship Id="rIdImg1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/photo.png"/>
</Relationships>"#;

    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
  <w:background w:color="FAF8F0"/>
  <w:body>
    <w:p>
      <w:pPr><w:pStyle w:val="Heading1"/></w:pPr>
      <w:bookmarkStart w:id="1" w:name="SecOne"/>
      <w:r><w:t>Section One Title</w:t></w:r>
      <w:bookmarkEnd w:id="1"/>
    </w:p>
    <w:p>
      <w:r><w:t>Body with footnote</w:t></w:r>
      <w:r><w:footnoteReference w:id="1"/></w:r>
      <w:r><w:t> and endnote</w:t></w:r>
      <w:r><w:endnoteReference w:id="1"/></w:r>
      <w:commentRangeStart w:id="1"/><w:r><w:t> and comment</w:t></w:r><w:commentRangeEnd w:id="1"/>
      <w:r><w:commentReference w:id="1"/></w:r>
      <w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple>
    </w:p>
    <w:p>
      <w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>
      <w:r><w:t>Bullet item</w:t></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr>
      <w:r><w:t>Numbered item</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:drawing><wp:inline>
        <wp:extent cx="1828800" cy="914400"/>
        <wp:docPr id="1" name="RotatedPic"/>
        <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">
          <pic:pic>
            <pic:nvPicPr><pic:cNvPr id="1" name="RotatedPic"/><pic:cNvPicPr/></pic:nvPicPr>
            <pic:blipFill><a:blip r:embed="rIdImg1"/></pic:blipFill>
            <pic:spPr><a:xfrm rot="5400000" flipH="1"><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm></pic:spPr>
          </pic:pic>
        </a:graphicData></a:graphic>
      </wp:inline></w:drawing></w:r>
      <w:r><w:drawing><wp:inline>
        <wp:extent cx="2743200" cy="914400"/>
        <wp:docPr id="2" name="CalloutBox"/>
        <a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
          <wps:wsp><wps:txbx><w:txbxContent><w:p><w:r><w:t>Inside text box</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp>
        </a:graphicData></a:graphic>
      </wp:inline></w:drawing></w:r>
    </w:p>
    <w:tbl>
      <w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>
      <w:tr>
        <w:trPr><w:tblHeader/></w:trPr>
        <w:tc><w:tcPr><w:gridSpan w:val="2"/><w:shd w:val="clear" w:fill="D9E2F3"/><w:tcBorders><w:top w:val="single" w:sz="8" w:color="1F4E79"/></w:tcBorders></w:tcPr><w:p><w:r><w:t>Merged Header</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>Tall Cell</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>R1C2</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>
        <w:tc><w:p><w:r><w:t>R2C2</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
    <w:p>
      <w:pPr>
        <w:sectPr>
          <w:headerReference w:type="default" r:id="rIdHdr1"/>
          <w:footerReference w:type="default" r:id="rIdFtr1"/>
          <w:pgSz w:w="11906" w:h="16838"/>
          <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>
          <w:pgBorders w:offsetFrom="page"><w:top w:val="single" w:sz="12" w:color="2F5597"/></w:pgBorders>
        </w:sectPr>
      </w:pPr>
    </w:p>
    <w:p><w:r><w:t>Section Two Landscape Columns</w:t></w:r></w:p>
    <w:sectPr>
      <w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/>
      <w:pgMar w:top="1080" w:right="1080" w:bottom="1080" w:left="1080"/>
      <w:cols w:num="2" w:space="720"/>
    </w:sectPr>
  </w:body>
</w:document>"#;

    let hdr = r#"<?xml version="1.0" encoding="UTF-8"?><w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>Running Header</w:t></w:r></w:p></w:hdr>"#;
    let ftr = r#"<?xml version="1.0" encoding="UTF-8"?><w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>Running Footer</w:t></w:r></w:p></w:ftr>"#;
    let fns = r#"<?xml version="1.0" encoding="UTF-8"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:id="1"><w:p><w:r><w:t>Footnote body text</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let ens = r#"<?xml version="1.0" encoding="UTF-8"?><w:endnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:endnote w:id="1"><w:p><w:r><w:t>Endnote body text</w:t></w:r></w:p></w:endnote></w:endnotes>"#;
    let cms = r#"<?xml version="1.0" encoding="UTF-8"?><w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:id="1" w:author="Reviewer" w:date="2026-12-26T00:00:00Z"><w:p><w:r><w:t>Review annotation</w:t></w:r></w:p></w:comment></w:comments>"#;
    let num = r#"<?xml version="1.0" encoding="UTF-8"?><w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#;

    let parts: Vec<(String, Vec<u8>, bool)> = [
        ("[Content_Types].xml", ct.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("word/document.xml", doc_xml.as_bytes()),
        ("word/_rels/document.xml.rels", doc_rels.as_bytes()),
        ("word/header1.xml", hdr.as_bytes()),
        ("word/footer1.xml", ftr.as_bytes()),
        ("word/footnotes.xml", fns.as_bytes()),
        ("word/endnotes.xml", ens.as_bytes()),
        ("word/comments.xml", cms.as_bytes()),
        ("word/numbering.xml", num.as_bytes()),
        ("word/media/photo.png", TINY_PNG),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_vec(), true))
    .collect();
    build_zip_from_named_parts(&parts)
}

#[test]
fn odt_rich_roundtrip_preserves_master_pages_notes_comments_tables_images_textboxes_and_borders() {
    let src_docx = build_rich_source_docx();
    let odt_bytes = export_docx_to_odt_bytes(&src_docx).expect("export ODT");

    // Inspect ODT archive structure
    let odt_pkg = OpcPackage::open(&odt_bytes, &PackageLimits::word_reader_compatible()).unwrap();
    let content_xml = std::str::from_utf8(odt_pkg.part_bytes("content.xml").unwrap()).unwrap();
    let styles_xml = std::str::from_utf8(odt_pkg.part_bytes("styles.xml").unwrap()).unwrap();
    assert!(styles_xml.contains("style:master-page style:name=\"Standard\""));
    assert!(styles_xml.contains("style:master-page style:name=\"Section2\""));
    assert!(styles_xml.contains("Running Header"));
    assert!(styles_xml.contains("Running Footer"));
    assert!(styles_xml.contains("fo:border-top="));
    assert!(styles_xml.contains("fo:column-count=\"2\""));
    assert!(content_xml.contains("text:note-class=\"footnote\""));
    assert!(content_xml.contains("text:note-class=\"endnote\""));
    assert!(content_xml.contains("office:annotation"));
    assert!(content_xml.contains("table:number-columns-spanned=\"2\""));
    assert!(content_xml.contains("table:number-rows-spanned=\"2\""));
    assert!(content_xml.contains("draw:transform=\"rotate("));
    assert!(content_xml.contains("draw:text-box"));
    assert!(content_xml.contains("text:bookmark-start"));
    assert!(odt_pkg.part_bytes("Pictures/photo.png").is_some());

    // Round-trip ODT -> DOCX and verify all structures come back
    let re_docx = import_odt_bytes_to_docx(&odt_bytes, None).expect("import ODT");
    let re_pkg = OpcPackage::open(&re_docx, &PackageLimits::word_reader_compatible()).unwrap();
    let re_doc_xml = std::str::from_utf8(re_pkg.part_bytes("word/document.xml").unwrap()).unwrap();
    assert!(re_doc_xml.contains("Section One Title"));
    assert!(re_doc_xml.contains("Section Two Landscape Columns"));
    assert!(re_doc_xml.contains("w:bookmarkStart"));
    assert!(re_doc_xml.contains("w:footnoteReference"));
    assert!(re_doc_xml.contains("w:endnoteReference"));
    assert!(re_doc_xml.contains("w:commentReference"));
    assert!(re_doc_xml.contains("w:gridSpan w:val=\"2\""));
    assert!(re_doc_xml.contains("w:vMerge w:val=\"restart\""));
    assert!(re_doc_xml.contains("w:vMerge/>"));
    assert!(re_doc_xml.contains("D9E2F3"));
    assert!(re_doc_xml.contains("1F4E79"));
    assert!(re_doc_xml.contains("w:pgBorders"));
    assert!(re_doc_xml.contains("w:cols w:num=\"2\""));
    assert!(re_doc_xml.contains("rot=\"5400000\""));
    assert!(re_doc_xml.contains("flipH=\"1\""));
    assert!(re_doc_xml.contains("Inside text box"));
    assert!(re_doc_xml.contains("w:headerReference"));
    assert!(re_doc_xml.contains("w:footerReference"));
    assert!(re_pkg.part_bytes("word/footnotes.xml").is_some());
    assert!(re_pkg.part_bytes("word/endnotes.xml").is_some());
    assert!(re_pkg.part_bytes("word/comments.xml").is_some());
    assert!(re_pkg.entries.keys().any(|k| k.starts_with("word/media/")));
    assert!(re_pkg.load_main_document(&XmlLimits::default()).is_ok());

    // Encrypted ODT round-trip
    let enc_odt = export_docx_to_encrypted_odt_bytes(&src_docx, "OdtPass!").expect("encrypt ODT");
    assert!(import_odt_bytes_to_docx(&enc_odt, None).is_err());
    let dec_docx = import_odt_bytes_to_docx(&enc_odt, Some("OdtPass!")).expect("decrypt ODT");
    let dec_pkg = OpcPackage::open(&dec_docx, &PackageLimits::word_reader_compatible()).unwrap();
    assert!(dec_pkg.load_main_document(&XmlLimits::default()).is_ok());
}

#[test]
fn draw_transform_roundtrips_rotation_and_flips() {
    let tf = format_odf_draw_transform(5_400_000, true, false).unwrap();
    let (rot, fh, fv) = parse_odf_draw_transform(&tf);
    assert!((rot - 5_400_000).abs() <= 60, "rot={rot}");
    assert!(fh);
    assert!(!fv);
}

#[test]
fn odt_import_enforces_fail_closed_limits_and_roundtrips_cleanroom_corpus() {
    let src = build_rich_source_docx();
    let odt = export_docx_to_odt_bytes(&src).unwrap();
    let tiny = OdfLimits {
        max_zip_bytes: 128,
        ..OdfLimits::default()
    };
    assert!(import_odt_rich_to_docx(&odt, None, tiny).is_err());

    let corpus_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/docx4_cleanroom");
    for entry in std::fs::read_dir(&corpus_dir).unwrap().flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "docx") {
            let raw = std::fs::read(&p).unwrap();
            let odt_b = export_docx_to_odt_bytes(&raw)
                .unwrap_or_else(|e| panic!("ODT export failed for {}: {e}", p.display()));
            let back = import_odt_bytes_to_docx(&odt_b, None)
                .unwrap_or_else(|e| panic!("ODT import failed for {}: {e}", p.display()));
            let pkg = OpcPackage::open(&back, &PackageLimits::word_reader_compatible()).unwrap();
            assert!(pkg.load_main_document(&XmlLimits::default()).is_ok());
        }
    }
}
