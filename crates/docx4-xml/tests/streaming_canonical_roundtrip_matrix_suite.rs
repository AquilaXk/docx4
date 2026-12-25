use docx4_xml::{
    c14n_digest::{
        canonical_c14n_sha256_base64, render_canonical_c14n, C14nOptions, CanonicalXmlMode,
    },
    dom_patch::{
        apply_dom_edit, diff_xml_elements, measure_xml_tree_stats, normalize_whitespace_in_tree,
        resolve_element_at_path, resolve_element_at_path_mut, DomEditOp,
    },
    mc_preprocessor::{preprocess_markup_compatibility, McCapabilityProfile},
    parse_xml_bytes, parse_xml_str, serialize_element, serialize_xml_document,
    stream_pull::{decode_xml_entities_strict, ScopedNamespaceStack, XmlPullEvent, XmlPullReader},
    stream_writer::{XmlStreamWriter, XmlWriterConfig},
    xpath_query::{compile_xpath, evaluate_xpath_text, parse_prefix_mappings},
    xsd_datatypes::{
        days_in_gregorian_month, decode_xsd_base64, decode_xsd_hex_binary, encode_xsd_base64,
        encode_xsd_hex_binary_upper, is_gregorian_leap_year, is_valid_bcp47_lang_tag,
        is_valid_st_guid, is_valid_xml_ncname, parse_st_on_off, parse_xsd_datetime,
    },
    NamespaceRegistry, XmlDocument, XmlElement, XmlError, XmlLimits, XmlNode,
};

#[test]
fn table_tree_construction_streaming_pull_dom_equivalence_and_c14n_stability() {
    let mut w = XmlStreamWriter::with_config(XmlWriterConfig {
        emit_declaration: true,
        standalone_yes: true,
        sort_attributes: true,
        auto_preserve_space_on_w_t: true,
        pretty_indent_spaces: 0,
    });
    w.start_element(
        "w:document",
        &[
            (
                "xmlns:w",
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            ),
            (
                "xmlns:r",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            ),
        ],
    );
    w.start_element("w:body", &[]);
    w.start_element("w:tbl", &[]);
    w.start_element("w:tblGrid", &[]);
    w.empty_element("w:gridCol", &[("w:w", "2880")]);
    w.empty_element("w:gridCol", &[("w:w", "4320")]);
    w.empty_element("w:gridCol", &[("w:w", "1800")]);
    w.end_element();

    for row in 0..8 {
        w.start_element("w:tr", &[("w:rsidTr", &format!("{:08X}", 1000 + row))]);
        for col in 0..3 {
            w.start_element("w:tc", &[]);
            w.start_element("w:tcPr", &[]);
            w.empty_element(
                "w:tcW",
                &[
                    ("w:type", "dxa"),
                    (
                        "w:w",
                        if col == 0 {
                            "2880"
                        } else if col == 1 {
                            "4320"
                        } else {
                            "1800"
                        },
                    ),
                ],
            );
            w.end_element();
            w.start_element("w:p", &[]);
            w.start_element("w:r", &[]);
            w.write_text_element("w:t", &format!(" Cell ({},{}) & <ok> ", row, col));
            w.end_element();
            w.end_element();
            w.end_element();
        }
        w.end_element();
    }
    w.end_element();
    w.end_element();
    w.end_element();

    let stream_bytes = w.finish_bytes();
    let dom_from_legacy = parse_xml_bytes(&stream_bytes, &XmlLimits::default()).unwrap();
    let dom_from_pull = XmlDocument::parse_streaming(&stream_bytes, &XmlLimits::default()).unwrap();

    assert_eq!(
        dom_from_legacy.root.deep_text_concat(),
        dom_from_pull.root.deep_text_concat()
    );
    assert_eq!(
        render_canonical_c14n(&dom_from_legacy, &C14nOptions::default()),
        render_canonical_c14n(&dom_from_pull, &C14nOptions::default())
    );
    assert_eq!(
        canonical_c14n_sha256_base64(&dom_from_legacy, &C14nOptions::default()),
        canonical_c14n_sha256_base64(&dom_from_pull, &C14nOptions::default())
    );

    let stats = measure_xml_tree_stats(&dom_from_pull.root);
    assert_eq!(stats.text_node_count, 24);
    assert!(stats.element_count > 140);
    assert_eq!(stats.max_depth, 8);
}

