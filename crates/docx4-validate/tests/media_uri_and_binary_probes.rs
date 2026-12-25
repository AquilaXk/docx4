// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine integration tests for `docx4-validate` binary media probes, URI resolution,
//! ODTTF font validation, ODF/RTF admission, and WordML 2003 / FlatOPC validators.

use docx4_validate::font_odttf_validator::{
    deobfuscate_odttf_header, verify_sfnt_directory_and_core_tables,
};
use docx4_validate::media_admission::{
    audit_media_part_admission, inspect_media_bytes, MediaSafetyLimits,
};
use docx4_validate::odf_rtf_container_admission::{
    validate_odf_archive_admission, validate_rtf_stream_admission,
};
use docx4_validate::png_jpeg_gif_bmp_probe::{
    probe_bmp_stream_deep, probe_gif_stream_deep, probe_jpeg_stream_deep, probe_png_stream_deep,
};
use docx4_validate::tiff_bigtiff_probe::{probe_tiff_or_bigtiff, validate_tiff_media_part};
use docx4_validate::uri_resolution::{
    decode_percent_encoded_utf8, inspect_opc_part_name_syntax, resolve_pack_relative_target,
    validate_external_uri_syntax,
};
use docx4_validate::webp_emf_wmf_cgm_probe::{
    probe_binary_cgm_stream, probe_emf_metafile_stream, probe_webp_riff_stream,
    probe_wmf_metafile_stream,
};
use docx4_validate::wordml2003_flatopc_validator::validate_flat_opc_or_wordml2003_xml;
use docx4_validate::{ValidationReport, WordConformanceTier};
use docx4_xml::XmlLimits;

fn minimal_valid_png_1x1() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let ihdr = [
        0, 0, 0, 1, // width=1
        0, 0, 0, 1, // height=1
        8, 2, 0, 0, 0, // 8-bit RGB
    ];
    push_png_chunk(&mut out, b"IHDR", &ihdr);
    let idat = docx4_opc::zlib_ffi::deflate_zlib(&[0, 255, 0, 0], 6).unwrap();
    push_png_chunk(&mut out, b"IDAT", &idat);
    push_png_chunk(&mut out, b"IEND", &[]);
    out
}

fn push_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let mut crc_in = Vec::with_capacity(4 + payload.len());
    crc_in.extend_from_slice(tag);
    crc_in.extend_from_slice(payload);
    let crc = docx4_opc::zlib_ffi::crc32_ieee(&crc_in);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn minimal_valid_bmp_2x2() -> Vec<u8> {
    let mut bmp = vec![0u8; 70];
    bmp[0..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&70u32.to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes()); // BITMAPINFOHEADER
    bmp[18..22].copy_from_slice(&2i32.to_le_bytes()); // width
    bmp[22..26].copy_from_slice(&2i32.to_le_bytes()); // height
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes()); // planes
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes()); // bpp
    bmp
}

fn minimal_valid_gif_2x2() -> Vec<u8> {
    let mut g = Vec::new();
    g.extend_from_slice(b"GIF89a");
    g.extend_from_slice(&2u16.to_le_bytes());
    g.extend_from_slice(&2u16.to_le_bytes());
    g.push(0x00); // packed
    g.push(0x00); // bg
    g.push(0x00); // aspect
                  // Minimal 2x2 Image Descriptor (0x2C) + LZW min code size + 1 sub-block + terminator
    g.push(0x2C);
    g.extend_from_slice(&0u16.to_le_bytes()); // left
    g.extend_from_slice(&0u16.to_le_bytes()); // top
    g.extend_from_slice(&2u16.to_le_bytes()); // width
    g.extend_from_slice(&2u16.to_le_bytes()); // height
    g.push(0x00); // packed
    g.push(0x02); // LZW min code size
    g.push(0x02); // sub-block len
    g.extend_from_slice(&[0x44, 0x01]);
    g.push(0x00); // block terminator
    g.push(0x3B); // trailer
    g
}

fn minimal_valid_jpeg_header_8x6() -> Vec<u8> {
    vec![
        0xFF, 0xD8, // SOI
        0xFF, 0xC0, 0x00, 0x0B, 0x08, // SOF0, len=11, 8-bit
        0x00, 0x06, // height=6
        0x00, 0x08, // width=8
        0x01, 0x01, 0x11, 0x00, // 1 component
        0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, // SOS
        0x00, // scan byte
        0xFF, 0xD9, // EOI
    ]
}

