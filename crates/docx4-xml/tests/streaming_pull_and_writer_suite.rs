// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_xml::{
    c14n_digest::{
        canonical_c14n_sha256_base64, render_canonical_c14n, sha256_digest_bytes, C14nOptions,
        CanonicalXmlMode,
    },
    dom_patch::{apply_dom_edit, diff_xml_elements, measure_xml_tree_stats},
    stream_pull::{decode_xml_entities_strict, XmlPullEvent, XmlPullReader},
    stream_writer::{XmlStreamWriter, XmlWriterConfig},
    xsd_datatypes::{
        decode_xsd_base64, decode_xsd_hex_binary, encode_xsd_base64, encode_xsd_hex_binary_upper,
        is_valid_bcp47_lang_tag, is_valid_st_guid, is_valid_xml_ncname, parse_st_on_off,
        parse_xsd_datetime,
    },
    XmlDocument, XmlError, XmlLimits,
};

#[test]
fn streaming_pull_reader_tracks_scoped_namespaces_cdata_comments_and_entities() {
    let raw = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<!-- package header comment -->
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
  <?mso-application progid="Word.Document"?>
  <w:body>
    <w:p w:rsidR="00A1B2C3">
      <w:r><w:t xml:space="preserve">Alpha &amp; &#x03A9; &#945; </w:t></w:r>
      <w:r><w:t><![CDATA[Raw <tag> & literal]]></w:t></w:r>
      <m:oMath xmlns:m="http://purl.oclc.org/ooxml/officeDocument/math"><m:r><m:t>x+1</m:t></m:r></m:oMath>
    </w:p>
  </w:body>
</w:document>"#;

    let mut reader = XmlPullReader::from_bytes(raw, XmlLimits::default()).unwrap();
    let mut saw_decl = false;
    let mut saw_comment = false;
    let mut saw_pi = false;
    let mut saw_cdata = false;
    let mut math_ns_override = None;

    loop {
        match reader.next_event().unwrap() {
            XmlPullEvent::Declaration {
                version,
                encoding,
                standalone,
            } => {
                assert_eq!(version, "1.0");
                assert_eq!(encoding.as_deref(), Some("UTF-8"));
                assert_eq!(standalone, Some(true));
                saw_decl = true;
            }
            XmlPullEvent::Comment { text, .. } => {
                assert!(text.contains("package header"));
                saw_comment = true;
            }
            XmlPullEvent::ProcessingInstruction { target, data, .. } => {
                assert_eq!(target, "mso-application");
                assert!(data.contains("Word.Document"));
                saw_pi = true;
            }
            XmlPullEvent::StartElement {
                qname,
                namespace_uri,
                ..
            } => {
                if qname == "m:oMath" {
                    math_ns_override = namespace_uri;
                }
            }
            XmlPullEvent::CData { text, .. } => {
                assert_eq!(text, "Raw <tag> & literal");
                saw_cdata = true;
            }
            XmlPullEvent::EndOfDocument => break,
            _ => {}
        }
    }

    assert!(saw_decl && saw_comment && saw_pi && saw_cdata);
    assert_eq!(
        math_ns_override.as_deref(),
        Some("http://purl.oclc.org/ooxml/officeDocument/math")
    );

    let doc = XmlDocument::parse_streaming(raw, &XmlLimits::default()).unwrap();
    let full_text = doc.root.deep_text_concat();
    assert!(full_text.contains("Alpha & Ω α "));
    assert!(full_text.contains("Raw <tag> & literal"));
    assert!(full_text.contains("x+1"));
}

#[test]
fn streaming_pull_reader_rejects_dtd_deep_tables_duplicate_attrs_and_mismatched_tags() {
    let dtd = b"<!DOCTYPE foo [<!ENTITY xxe 'boom'>]><foo>&xxe;</foo>";
    let mut r_dtd = XmlPullReader::from_bytes(dtd, XmlLimits::default()).unwrap();
    assert_eq!(r_dtd.next_event(), Err(XmlError::DtdForbidden));

    let dup = b"<w:p w:id=\"1\" w:id=\"2\"/>";
    assert!(XmlDocument::parse_streaming(dup, &XmlLimits::default()).is_err());

    let mismatch = b"<w:p><w:r></w:p></w:r>";
    assert!(matches!(
        XmlDocument::parse_streaming(mismatch, &XmlLimits::default()),
        Err(XmlError::MismatchedClosingTag { .. })
    ));

    let mut deep_tbl = String::from("<w:document><w:body>");
    for _ in 0..26 {
        deep_tbl.push_str("<w:tbl><w:tr><w:tc>");
    }
    deep_tbl.push_str("<w:p/>");
    for _ in 0..26 {
        deep_tbl.push_str("</w:tc></w:tr></w:tbl>");
    }
    deep_tbl.push_str("</w:body></w:document>");
    assert!(matches!(
        XmlDocument::parse_streaming(deep_tbl.as_bytes(), &XmlLimits::default()),
        Err(XmlError::TableDepthLimitExceeded { .. })
    ));

    assert!(decode_xml_entities_strict("&#x00;").is_err());
    assert!(decode_xml_entities_strict("&#xD800;").is_err());
}

