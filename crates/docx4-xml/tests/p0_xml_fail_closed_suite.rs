// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_xml::{parse_xml_bytes, parse_xml_str, serialize_xml_document, XmlError, XmlLimits};

#[test]
fn rejects_multi_root_duplicate_attrs_nul_char_entity_cdata_overflow_and_out_of_scope_prefixes() {
    let lim = XmlLimits::default();

    assert!(parse_xml_str("<a/><b/>", &lim).is_err());
    assert!(parse_xml_str("<a></a><b></b>", &lim).is_err());
    assert!(parse_xml_str(r#"<a x="1" x="2"/>"#, &lim).is_err());
    assert!(parse_xml_str("<a>&#0;</a>", &lim).is_err());
    assert!(parse_xml_str("<a>&#x0;</a>", &lim).is_err());
    assert!(parse_xml_str("<a>&#xFFFF;</a>", &lim).is_err());
    assert!(parse_xml_str("<a>\u{0001}</a>", &lim).is_err());

    let small_cdata = XmlLimits {
        max_cdata_bytes: 8,
        ..XmlLimits::default()
    };
    assert!(matches!(
        parse_xml_str("<a><![CDATA[0123456789]]></a>", &small_cdata),
        Err(XmlError::CdataLimitExceeded { limit: 8 })
    ));

    let scoped_ok =
        r#"<root xmlns="urn:root"><child xmlns:cust="urn:cust"><cust:leaf/></child></root>"#;
    assert!(parse_xml_str(scoped_ok, &lim).is_ok());

    let out_of_scope = r#"<root xmlns="urn:root"><child xmlns:cust="urn:cust"><cust:leaf/></child><cust:escaped/></root>"#;
    assert!(matches!(
        parse_xml_str(out_of_scope, &lim),
        Err(XmlError::UndeclaredNamespacePrefix(p)) if p == "cust"
    ));
}

#[test]
fn parses_utf16le_and_utf16be_xml_and_serializes_without_root_loss() {
    let xml = "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>한글 UTF-16</w:t></w:r></w:p></w:body></w:document>";

    let mut u16le = vec![0xFFu8, 0xFE];
    for u in xml.encode_utf16() {
        u16le.extend_from_slice(&u.to_le_bytes());
    }
    let doc_le = parse_xml_bytes(&u16le, &XmlLimits::default()).unwrap();
    assert_eq!(doc_le.root.deep_text_concat(), "한글 UTF-16");

    let mut u16be = vec![0xFEu8, 0xFF];
    for u in xml.encode_utf16() {
        u16be.extend_from_slice(&u.to_be_bytes());
    }
    let doc_be = parse_xml_bytes(&u16be, &XmlLimits::default()).unwrap();
    assert_eq!(doc_be.root.deep_text_concat(), "한글 UTF-16");

    let roundtrip = serialize_xml_document(&doc_le);
    let reparsed = parse_xml_bytes(&roundtrip, &XmlLimits::default()).unwrap();
    assert_eq!(reparsed.root.deep_text_concat(), "한글 UTF-16");
}