fn minimal_valid_tiff_le() -> Vec<u8> {
    let mut t = Vec::new();
    t.extend_from_slice(b"II"); // little-endian
    t.extend_from_slice(&42u16.to_le_bytes());
    t.extend_from_slice(&8u32.to_le_bytes()); // IFD0 at offset 8
    t.extend_from_slice(&2u16.to_le_bytes()); // 2 entries
                                              // Tag 256 ImageWidth = 16 (SHORT=3)
    t.extend_from_slice(&256u16.to_le_bytes());
    t.extend_from_slice(&3u16.to_le_bytes());
    t.extend_from_slice(&1u32.to_le_bytes());
    t.extend_from_slice(&16u16.to_le_bytes());
    t.extend_from_slice(&0u16.to_le_bytes());
    // Tag 257 ImageLength = 12 (SHORT=3)
    t.extend_from_slice(&257u16.to_le_bytes());
    t.extend_from_slice(&3u16.to_le_bytes());
    t.extend_from_slice(&1u32.to_le_bytes());
    t.extend_from_slice(&12u16.to_le_bytes());
    t.extend_from_slice(&0u16.to_le_bytes());
    t.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0
    t
}

#[test]
fn uri_percent_decode_accepts_valid_utf8_and_rejects_invalid_sequences() {
    assert_eq!(
        decode_percent_encoded_utf8("word/doc%201.xml").unwrap(),
        "word/doc 1.xml"
    );
    assert_eq!(
        decode_percent_encoded_utf8("word/%ED%95%9C%EA%B8%80.xml").unwrap(),
        "word/한글.xml"
    );
    assert!(decode_percent_encoded_utf8("bad%2").is_err());
    assert!(decode_percent_encoded_utf8("bad%ZZ.xml").is_err());
    assert!(decode_percent_encoded_utf8("bad%FF%FE.xml").is_err());
}

#[test]
fn uri_opc_part_name_syntax_flags_backslashes_traversal_and_control_chars() {
    assert!(inspect_opc_part_name_syntax("word/document.xml").is_empty());
    assert!(!inspect_opc_part_name_syntax("word\\document.xml").is_empty());
    assert!(!inspect_opc_part_name_syntax("word/../secret.xml").is_empty());
    assert!(!inspect_opc_part_name_syntax("word/doc.xml#frag").is_empty());
    assert!(!inspect_opc_part_name_syntax("word//doc.xml").is_empty());
    assert!(!inspect_opc_part_name_syntax("").is_empty());
}

#[test]
fn uri_relative_target_resolution_blocks_root_escape_and_resolves_nested_paths() {
    assert_eq!(
        resolve_pack_relative_target("word/charts", "../embeddings/book.xlsx").unwrap(),
        "word/embeddings/book.xlsx"
    );
    assert_eq!(
        resolve_pack_relative_target("word", "/word/styles.xml").unwrap(),
        "word/styles.xml"
    );
    assert!(resolve_pack_relative_target("word", "../../etc/passwd").is_err());
}

#[test]
fn external_uri_syntax_allows_https_mailto_and_flags_dangerous_schemes() {
    assert!(validate_external_uri_syntax("https://example.org/docs?id=1").is_none());
    assert!(validate_external_uri_syntax("mailto:user@example.org").is_none());
    assert!(validate_external_uri_syntax("\\\\fileserver\\share\\doc.docx").is_some());
    assert!(validate_external_uri_syntax("C:\\Windows\\win.ini").is_some());
    assert!(validate_external_uri_syntax("").is_some());
}

#[test]
fn probe_png_accepts_valid_1x1_and_rejects_bad_magic_and_zero_dimensions() {
    let png = minimal_valid_png_1x1();
    let diag = probe_png_stream_deep(&png).expect("valid 1x1 PNG");
    assert_eq!(diag.width, 1);
    assert_eq!(diag.height, 1);

    assert!(probe_png_stream_deep(b"not a png").is_err());
    let mut bad_dim = png.clone();
    bad_dim[16..20].copy_from_slice(&0u32.to_be_bytes());
    assert!(probe_png_stream_deep(&bad_dim).is_err());
}

#[test]
fn probe_jpeg_accepts_valid_sof0_and_rejects_truncated_stream() {
    let jpg = minimal_valid_jpeg_header_8x6();
    let diag = probe_jpeg_stream_deep(&jpg).expect("valid JPEG");
    assert_eq!(diag.width, 8);
    assert_eq!(diag.height, 6);

    assert!(probe_jpeg_stream_deep(b"\xFF\xD8").is_err());
    assert!(probe_jpeg_stream_deep(b"JUNK").is_err());
}