#[test]
fn stream_writer_auto_preserves_edge_spaces_and_roundtrips_cdata() {
    let mut w = XmlStreamWriter::with_config(XmlWriterConfig {
        sort_attributes: true,
        ..XmlWriterConfig::default()
    });
    w.start_element(
        "w:p",
        &[
            ("w:rsidR", "00112233"),
            (
                "xmlns:w",
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            ),
        ],
    );
    w.start_element("w:r", &[]);
    w.write_text_element("w:t", " leading and trailing ");
    w.end_element();
    w.start_element("w:r", &[]);
    w.start_element("w:t", &[]);
    w.write_cdata("a]]>b & <c>");
    w.end_element();
    w.end_element();
    w.end_element();

    let xml_bytes = w.finish_bytes();
    let xml_str = std::str::from_utf8(&xml_bytes).unwrap();
    assert!(xml_str.contains("xml:space=\"preserve\""));

    let reparsed = XmlDocument::parse_streaming(&xml_bytes, &XmlLimits::default()).unwrap();
    assert_eq!(
        reparsed.root.deep_text_concat(),
        " leading and trailing a]]>b & <c>"
    );
}

#[test]
fn c14n_canonicalization_and_sha256_vectors_match_nist_and_w3c_rules() {
    let empty_sha = sha256_digest_bytes(b"");
    assert_eq!(
        encode_xsd_hex_binary_upper(&empty_sha),
        "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"
    );
    let abc_sha = sha256_digest_bytes(b"abc");
    assert_eq!(
        encode_xsd_hex_binary_upper(&abc_sha),
        "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
    );

    let doc_a = XmlDocument::parse_streaming(
        br#"<?xml version="1.0"?><root b="2" a="1" xmlns:z="urn:z" xmlns="urn:def"><z:empty/></root>"#,
        &XmlLimits::default(),
    )
    .unwrap();
    let doc_b = XmlDocument::parse_streaming(
        br#"<root xmlns="urn:def" a="1" xmlns:z="urn:z" b="2"><z:empty></z:empty></root>"#,
        &XmlLimits::default(),
    )
    .unwrap();

    let c_a = render_canonical_c14n(&doc_a, &C14nOptions::default());
    let c_b = render_canonical_c14n(&doc_b, &C14nOptions::default());
    assert_eq!(c_a, c_b);
    assert_eq!(
        std::str::from_utf8(&c_a).unwrap(),
        r#"<root xmlns="urn:def" xmlns:z="urn:z" a="1" b="2"><z:empty></z:empty></root>"#
    );
    assert_eq!(doc_a.c14n_sha256_base64(), doc_b.c14n_sha256_base64());

    let exc_opts = C14nOptions {
        mode: CanonicalXmlMode::ExclusiveExcC14n,
        ..C14nOptions::default()
    };
    let d1 = canonical_c14n_sha256_base64(&doc_a, &exc_opts);
    assert!(!d1.is_empty());
}

#[test]
fn xsd_datatypes_and_dom_diff_patch_roundtrip_cleanly() {
    let dt = parse_xsd_datetime("2026-02-28T14:35:09Z").expect("valid UTC datetime");
    assert_eq!(dt.year, 2026);
    assert_eq!(dt.month, 2);
    assert_eq!(dt.day, 28);
    assert_eq!(dt.format_w3cdtf(), "2026-02-28T14:35:09Z");
    assert!(parse_xsd_datetime("2024-02-29T23:59:59+09:00").is_some());
    assert!(parse_xsd_datetime("2025-02-29T10:00:00Z").is_none());

    assert_eq!(parse_st_on_off(None), Some(true));
    assert_eq!(parse_st_on_off(Some("true")), Some(true));
    assert_eq!(parse_st_on_off(Some("0")), Some(false));
    assert!(is_valid_st_guid("{D5CDD505-2E9C-101B-9397-08002B2CF9AE}"));
    assert!(!is_valid_st_guid("not-a-guid"));
    assert!(is_valid_xml_ncname("Heading_1"));
    assert!(!is_valid_xml_ncname("1bad"));
    assert!(is_valid_bcp47_lang_tag("ko-KR"));
    assert!(is_valid_bcp47_lang_tag("en-US"));
    assert!(!is_valid_bcp47_lang_tag("123-bad"));

    let payload = b"Office Open XML C14N & Base64 Payload!";
    let b64 = encode_xsd_base64(payload);
    assert_eq!(decode_xsd_base64(&b64).as_deref(), Some(&payload[..]));
    let hex = encode_xsd_hex_binary_upper(payload);
    assert_eq!(decode_xsd_hex_binary(&hex).as_deref(), Some(&payload[..]));

    let mut old_doc = XmlDocument::parse_streaming(
        br#"<w:p w:id="1"><w:r><w:t>Before</w:t></w:r></w:p>"#,
        &XmlLimits::default(),
    )
    .unwrap();
    let new_doc = XmlDocument::parse_streaming(
        br#"<w:p w:id="2" w:flag="on"><w:r><w:t>After</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#,
        &XmlLimits::default(),
    )
    .unwrap();

    let ops = diff_xml_elements(&old_doc.root, &new_doc.root);
    assert!(!ops.is_empty());
    for op in ops {
        assert!(apply_dom_edit(&mut old_doc.root, op));
    }
    assert_eq!(old_doc.canonical_bytes(), new_doc.canonical_bytes());

    let stats = measure_xml_tree_stats(&old_doc.root);
    assert_eq!(stats.element_count, 4);
    assert_eq!(stats.max_depth, 3);
    assert_eq!(old_doc.root.attr_on_off("w:flag"), Some(true));
}
