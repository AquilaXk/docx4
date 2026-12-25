use docx4_xml::{
    c14n_digest::{
        canonical_c14n_sha256_base64, render_canonical_c14n, sha256_digest_bytes, C14nOptions,
    },
    dom_patch::{apply_dom_edit, diff_xml_elements, measure_xml_tree_stats, DomEditOp},
    mc_preprocessor::{preprocess_markup_compatibility, McCapabilityProfile},
    parse_xml_bytes, parse_xml_str,
    stream_pull::{decode_xml_entities_strict, XmlPullEvent, XmlPullReader},
    stream_writer::{push_escaped_xml_attr, push_escaped_xml_text, XmlStreamWriter},
    xpath_query::{
        compile_xpath, evaluate_xpath_text, mutate_xpath_value, parse_prefix_mappings, XPathAxis,
    },
    xsd_datatypes::{
        decode_xsd_base64, decode_xsd_hex_binary, encode_xsd_base64, encode_xsd_hex_binary_upper,
        is_valid_bcp47_lang_tag, is_valid_st_guid, is_valid_xml_ncname, parse_st_on_off,
        parse_xsd_datetime,
    },
    XmlDocument, XmlElement, XmlLimits,
};

#[test]
fn xpath_wildcard_descendant_and_attribute_steps_bind_nested_custom_records() {
    let xml = r#"<ds:store xmlns:ds="urn:contoso:datastore" version="4.2">
      <ds:section code="SEC-A">
        <ds:field key="owner">Engineering</ds:field>
        <ds:field key="budget">98000000</ds:field>
      </ds:section>
      <ds:section code="SEC-B">
        <ds:field key="owner">Validation</ds:field>
        <ds:field key="budget">64000000</ds:field>
      </ds:section>
    </ds:store>"#;

    let mut doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
    let pfx = parse_prefix_mappings("xmlns:c='urn:contoso:datastore'");

    let compiled = compile_xpath("//c:section[@code='SEC-B']/c:field[@key='budget']").unwrap();
    assert!(compiled.absolute);
    assert_eq!(compiled.steps[0].axis, XPathAxis::DescendantOrSelf);

    assert_eq!(
        evaluate_xpath_text(
            &doc.root,
            "//c:section[@code='SEC-B']/c:field[@key='budget']",
            &pfx
        )
        .unwrap(),
        Some(String::from("64000000"))
    );
    assert_eq!(
        evaluate_xpath_text(&doc.root, "/c:store/@*", &pfx).unwrap(),
        Some(String::from("4.2"))
    );
    assert_eq!(
        evaluate_xpath_text(&doc.root, "/c:store/c:section[1]/@code", &pfx).unwrap(),
        Some(String::from("SEC-A"))
    );

    assert!(mutate_xpath_value(
        &mut doc.root,
        "//c:section[@code='SEC-A']/c:field[@key='owner']",
        &pfx,
        "Core Architecture"
    )
    .unwrap());
    assert_eq!(
        evaluate_xpath_text(
            &doc.root,
            "//c:section[@code='SEC-A']/c:field[@key='owner']",
            &pfx
        )
        .unwrap(),
        Some(String::from("Core Architecture"))
    );

    assert!(mutate_xpath_value(
        &mut doc.root,
        "/c:store/c:section[2]/@approved",
        &pfx,
        "true"
    )
    .unwrap());
    assert_eq!(
        evaluate_xpath_text(&doc.root, "/c:store/c:section[2]/@approved", &pfx).unwrap(),
        Some(String::from("true"))
    );
}

#[test]
fn nested_mc_alternate_content_cascades_across_choice_tiers_cleanly() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
            xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"
            xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
            xmlns:fut="urn:future:office:2040"
            mc:Ignorable="cx fut">
  <w:body>
    <mc:AlternateContent>
      <mc:Choice Requires="fut">
        <w:p><w:r><w:t>Future2040</w:t></w:r></w:p>
      </mc:Choice>
      <mc:Choice Requires="cx">
        <w:p><w:r><w:t>ChartEx2016</w:t></w:r></w:p>
      </mc:Choice>
      <mc:Fallback>
        <w:p><w:r><w:t>ClassicChart2007</w:t></w:r></w:p>
      </mc:Fallback>
    </mc:AlternateContent>
  </w:body>