#[test]
fn probe_gif_and_bmp_validate_headers_and_reject_corrupt_streams() {
    let gif = minimal_valid_gif_2x2();
    let g_diag = probe_gif_stream_deep(&gif).expect("valid GIF");
    assert_eq!((g_diag.width, g_diag.height), (2, 2));
    assert!(probe_gif_stream_deep(b"GIF99a").is_err());

    let bmp = minimal_valid_bmp_2x2();
    let b_diag = probe_bmp_stream_deep(&bmp).expect("valid BMP");
    assert_eq!((b_diag.width, b_diag.height), (2, 2));
    assert!(probe_bmp_stream_deep(b"BM\x00\x00").is_err());
}

#[test]
fn probe_tiff_and_bigtiff_validate_ifd_and_reject_invalid_magic() {
    let tiff = minimal_valid_tiff_le();
    let probe = probe_tiff_or_bigtiff(&tiff).expect("valid TIFF");
    assert_eq!(probe.width, 16);
    assert_eq!(probe.height, 12);

    let mut rep = ValidationReport::default();
    let res = validate_tiff_media_part("word/media/img.tiff", &tiff, &mut rep);
    assert!(res.is_some());
    assert!(rep.is_word_editable_clean());

    assert!(probe_tiff_or_bigtiff(b"XX\x00\x00").is_err());
}

#[test]
fn probe_webp_emf_wmf_cgm_validate_minimal_headers_and_reject_garbage() {
    // WebP VP8L minimal header
    let mut webp = Vec::new();
    webp.extend_from_slice(b"RIFF");
    webp.extend_from_slice(&20u32.to_le_bytes());
    webp.extend_from_slice(b"WEBP");
    webp.extend_from_slice(b"VP8L");
    webp.extend_from_slice(&8u32.to_le_bytes());
    webp.push(0x2F);
    webp.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    assert!(probe_webp_riff_stream(&webp).is_ok());
    assert!(probe_webp_riff_stream(b"RIFF\x00\x00\x00\x00JUNK").is_err());

    // EMF minimal EMR_HEADER (88 bytes) + EMR_EOF (20 bytes)
    let mut emf = vec![0u8; 108];
    emf[0..4].copy_from_slice(&1u32.to_le_bytes()); // EMR_HEADER
    emf[4..8].copy_from_slice(&88u32.to_le_bytes()); // record size
    emf[8..12].copy_from_slice(&0i32.to_le_bytes());
    emf[12..16].copy_from_slice(&0i32.to_le_bytes());
    emf[16..20].copy_from_slice(&100i32.to_le_bytes());
    emf[20..24].copy_from_slice(&50i32.to_le_bytes());
    emf[40..44].copy_from_slice(b" EMF");
    emf[48..52].copy_from_slice(&108u32.to_le_bytes()); // nBytes
    emf[52..56].copy_from_slice(&2u32.to_le_bytes()); // nRecords
    emf[88..92].copy_from_slice(&14u32.to_le_bytes()); // EMR_EOF
    emf[92..96].copy_from_slice(&20u32.to_le_bytes()); // size=20
    emf[104..108].copy_from_slice(&20u32.to_le_bytes()); // nSizeLast=20
    assert!(probe_emf_metafile_stream(&emf).is_ok());
    assert!(probe_emf_metafile_stream(b"not emf").is_err());

    // Aldus Placeable WMF header
    let mut wmf = vec![0u8; 40];
    wmf[0..4].copy_from_slice(&0x9AC6CDD7u32.to_le_bytes());
    wmf[6..8].copy_from_slice(&0i16.to_le_bytes());
    wmf[8..10].copy_from_slice(&0i16.to_le_bytes());
    wmf[10..12].copy_from_slice(&200i16.to_le_bytes());
    wmf[12..14].copy_from_slice(&100i16.to_le_bytes());
    wmf[14..16].copy_from_slice(&96u16.to_le_bytes());
    // Compute Aldus XOR checksum of first 10 u16 words
    let mut xsum = 0u16;
    for w in 0..10 {
        xsum ^= u16::from_le_bytes([wmf[w * 2], wmf[w * 2 + 1]]);
    }
    wmf[20..22].copy_from_slice(&xsum.to_le_bytes());
    // Standard WMF header at offset 22
    wmf[22..24].copy_from_slice(&1u16.to_le_bytes()); // type=memory
    wmf[24..26].copy_from_slice(&9u16.to_le_bytes()); // header size=9 words
    wmf[26..28].copy_from_slice(&0x0300u16.to_le_bytes()); // version 3.0
    assert!(probe_wmf_metafile_stream(&wmf).is_ok());
    assert!(probe_wmf_metafile_stream(b"bad wmf").is_err());

    // CGM Begin Metafile (class 0, id 1, param len 4)
    let cgm = [0x00u8, 0x24, b'T', b'e', b's', b't', 0x00, 0x40];
    assert!(probe_binary_cgm_stream(&cgm).is_ok());
    assert!(probe_binary_cgm_stream(&[]).is_err());
}