#[test]
fn namespace_registry_mutable_path_lenses_and_patch_replay_convergence() {
    let mut ns_reg = NamespaceRegistry::default();
    ns_reg.insert_or_keep(String::from("xmlns:w"), String::from("urn:w:first"));
    ns_reg.insert_or_keep(
        String::from("xmlns:w"),
        String::from("urn:w:second_ignored"),
    );
    assert_eq!(ns_reg.uri_for_prefix("w"), Some("urn:w:first"));

    let mut base = parse_xml_str(
        r#"<w:styles xmlns:w="urn:w">
          <w:style w:type="paragraph" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
          <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>
        </w:styles>"#,
        &XmlLimits::default(),
    )
    .unwrap();
    normalize_whitespace_in_tree(&mut base.root, false);

    let mut target = base.clone();
    if let Some(h1_el) = resolve_element_at_path_mut(&mut target.root, &[1]) {
        h1_el.set_attr("w:customStyle", "1");
        let mut qfmt = XmlElement::new("w:qFormat");
        qfmt.set_attr("w:val", "true");
        h1_el.children.push(XmlNode::Element(qfmt));
    }
    let mut title_style = XmlElement::new("w:style");
    title_style.set_attr("w:type", "paragraph");
    title_style.set_attr("w:styleId", "Title");
    target.root.children.push(XmlNode::Element(title_style));

    let script = diff_xml_elements(&base.root, &target.root);
    assert!(!script.is_empty());
    for op in script {
        assert!(apply_dom_edit(&mut base.root, op));
    }
    assert_eq!(base.canonical_bytes(), target.canonical_bytes());

    assert!(!apply_dom_edit(
        &mut base.root,
        DomEditOp::SetAttribute {
            path: vec![99, 99],
            name: String::from("bad"),
            value: String::from("1"),
        }
    ));
    assert!(resolve_element_at_path(&base.root, &[2]).is_some());

    let mut elem_str = String::new();
    serialize_element(&base.root, &mut elem_str);
    assert!(elem_str.contains("w:styleId=\"Title\""));
    let doc_bytes = serialize_xml_document(&base);
    assert!(!doc_bytes.is_empty());
}

#[test]
fn hostile_malformed_xml_inputs_return_structured_errors_without_panicking() {
    let malformed_cases: &[&[u8]] = &[
        b"",
        b"   ",
        b"<unclosed",
        b"<tag attr=unquoted/>",
        b"<tag attr=\"unterminated/>",
        b"<tag attr=\"bad < lt\"/>",
        b"<!-- unterminated comment",
        b"<![CDATA[ unterminated cdata",
        b"<?pi unterminated",
        b"</orphanClose>",
        b"<a/><b/>",
        b"stray text <a/>",
        b"<a>&unknownEntity;</a>",
        b"<a>&#x110000;</a>",
        b"<a>&#999999999;</a>",
        b"<?xml version='1.0' badattr?><a/>",
        &[0xFF, 0xFE, 0x3C, 0x61, 0x2F, 0x3E],
    ];

    for (idx, raw) in malformed_cases.iter().enumerate() {
        let res = XmlDocument::parse_streaming(raw, &XmlLimits::default());
        assert!(
            res.is_err(),
            "expected malformed case #{} to fail cleanly, got {:?}",
            idx,
            res
        );
    }

    assert_eq!(
        XmlDocument::parse_streaming(b"<!ENTITY boom 'x'><a/>", &XmlLimits::default()),
        Err(XmlError::DtdForbidden)
    );
}

#[test]
fn combined_pull_mc_xpath_c14n_and_xsd_validation_workflow() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<pkg:manifest xmlns:pkg="urn:contoso:pkg"
              xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
              xmlns:v2="urn:contoso:pkg:v2"
              mc:Ignorable="v2">
  <pkg:meta created="2024-02-29T12:00:00Z" lang="ko-KR" active="on" guid="{12345678-ABCD-4321-8888-112233445566}"/>
  <mc:AlternateContent>
    <mc:Choice Requires="v2">
      <pkg:payload encoding="base64">RG9jeDRDb3Jl</pkg:payload>
    </mc:Choice>
    <mc:Fallback>
      <pkg:payload encoding="hex">446F63783446616C6C6261636B</pkg:payload>
    </mc:Fallback>
  </mc:AlternateContent>