</w:document>"#;

    let doc = parse_xml_bytes(xml, &XmlLimits::default()).unwrap();
    let res_2024 =
        preprocess_markup_compatibility(&doc, &McCapabilityProfile::word_2024_desktop()).unwrap();
    assert_eq!(res_2024.root.deep_text_concat().trim(), "ChartEx2016");

    let res_2007 =
        preprocess_markup_compatibility(&doc, &McCapabilityProfile::word_2007_baseline()).unwrap();
    assert_eq!(res_2007.root.deep_text_concat().trim(), "ClassicChart2007");
}

#[test]
fn escaping_crlf_normalization_and_multiblock_digest_invariants() {
    let mut attr_out = String::new();
    push_escaped_xml_attr(&mut attr_out, "a\"b&c<d>\te\nf\rg");
    assert_eq!(attr_out, "a&quot;b&amp;c&lt;d&gt;&#x9;e&#xA;f&#xD;g");

    let mut text_out = String::new();
    push_escaped_xml_text(&mut text_out, "x < y & y > z");
    assert_eq!(text_out, "x &lt; y &amp; y &gt; z");

    assert_eq!(
        decode_xml_entities_strict("line1\r\nline2\rline3").unwrap(),
        "line1\nline2\nline3"
    );

    let mut writer = XmlStreamWriter::new_ooxml();
    writer.start_element("w:document", &[("xmlns:w", "urn:w")]);
    writer.start_element("w:body", &[]);
    for i in 0..20 {
        writer.start_element("w:p", &[]);
        writer.write_text_element("w:t", &format!("Paragraph content block {}", i));
        writer.end_element();
    }
    writer.end_element();
    writer.end_element();
    let bytes = writer.finish_bytes();
    assert!(bytes.len() > 512);

    let doc = XmlDocument::parse_streaming(&bytes, &XmlLimits::default()).unwrap();
    let stats = measure_xml_tree_stats(&doc.root);
    assert_eq!(stats.element_count, 42);
    assert_eq!(stats.text_node_count, 20);

    let d1 = canonical_c14n_sha256_base64(&doc, &C14nOptions::default());
    let c14n = render_canonical_c14n(&doc, &C14nOptions::default());
    let d2 = encode_xsd_base64(&sha256_digest_bytes(&c14n));
    assert_eq!(d1, d2);
    assert_eq!(decode_xsd_base64(&d1).unwrap().len(), 32);

    let mut mutated = doc.root.clone();
    let mut extra = XmlElement::new("w:p");
    extra.set_attr("w:extra", "yes");
    apply_dom_edit(
        &mut mutated,
        DomEditOp::InsertChild {
            parent_path: vec![0],
            index: 0,
            element: extra,
        },
    );
    let patch_ops = diff_xml_elements(&doc.root, &mutated);
    assert!(!patch_ops.is_empty());

    let mut reader = XmlPullReader::from_bytes(&bytes, XmlLimits::default()).unwrap();
    let mut starts = 0usize;
    let mut ends = 0usize;
    loop {
        match reader.next_event().unwrap() {
            XmlPullEvent::StartElement { .. } => starts += 1,
            XmlPullEvent::EndElement { .. } => ends += 1,
            XmlPullEvent::EndOfDocument => break,
            _ => {}
        }
    }
    assert_eq!(starts, 42);
    assert_eq!(ends, 42);

    assert_eq!(parse_st_on_off(Some("yes")), Some(true));
    assert_eq!(parse_st_on_off(Some("no")), Some(false));
    assert!(parse_xsd_datetime("2026-06-15 08:30:00-05:00").is_some());
    assert!(!is_valid_st_guid("{12345678-90AB-CDEF-1234-567890ABCDEG}"));
    assert!(!is_valid_xml_ncname("-leading-hyphen"));
    assert!(!is_valid_bcp47_lang_tag("a"));
    let hex_rt = encode_xsd_hex_binary_upper(b"\x00\x7F\x80\xFF");
    assert_eq!(hex_rt, "007F80FF");
    assert_eq!(
        decode_xsd_hex_binary("00 7f 80 ff").as_deref(),
        Some(&b"\x00\x7F\x80\xFF"[..])
    );
}