#[test]
fn media_admission_detects_mime_mismatch_and_oversized_media() {
    let png = minimal_valid_png_1x1();
    let insp = inspect_media_bytes("word/media/image1.png", &png);
    assert_eq!(insp.dimensions, Some((1, 1)));

    let mut rep = ValidationReport::default();
    audit_media_part_admission(
        "word/media/image1.jpg",
        "image/jpeg",
        &png,
        &MediaSafetyLimits::default(),
        &mut rep,
    );
    assert!(
        !rep.findings.is_empty(),
        "expected MIME/magic mismatch finding for PNG declared as image/jpeg"
    );

    let mut rep_ok = ValidationReport::default();
    audit_media_part_admission(
        "word/media/image1.png",
        "image/png",
        &png,
        &MediaSafetyLimits::default(),
        &mut rep_ok,
    );
    assert!(rep_ok.is_word_editable_clean());
}

#[test]
fn odttf_deobfuscation_is_involution_and_sfnt_verifier_rejects_truncated_data() {
    let guid = "12345678-9ABC-DEF0-1234-56789ABCDEF0";
    let mut orig = vec![0x00u8; 64];
    orig[0..4].copy_from_slice(&[0x00, 0x01, 0x00, 0x00]); // TrueType sfnt magic
    for (i, b) in orig.iter_mut().enumerate().skip(4) {
        *b = (i as u8).wrapping_mul(7);
    }
    let obf = deobfuscate_odttf_header(&orig, guid).expect("obfuscate");
    assert_ne!(&obf[..32], &orig[..32]);
    assert_eq!(&obf[32..], &orig[32..]);
    let restored = deobfuscate_odttf_header(&obf, guid).expect("deobfuscate");
    assert_eq!(restored, orig);

    assert!(deobfuscate_odttf_header(&[0u8; 16], guid).is_none());
    assert!(deobfuscate_odttf_header(&orig, "not-a-guid").is_none());
    assert!(verify_sfnt_directory_and_core_tables(&[0u8; 8]).is_err());
    assert!(verify_sfnt_directory_and_core_tables(b"INVALID_SFNT_HEADER_DATA").is_err());
}

#[test]
fn rtf_and_odf_admission_validators_classify_valid_and_corrupt_streams() {
    let good_rtf = br"{\rtf1\ansi\deff0 {\fonttbl {\f0 Times New Roman;}} Hello world!}";
    let rtf_audit = validate_rtf_stream_admission(good_rtf);
    assert!(rtf_audit.structurally_admissible);
    assert!(rtf_audit.anomalies.is_empty());

    let bad_rtf = br"{\rtf1\ansi unclosed brace {";
    let rtf_bad = validate_rtf_stream_admission(bad_rtf);
    assert!(!rtf_bad.structurally_admissible || !rtf_bad.anomalies.is_empty());

    let not_odf = validate_odf_archive_admission(b"not a zip archive");
    assert!(!not_odf.structurally_admissible);
}

#[test]
fn flatopc_and_wordml2003_validator_handles_valid_and_dtd_xml() {
    let flat_opc = br#"<?xml version="1.0" encoding="UTF-8"?>
<?mso-application progid="Word.Document"?>
<pkg:package xmlns:pkg="http://schemas.microsoft.com/office/2006/xmlPackage">
  <pkg:part pkg:name="/_rels/.rels" pkg:contentType="application/vnd.openxmlformats-package.relationships+xml">
    <pkg:xmlData>
      <Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
        <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
      </Relationships>
    </pkg:xmlData>
  </pkg:part>
  <pkg:part pkg:name="/word/document.xml" pkg:contentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml">
    <pkg:xmlData>
      <w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
        <w:body><w:p><w:r><w:t>FlatOPC OK</w:t></w:r></w:p></w:body>
      </w:document>
    </pkg:xmlData>
  </pkg:part>
</pkg:package>"#;
    let (rep, audit) = validate_flat_opc_or_wordml2003_xml(flat_opc, &XmlLimits::default());
    assert!(rep.is_word_editable_clean(), "findings: {:?}", rep.findings);
    assert!(audit.extracted_parts_count >= 1);

    let dtd_xml = br#"<?xml version="1.0"?><!DOCTYPE pkg:package [<!ENTITY x "y">]><pkg:package/>"#;
    let (dtd_rep, _) = validate_flat_opc_or_wordml2003_xml(dtd_xml, &XmlLimits::default());
    assert_eq!(dtd_rep.worst_tier, WordConformanceTier::OpenRefusedFatal);
}
