use docx4_xml::{
    c14n_digest::{render_canonical_c14n, C14nOptions, CanonicalXmlMode},
    dom_patch::{
        apply_dom_edit, diff_xml_elements, measure_xml_tree_stats, normalize_whitespace_in_tree,
        resolve_element_at_path, DomEditOp,
    },
    mc_preprocessor::{preprocess_markup_compatibility, McCapabilityProfile},
    parse_xml_str, serialize_xml_document,
    stream_pull::{ScopedNamespaceStack, XmlPullEvent, XmlPullReader},
    stream_writer::{XmlStreamWriter, XmlWriterConfig},
    xpath_query::{compile_xpath, evaluate_xpath_text, mutate_xpath_value, parse_prefix_mappings},
    xsd_datatypes::{
        days_in_gregorian_month, decode_xsd_base64, decode_xsd_hex_binary, encode_xsd_base64,
        encode_xsd_hex_binary_upper, is_gregorian_leap_year, is_valid_bcp47_lang_tag,
        is_valid_st_guid, is_valid_xml_ncname, parse_st_on_off, parse_xsd_datetime,
    },
    XmlDocument, XmlElement, XmlError, XmlLimits,
};

#[test]
fn scoped_namespace_stack_shadows_and_pops_nested_bindings_accurately() {
    let mut stack = ScopedNamespaceStack::new();
    assert_eq!(stack.depth(), 0);
    assert_eq!(
        stack.resolve_prefix("xml"),
        Some("http://www.w3.org/XML/1998/namespace")
    );

    stack.push_scope(&[
        (String::from("xmlns"), String::from("urn:root:default")),
        (String::from("xmlns:w"), String::from("urn:word:main")),
    ]);
    assert_eq!(stack.depth(), 1);
    assert_eq!(stack.resolve_prefix(""), Some("urn:root:default"));
    assert_eq!(stack.resolve_prefix("w"), Some("urn:word:main"));
    assert_eq!(stack.resolve_qname("w:p").as_deref(), Some("urn:word:main"));

    stack.push_scope(&[
        (String::from("xmlns"), String::new()),
        (String::from("xmlns:w"), String::from("urn:word:override")),
        (String::from("xmlns:m"), String::from("urn:math:omml")),
    ]);
    assert_eq!(stack.depth(), 2);
    assert_eq!(stack.resolve_prefix(""), None);
    assert_eq!(stack.resolve_prefix("w"), Some("urn:word:override"));
    assert_eq!(stack.resolve_prefix("m"), Some("urn:math:omml"));
    assert_eq!(stack.active_bindings().len(), 3);

    stack.pop_scope();
    assert_eq!(stack.resolve_prefix(""), Some("urn:root:default"));
    assert_eq!(stack.resolve_prefix("w"), Some("urn:word:main"));
    assert_eq!(stack.resolve_prefix("m"), None);
}

#[test]
fn pull_reader_enforces_depth_node_and_attribute_budgets_and_utf8_bom() {
    let mut with_bom = vec![0xEF, 0xBB, 0xBF];
    with_bom.extend_from_slice(b"<root attr='ok'>payload</root>");
    let doc = XmlDocument::parse_streaming(&with_bom, &XmlLimits::default()).unwrap();
    assert_eq!(doc.root.local_name(), "root");
    assert_eq!(doc.root.attr("attr"), Some("ok"));
    assert_eq!(doc.root.deep_text_concat(), "payload");

    let tight_depth = XmlLimits {
        max_depth: 3,
        ..XmlLimits::default()
    };
    let deep_xml = b"<a><b><c><d/></c></b></a>";
    assert_eq!(
        XmlDocument::parse_streaming(deep_xml, &tight_depth),
        Err(XmlError::DepthLimitExceeded { limit: 3 })
    );

    let tight_attrs = XmlLimits {
        max_attributes_per_element: 2,
        ..XmlLimits::default()
    };
    let attr_flood = b"<el a='1' b='2' c='3'/>";
    assert_eq!(
        XmlDocument::parse_streaming(attr_flood, &tight_attrs),
        Err(XmlError::AttributeLimitExceeded { limit: 2 })
    );

    let tight_nodes = XmlLimits {
        max_nodes: 4,
        ..XmlLimits::default()
    };
    let node_flood = b"<r><i/><i/><i/><i/><i/></r>";
    assert_eq!(
        XmlDocument::parse_streaming(node_flood, &tight_nodes),
        Err(XmlError::NodeLimitExceeded { limit: 4 })
    );

    let mut reader =
        XmlPullReader::from_str_slice("<root>\n  <child/>\n</root>", XmlLimits::default());
    let mut saw_child_line = 0usize;
    loop {
        let ev = reader.next_event().unwrap();
        if let XmlPullEvent::EmptyElement { qname, .. } = &ev {
            if qname == "child" {
                saw_child_line = reader.cursor_position().1;
            }
        }
        if ev == XmlPullEvent::EndOfDocument {
            break;
        }
    }
    assert_eq!(saw_child_line, 2);
}

