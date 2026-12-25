// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine tests for `docx4-formats` RTF codec, TXT BOM/UTF-16/UTF-8 sniffing,
//! CSS computed cascade parser, tabular CSV/TSV/XLSX datasource, and BibTeX/TeX macro helpers.

use docx4_formats::bibtex_tex_macros::{
    parse_bibtex_database, resolve_tex_symbol_macro, serialize_bibtex_database,
};
use docx4_formats::css_computed_cascade::{
    normalize_css_color_hex, parse_css_length_twip, parse_css_stylesheet_classes,
    parse_inline_css_declarations,
};
use docx4_formats::rtf::{export_docx_to_rtf_bytes, import_rtf_bytes_to_docx};
use docx4_formats::sheet_datasource::{
    parse_delimited_sheet, read_xlsx_sheets, serialize_delimited_sheet, write_xlsx_single_sheet,
};
use docx4_formats::txt_encoding::{
    decode_plain_text_bytes, decode_with_encoding, encode_with_encoding, sniff_text_encoding,
    sniff_text_encoding_detailed, TextEncoding,
};
use docx4_formats::{docx_bytes_to_ir, import_markdown_bytes_to_docx};

#[test]
fn rtf_export_and_import_roundtrip_preserves_formatted_paragraphs() {
    let docx = import_markdown_bytes_to_docx(
        b"# RTF Specification Test\n\n**Bold text** and plain text.\n",
    )
    .expect("md to docx");
    let rtf = export_docx_to_rtf_bytes(&docx).expect("export rtf");
    let rtf_str = std::str::from_utf8(&rtf).unwrap();
    assert!(rtf_str.starts_with(r"{\rtf1"));
    assert!(rtf_str.contains("RTF Specification Test"));

    let re_docx = import_rtf_bytes_to_docx(&rtf).expect("import rtf");
    let ir = docx_bytes_to_ir(&re_docx).expect("ir from rtf");
    assert!(!ir.blocks.is_empty());
}

#[test]
fn txt_encoding_sniffer_detects_utf8_bom_utf16le_utf16be_and_roundtrips() {
    let sample = "Hello 세계 2026!";

    let utf8_bom = encode_with_encoding(sample, TextEncoding::Utf8Bom);
    assert!(utf8_bom.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert_eq!(sniff_text_encoding(&utf8_bom), TextEncoding::Utf8Bom);
    assert_eq!(decode_plain_text_bytes(&utf8_bom).1, sample);

    let utf16_le = encode_with_encoding(sample, TextEncoding::Utf16Le);
    assert!(utf16_le.starts_with(&[0xFF, 0xFE]));
    let det_le = sniff_text_encoding_detailed(&utf16_le);
    assert_eq!(det_le.encoding, TextEncoding::Utf16Le);
    assert_eq!(
        decode_with_encoding(&utf16_le, TextEncoding::Utf16Le),
        sample
    );

    let utf16_be = encode_with_encoding(sample, TextEncoding::Utf16Be);
    assert!(utf16_be.starts_with(&[0xFE, 0xFF]));
    assert_eq!(sniff_text_encoding(&utf16_be), TextEncoding::Utf16Be);
    assert_eq!(decode_plain_text_bytes(&utf16_be).1, sample);

    let plain_utf8 = sample.as_bytes();
    assert_eq!(sniff_text_encoding(plain_utf8), TextEncoding::Utf8);
    assert_eq!(decode_plain_text_bytes(plain_utf8).1, sample);
}

#[test]
fn css_computed_cascade_parses_units_colors_inline_and_class_rules() {
    assert_eq!(parse_css_length_twip("12pt"), Some(240));
    assert_eq!(parse_css_length_twip("1in"), Some(1440));
    assert_eq!(parse_css_length_twip("96px"), Some(1440));
    assert_eq!(parse_css_length_twip("2.54cm"), Some(1440));
    assert!(parse_css_length_twip("invalid").is_none());

    assert_eq!(normalize_css_color_hex("#abc").as_deref(), Some("AABBCC"));
    assert_eq!(
        normalize_css_color_hex("#1f4e79").as_deref(),
        Some("1F4E79")
    );
    assert_eq!(
        normalize_css_color_hex("rgb(255, 0, 128)").as_deref(),
        Some("FF0080")
    );
    assert_eq!(normalize_css_color_hex("red").as_deref(), Some("FF0000"));

    let inline = parse_inline_css_declarations(
        "font-weight: bold; font-style: italic; color: #1F4E79; text-align: center; font-size: 14pt;",
    );
    assert_eq!(inline.bold, Some(true));
    assert_eq!(inline.italic, Some(true));
    assert_eq!(inline.color_hex.as_deref(), Some("1F4E79"));

    let classes = parse_css_stylesheet_classes(
        ".callout { color: #C55A11; font-weight: 700; } .note { font-style: italic; }",
    );
    assert!(classes.contains_key("callout"));
    assert!(classes.contains_key("note"));
    assert_eq!(classes["callout"].color_hex.as_deref(), Some("C55A11"));
}

#[test]
fn sheet_datasource_roundtrips_csv_tsv_and_xlsx_workbooks() {
    let csv = b"Name,Department,Score\nAlice,Engineering,98\n\"Bob, Jr.\",Design,92\n";
    let sheet = parse_delimited_sheet(csv, ',', "Scores");
    assert_eq!(sheet.headers, vec!["Name", "Department", "Score"]);
    assert_eq!(sheet.rows.len(), 2);
    let recs = sheet.record_maps();
    assert_eq!(recs.len(), 2);
    assert_eq!(recs[0].get("Name").map(String::as_str), Some("Alice"));
    assert_eq!(recs[1].get("Name").map(String::as_str), Some("Bob, Jr."));

    let re_csv = serialize_delimited_sheet(&sheet, ',');
    let re_sheet = parse_delimited_sheet(&re_csv, ',', "Scores");
    assert_eq!(re_sheet.rows, sheet.rows);

    let xlsx = write_xlsx_single_sheet(&sheet);
    assert!(xlsx.starts_with(b"PK\x03\x04"));
    let parsed_sheets = read_xlsx_sheets(&xlsx).expect("read xlsx sheets");
    assert_eq!(parsed_sheets.len(), 1);
    assert_eq!(parsed_sheets[0].rows.len(), 2);
    assert_eq!(parsed_sheets[0].rows[0][0], "Alice");
}

#[test]
fn bibtex_parser_serializer_and_tex_symbol_macro_resolver_roundtrip() {
    assert_eq!(resolve_tex_symbol_macro("alpha"), Some("α"));
    assert_eq!(resolve_tex_symbol_macro("infty"), Some("∞"));
    assert_eq!(resolve_tex_symbol_macro("leq"), Some("≤"));
    assert!(resolve_tex_symbol_macro("nonexistentMacro999").is_none());

    let bib = r#"
@article{knuth1984,
  author = {Donald E. Knuth},
  title = {Literate Programming},
  journal = {The Computer Journal},
  year = {1984}
}
@book{lamport1994,
  author = {Leslie Lamport},
  title = {LaTeX: A Document Preparation System},
  year = {1994}
}
"#;
    let entries = parse_bibtex_database(bib);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].cite_key, "knuth1984");
    assert_eq!(entries[1].cite_key, "lamport1994");
    let serialized = serialize_bibtex_database(&entries);
    let reparsed = parse_bibtex_database(&serialized);
    assert_eq!(reparsed.len(), 2);
    assert_eq!(reparsed[0].cite_key, "knuth1984");
}