</pkg:manifest>"#;

    let mut pull = XmlPullReader::from_bytes(xml, XmlLimits::default()).unwrap();
    let mut ns_check = ScopedNamespaceStack::new();
    ns_check.push_scope(&[(String::from("xmlns:pkg"), String::from("urn:contoso:pkg"))]);
    assert_eq!(ns_check.resolve_prefix("pkg"), Some("urn:contoso:pkg"));

    let mut tag_total = 0usize;
    loop {
        match pull.next_event().unwrap() {
            XmlPullEvent::StartElement { .. } | XmlPullEvent::EmptyElement { .. } => tag_total += 1,
            XmlPullEvent::EndOfDocument => break,
            _ => {}
        }
    }
    assert_eq!(tag_total, 7);

    let parsed = XmlDocument::parse_streaming(xml, &XmlLimits::default()).unwrap();
    let mut prof_v2 = McCapabilityProfile::word_2024_desktop();
    prof_v2
        .understood_uris
        .insert(String::from("urn:contoso:pkg:v2"));
    let chosen_v2 = preprocess_markup_compatibility(&parsed, &prof_v2).unwrap();
    let map = parse_prefix_mappings("xmlns:p='urn:contoso:pkg'");

    let created_s = evaluate_xpath_text(&chosen_v2.root, "/p:manifest/p:meta/@created", &map)
        .unwrap()
        .unwrap();
    let dt = parse_xsd_datetime(&created_s).unwrap();
    assert!(is_gregorian_leap_year(dt.year));
    assert_eq!(days_in_gregorian_month(dt.year, dt.month), Some(29));

    let lang_s = evaluate_xpath_text(&chosen_v2.root, "/p:manifest/p:meta/@lang", &map)
        .unwrap()
        .unwrap();
    assert!(is_valid_bcp47_lang_tag(&lang_s));

    let active_s = evaluate_xpath_text(&chosen_v2.root, "/p:manifest/p:meta/@active", &map)
        .unwrap()
        .unwrap();
    assert_eq!(parse_st_on_off(Some(&active_s)), Some(true));

    let guid_s = evaluate_xpath_text(&chosen_v2.root, "/p:manifest/p:meta/@guid", &map)
        .unwrap()
        .unwrap();
    assert!(is_valid_st_guid(&guid_s));
    assert!(is_valid_xml_ncname("manifest"));

    let b64_payload = evaluate_xpath_text(&chosen_v2.root, "/p:manifest/p:payload", &map)
        .unwrap()
        .unwrap();
    let decoded = decode_xsd_base64(&b64_payload).unwrap();
    assert_eq!(decoded, b"Docx4Core");
    assert_eq!(encode_xsd_base64(&decoded), b64_payload);

    let fallback_doc =
        preprocess_markup_compatibility(&parsed, &McCapabilityProfile::word_2024_desktop())
            .unwrap();
    let hex_payload = evaluate_xpath_text(&fallback_doc.root, "/p:manifest/p:payload", &map)
        .unwrap()
        .unwrap();
    let decoded_fb = decode_xsd_hex_binary(&hex_payload).unwrap();
    assert_eq!(decoded_fb, b"Docx4Fallback");
    assert_eq!(encode_xsd_hex_binary_upper(&decoded_fb), hex_payload);

    assert!(compile_xpath("/p:manifest/@created/p:illegalChild").is_ok());
    assert!(evaluate_xpath_text(
        &fallback_doc.root,
        "/p:manifest/@created/p:illegalChild",
        &map
    )
    .is_err());

    let exc = render_canonical_c14n(
        &chosen_v2,
        &C14nOptions {
            mode: CanonicalXmlMode::ExclusiveExcC14n,
            ..C14nOptions::default()
        },
    );
    assert!(!std::str::from_utf8(&exc).unwrap().contains("xmlns:v2"));
    assert_eq!(
        decode_xml_entities_strict("&lt;&gt;&amp;&apos;&quot;").unwrap(),
        "<>&'\""
    );
}