#[test]
fn pretty_and_compact_stream_writers_roundtrip_with_legacy_dom_serializer() {
    let mut pretty = XmlStreamWriter::with_config(XmlWriterConfig {
        emit_declaration: true,
        standalone_yes: false,
        sort_attributes: true,
        auto_preserve_space_on_w_t: true,
        pretty_indent_spaces: 2,
    });
    pretty.start_element(
        "pkg:package",
        &[
            ("xmlns:pkg", "urn:pkg:test"),
            (
                "xmlns:w",
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            ),
        ],
    );
    pretty.start_element("pkg:part", &[("pkg:name", "/word/document.xml")]);
    pretty.write_text_element("w:t", "  padded  ");
    pretty.empty_element("pkg:flag", &[("z", "last"), ("a", "first")]);
    pretty.end_element();
    pretty.end_element();

    let rendered = pretty.finish_string();
    assert!(rendered.contains("a=\"first\" z=\"last\""));
    assert!(rendered.contains("xml:space=\"preserve\""));

    let parsed = parse_xml_str(&rendered, &XmlLimits::default()).unwrap();
    let legacy_bytes = serialize_xml_document(&parsed);
    let mut reparsed = XmlDocument::parse_streaming(&legacy_bytes, &XmlLimits::default()).unwrap();
    normalize_whitespace_in_tree(&mut reparsed.root, false);
    assert_eq!(reparsed.root.deep_text_concat(), "  padded  ");
}

#[test]
fn dom_patch_whitespace_normalization_and_structural_tree_editing() {
    let raw = r#"<w:body xmlns:w="urn:w">
      <w:p w:id="p1">
        <w:r><w:t xml:space="preserve">   </w:t></w:r>
      </w:p>
      <w:p w:id="p2">
        <w:r><w:t>Hello</w:t></w:r>
      </w:p>
    </w:body>"#;
    let mut doc = parse_xml_str(raw, &XmlLimits::default()).unwrap();
    normalize_whitespace_in_tree(&mut doc.root, false);

    let first_t = resolve_element_at_path(&doc.root, &[0, 0, 0]).unwrap();
    assert_eq!(first_t.deep_text_concat(), "   ");

    let mut inserted_p = XmlElement::new("w:p");
    inserted_p.set_attr("w:id", "p3");
    assert!(apply_dom_edit(
        &mut doc.root,
        DomEditOp::InsertChild {
            parent_path: vec![],
            index: 2,
            element: inserted_p,
        }
    ));
    assert_eq!(doc.root.child_elements().count(), 3);

    assert!(apply_dom_edit(
        &mut doc.root,
        DomEditOp::RemoveAttribute {
            path: vec![1],
            name: String::from("w:id"),
        }
    ));
    assert_eq!(
        resolve_element_at_path(&doc.root, &[1])
            .unwrap()
            .attr("w:id"),
        None
    );

    let before = doc.root.clone();
    assert!(apply_dom_edit(
        &mut doc.root,
        DomEditOp::RemoveChild {
            parent_path: vec![],
            index: 2,
        }
    ));
    let delta = diff_xml_elements(&doc.root, &before);
    assert!(!delta.is_empty());
    let stats = measure_xml_tree_stats(&doc.root);
    assert!(stats.element_count >= 5);
}

#[test]
fn exclusive_c14n_omits_unused_ancestor_namespaces_while_inclusive_retains_them() {
    let raw = br#"<outer xmlns:unused="urn:unused:ns" xmlns:used="urn:used:ns">
      <used:inner z="9" a="1">value</used:inner>
    </outer>"#;
    let doc = XmlDocument::parse_streaming(raw, &XmlLimits::default()).unwrap();

    let inc = render_canonical_c14n(&doc, &C14nOptions::default());
    let inc_s = std::str::from_utf8(&inc).unwrap();
    assert!(inc_s.contains("xmlns:unused=\"urn:unused:ns\""));

    let mut exc_opts = C14nOptions {
        mode: CanonicalXmlMode::ExclusiveExcC14n,
        ..C14nOptions::default()
    };
    let exc = render_canonical_c14n(&doc, &exc_opts);
    let exc_s = std::str::from_utf8(&exc).unwrap();
    assert!(!exc_s.contains("xmlns:unused"));
    assert!(exc_s.contains("xmlns:used=\"urn:used:ns\""));

    exc_opts
        .inclusive_ns_prefixes
        .insert(String::from("unused"));
    let exc_forced = render_canonical_c14n(&doc, &exc_opts);
    let exc_forced_s = std::str::from_utf8(&exc_forced).unwrap();
    assert!(exc_forced_s.contains("xmlns:unused=\"urn:unused:ns\""));
}

#[test]
fn xpath_predicates_child_text_filters_and_xsd_calendar_boundaries() {
    let xml = r#"<catalog xmlns="urn:cat">
      <book isbn="111"><author>Kim</author><price>32000</price></book>
      <book isbn="222" featured="yes"><author>Lee</author><price>41000</price></book>
      <book isbn="333"><author>Park</author><price>28000</price></book>
    </catalog>"#;
    let mut doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
    let empty_map = parse_prefix_mappings("");

    assert!(compile_xpath("").is_err());
    assert!(compile_xpath("/catalog/book[0]").is_err());

    assert_eq!(
        evaluate_xpath_text(&doc.root, "/catalog/book[@featured]/price", &empty_map).unwrap(),
        Some(String::from("41000"))
    );
    assert_eq!(
        evaluate_xpath_text(&doc.root, "/catalog/book[author='Park']/price", &empty_map).unwrap(),
        Some(String::from("28000"))
    );

    assert!(mutate_xpath_value(
        &mut doc.root,
        "/catalog/book[author='Kim']/price",
        &empty_map,
        "35000"
    )
    .unwrap());
    assert_eq!(
        evaluate_xpath_text(&doc.root, "/catalog/book[@isbn='111']/price", &empty_map).unwrap(),
        Some(String::from("35000"))
    );

    assert!(is_gregorian_leap_year(2000));
    assert!(!is_gregorian_leap_year(1900));
    assert!(is_gregorian_leap_year(2024));
    assert_eq!(days_in_gregorian_month(2024, 2), Some(29));
    assert_eq!(days_in_gregorian_month(2025, 2), Some(28));
    assert_eq!(days_in_gregorian_month(2025, 13), None);

    let kst = parse_xsd_datetime("2026-12-23T22:15:30+09:00").unwrap();
    assert_eq!(kst.tz_offset_minutes, 540);
    assert_eq!(kst.format_w3cdtf(), "2026-12-23T22:15:30+09:00");

    for len in 0..25usize {
        let buf: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(17)).collect();
        let b64 = encode_xsd_base64(&buf);
        assert_eq!(decode_xsd_base64(&b64).as_deref(), Some(buf.as_slice()));
        let hx = encode_xsd_hex_binary_upper(&buf);
        assert_eq!(decode_xsd_hex_binary(&hx).as_deref(), Some(buf.as_slice()));
    }
    assert!(decode_xsd_base64("abc").is_none());
    assert!(decode_xsd_hex_binary("ABC").is_none());
    assert_eq!(parse_st_on_off(Some("invalid")), None);
    assert!(is_valid_st_guid("12345678-90ab-cdef-1234-567890abcdef"));
    assert!(is_valid_xml_ncname("_custom_tag.1"));
    assert!(is_valid_bcp47_lang_tag("zh-Hant-TW"));

    let mut strip_prof = McCapabilityProfile::word_2007_baseline();
    strip_prof.strip_ignorable_attributes = true;
    let mc_doc = parse_xml_str(
        r#"<w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
                xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
                xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"
                mc:Ignorable="w14" w14:paraId="12345678"><w:r><w:t>ok</w:t></w:r></w:p>"#,
        &XmlLimits::default(),
    )
    .unwrap();
    let stripped = preprocess_markup_compatibility(&mc_doc, &strip_prof).unwrap();
    assert_eq!(stripped.root.attr("w14:paraId"), None);
}
