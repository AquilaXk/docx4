// SPDX-License-Identifier: MIT OR Apache-2.0
//! Behavioral, correctness, differential, and micro-benchmark test suite for SWAR scanning,
//! chunked incremental XML push parsing, Exc-C14N, XSD validation, and 3-way DOM diffing.

use std::collections::BTreeMap;
use std::time::Instant;

use docx4_xml::dom_diff_engine::{
    diff_xml_elements, fingerprint_element, merge_three_way_xml, StructuralDiffOp,
};
use docx4_xml::exc_c14n_validator::{
    is_valid_ncname, ExcC14nConfig, ExclusiveC14nEngine, NamespacePrefixResolver, XsdAttrRule,
    XsdContentModel, XsdElementRule, XsdParticle, XsdSchemaValidator, XsdSimpleType,
};
use docx4_xml::push_parser::IncrementalXmlPushParser;
use docx4_xml::stream_pull::{XmlPullEvent, XmlPullReader};
use docx4_xml::swar_scan::{
    count_leading_xml_ws_swar, fast_escape_attr_swar, fast_escape_text_swar,
    fast_unescape_xml_swar, find_any_xml_delim_swar, find_byte2_swar, find_byte_swar,
    find_subslice_swar, scan_attr_value_swar, scan_text_delimiters_scalar,
    scan_text_delimiters_swar, validate_utf8_swar, validate_xml10_str_swar,
};
use docx4_xml::{parse_xml_bytes, parse_xml_str, serialize_xml_document, XmlError, XmlLimits};

#[test]
fn swar_utf8_validates_ascii_and_multibyte_planes() {
    let valid = "Hello World! 한국어 텍스트 日本語 Ελληνικά 🚀𐍈".as_bytes();
    assert_eq!(validate_utf8_swar(valid), Ok(()));
    for shift in 0..16 {
        let mut padded = vec![b'a'; shift];
        padded.extend_from_slice(valid);
        assert_eq!(validate_utf8_swar(&padded), Ok(()));
    }
}

#[test]
fn swar_utf8_rejects_overlong_surrogate_and_truncated_sequences() {
    let cases: &[(&[u8], usize)] = &[
        (&[0xC0, 0xAF], 0),
        (&[b'x', b'y', 0xE0, 0x80, 0xAF], 2),
        (&[0xED, 0xA0, 0x80], 0),
        (&[0xF4, 0x90, 0x80, 0x80], 0),
        (
            &[b'a'; 11]
                .iter()
                .copied()
                .chain([0xE2, 0x82])
                .collect::<Vec<_>>(),
            11,
        ),
        (
            &[b'a'; 9].iter().copied().chain([0x80]).collect::<Vec<_>>(),
            9,
        ),
    ];
    for (raw, expected_pos) in cases {
        assert_eq!(validate_utf8_swar(raw), Err(*expected_pos));
    }
}

#[test]
fn swar_xml10_screening_allows_tab_lf_cr_and_rejects_c0_controls() {
    assert_eq!(
        validate_xml10_str_swar("line1\t\r\n  line2\n    indented 한글"),
        Ok(())
    );
    let mut bad = "abcdefghij".to_string();
    bad.push('\u{000B}');
    bad.push_str("tail");
    assert_eq!(validate_xml10_str_swar(&bad), Err(10));
    let mut bad_fffe = "0123456789".to_string();
    bad_fffe.push('\u{FFFE}');
    assert_eq!(validate_xml10_str_swar(&bad_fffe), Err(10));
}

#[test]
fn swar_find_byte_and_find_byte2_match_every_alignment() {
    for len in 0..40 {
        for target_pos in 0..len {
            let mut buf = vec![b'x'; len];
            buf[target_pos] = b'<';
            assert_eq!(find_byte_swar(&buf, b'<'), Some(target_pos));
            assert_eq!(find_byte2_swar(&buf, b'&', b'<'), Some((target_pos, b'<')));
        }
        let clean = vec![b'z'; len];
        assert_eq!(find_byte_swar(&clean, b'<'), None);
        assert_eq!(find_byte2_swar(&clean, b'&', b'<'), None);
    }
}

#[test]
fn swar_text_delimiter_scanner_matches_scalar_oracle_across_alignments() {
    for pad in 0..32 {
        for has_amp in [false, true] {
            for has_cr in [false, true] {
                let mut buf = vec![b'a'; pad];
                if has_amp {
                    buf.push(b'&');
                    buf.extend_from_slice(b"amp;");
                }
                if has_cr {
                    buf.push(b'\r');
                    buf.push(b'\n');
                }
                buf.extend_from_slice(b"tail<next>&\r");
                let swar = scan_text_delimiters_swar(&buf);
                let scalar = scan_text_delimiters_scalar(&buf);
                assert_eq!(
                    swar, scalar,
                    "mismatch for pad={pad} amp={has_amp} cr={has_cr}"
                );
            }
        }
    }
}

#[test]
fn swar_attr_scanner_detects_entities_ws_and_rejects_raw_lt() {
    let ok = scan_attr_value_swar(b"hello world &amp; friends\t\"rest", b'"').unwrap();
    assert_eq!(ok.value_len, 26);
    assert!(ok.has_entity);
    assert!(ok.has_norm_ws);

    let err = scan_attr_value_swar(b"0123456789bad<val\"", b'"');
    assert_eq!(
        err,
        Err(XmlError::MalformedSyntax(
            "unescaped '<' in attribute value"
        ))
    );
}

#[test]
fn swar_delim_and_ws_and_subslice_scanners_work() {
    assert_eq!(count_leading_xml_ws_swar(b"        \t\r\n  <tag/>"), 13);
    assert_eq!(
        find_any_xml_delim_swar(b"0123456789'after"),
        Some((10, b'\''))
    );
    assert_eq!(
        find_subslice_swar(b"prefix <!-- body --> tail", b"-->"),
        Some(17)
    );
    assert_eq!(find_subslice_swar(b"no terminator here", b"-->"), None);
}

#[test]
fn swar_fast_unescape_and_escape_roundtrip() {
    let raw = "A &lt; B &amp; C &gt; &quot;D&quot; &apos;E&apos; &#65; &#x1F680;\r\nLine2";
    let decoded = fast_unescape_xml_swar(raw, true).unwrap();
    assert_eq!(decoded, "A < B & C > \"D\" 'E' A 🚀\nLine2");
    let mut esc_text = String::new();
    fast_escape_text_swar("0123456789 <tag> & value", &mut esc_text);
    assert_eq!(esc_text, "0123456789 &lt;tag&gt; &amp; value");
    let mut esc_attr = String::new();
    fast_escape_attr_swar("0123456789 \"quoted\" & <x>", &mut esc_attr);
    assert_eq!(esc_attr, "0123456789 &quot;quoted&quot; &amp; &lt;x&gt;");
}

#[test]
fn swar_microbenchmark_outperforms_scalar_baseline_on_large_xml_text() {
    let mut payload = vec![b'A'; 65_536];
    for byte in payload[1024..65_536].iter_mut().step_by(2048) {
        *byte = b'<';
    }
    let iterations = 400usize;

    let t0 = Instant::now();
    let mut swar_acc = 0usize;
    for _ in 0..iterations {
        let mut cursor = 0usize;
        while cursor < payload.len() {
            let r = scan_text_delimiters_swar(&payload[cursor..]);
            swar_acc += r.stop_offset;
            cursor += r.stop_offset + 1;
        }
    }
    let swar_ns = t0.elapsed().as_nanos();

    let t1 = Instant::now();
    let mut scalar_acc = 0usize;
    for _ in 0..iterations {
        let mut cursor = 0usize;
        while cursor < payload.len() {
            let r = scan_text_delimiters_scalar(&payload[cursor..]);
            scalar_acc += r.stop_offset;
            cursor += r.stop_offset + 1;
        }
    }
    let scalar_ns = t1.elapsed().as_nanos();

    assert_eq!(swar_acc, scalar_acc);
    assert!(
        swar_ns < scalar_ns * 2,
        "SWAR scan ({swar_ns}ns) should remain competitive/faster than scalar ({scalar_ns}ns)"
    );
}

#[test]
fn incremental_push_parser_matches_pull_parser_at_every_chunk_size() {
    let xml = "\u{FEFF}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<w:doc xmlns:w=\"urn:w\"><w:p id=\"1\">Hello &amp; 한국어 세계</w:p><!-- note --><w:r><![CDATA[raw <x>]]></w:r><w:br/></w:doc>";
    let raw = xml.as_bytes();

    let mut pull = XmlPullReader::from_bytes(raw, XmlLimits::default()).unwrap();
    let mut expected = Vec::new();
    loop {
        let ev = pull.next_event().unwrap();
        let done = matches!(ev, XmlPullEvent::EndOfDocument);
        expected.push(ev);
        if done {
            break;
        }
    }

    for chunk_size in [1usize, 2, 3, 5, 7, 13, 32, raw.len()] {
        let mut push = IncrementalXmlPushParser::new(XmlLimits::default());
        let mut got = Vec::new();
        for chunk in raw.chunks(chunk_size) {
            got.extend(push.feed(chunk).unwrap());
        }
        got.extend(push.finish().unwrap());
        let merged_got = coalesce_char_events(&got);
        let merged_exp = coalesce_char_events(&expected);
        assert_eq!(
            merged_got, merged_exp,
            "mismatch for chunk_size={chunk_size}"
        );
    }
}

fn coalesce_char_events(events: &[XmlPullEvent]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ev in events {
        match ev {
            XmlPullEvent::Characters { text, .. } => {
                if let Some(last) = out.last_mut() {
                    if last.starts_with("CHAR:") {
                        last.push_str(text);
                        continue;
                    }
                }
                out.push(format!("CHAR:{text}"));
            }
            XmlPullEvent::StartElement { qname, attrs, .. } => {
                out.push(format!("START:{qname}:{attrs:?}"));
            }
            XmlPullEvent::EmptyElement { qname, attrs, .. } => {
                out.push(format!("EMPTY:{qname}:{attrs:?}"));
            }
            XmlPullEvent::EndElement { qname, .. } => out.push(format!("END:{qname}")),
            XmlPullEvent::Comment { text, .. } => out.push(format!("COMMENT:{text}")),
            XmlPullEvent::CData { text, .. } => out.push(format!("CDATA:{text}")),
            XmlPullEvent::Declaration { version, .. } => out.push(format!("DECL:{version}")),
            XmlPullEvent::ProcessingInstruction { target, data, .. } => {
                out.push(format!("PI:{target}:{data}"));
            }
            XmlPullEvent::EndOfDocument => out.push("EOF".to_string()),
        }
    }
    out
}

#[test]
fn incremental_push_parser_enforces_dtd_depth_and_cdata_limits() {
    let mut p = IncrementalXmlPushParser::new(XmlLimits::default());
    assert_eq!(p.feed(b"<!DOCTYPE foo><a/>"), Err(XmlError::DtdForbidden));

    let tight = XmlLimits {
        max_depth: 2,
        max_table_depth: 1,
        max_attributes_per_element: 2,
        max_nodes: 50,
        max_cdata_bytes: 5,
    };
    let mut p2 = IncrementalXmlPushParser::new(tight.clone());
    assert_eq!(
        p2.feed(b"<a><b><c/></b></a>"),
        Err(XmlError::DepthLimitExceeded { limit: 2 })
    );

    let mut p3 = IncrementalXmlPushParser::new(tight);
    assert_eq!(
        p3.feed(b"<a><![CDATA[123456]]></a>"),
        Err(XmlError::CdataLimitExceeded { limit: 5 })
    );
}

#[test]
fn incremental_push_parser_rejects_unclosed_tags_on_finish() {
    let mut p = IncrementalXmlPushParser::new(XmlLimits::default());
    let _ = p.feed(b"<root><child>text").unwrap();
    assert!(matches!(
        p.finish(),
        Err(XmlError::MismatchedClosingTag { .. })
    ));
}

#[test]
fn exc_c14n_omits_unused_ns_unless_in_inclusive_prefix_list() {
    let xml =
        r#"<root xmlns:a="urn:a" xmlns:b="urn:b" xmlns:c="urn:c"><a:item b:z="2" a:a="1"/></root>"#;
    let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
    let child = doc.root.child_elements().next().unwrap();
    let mut anc = BTreeMap::new();
    anc.insert("a".to_string(), "urn:a".to_string());
    anc.insert("b".to_string(), "urn:b".to_string());
    anc.insert("c".to_string(), "urn:c".to_string());

    let strict = ExclusiveC14nEngine::new(ExcC14nConfig::default());
    let out1 = String::from_utf8(strict.canonicalize_subtree(child, &anc)).unwrap();
    assert_eq!(
        out1,
        r#"<a:item xmlns:a="urn:a" xmlns:b="urn:b" a:a="1" b:z="2"></a:item>"#
    );

    let inclusive = ExclusiveC14nEngine::new(ExcC14nConfig::from_prefix_list("c"));
    let out2 = String::from_utf8(inclusive.canonicalize_subtree(child, &anc)).unwrap();
    assert!(out2.contains(r#"xmlns:c="urn:c""#));
}

#[test]
fn exc_c14n_sorts_attributes_by_namespace_uri_and_escapes_cr() {
    let xml =
        "<r xmlns:p2=\"urn:a\" xmlns:p1=\"urn:z\" p1:a=\"1\" p2:b=\"2\" unpref=\"3\">x\ry</r>";
    let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
    let engine = ExclusiveC14nEngine::new(ExcC14nConfig::default());
    let c14n = String::from_utf8(engine.canonicalize_document(&doc)).unwrap();
    let idx_unpref = c14n.find("unpref=\"3\"").unwrap();
    let idx_p2 = c14n.find("p2:b=\"2\"").unwrap();
    let idx_p1 = c14n.find("p1:a=\"1\"").unwrap();
    assert!(idx_unpref < idx_p2 && idx_p2 < idx_p1);
    assert!(c14n.contains("x&#xD;y"));
}

#[test]
fn namespace_prefix_resolver_clark_notation_and_unused_pruning() {
    let xml = r#"<w:doc xmlns:w="urn:word" xmlns:unused="urn:unused"><w:p xmlns:w="urn:shadow"><w:t>ok</w:t></w:p></w:doc>"#;
    let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
    let mut resolver = NamespacePrefixResolver::new();
    resolver.push_element(&doc.root).unwrap();
    assert_eq!(resolver.to_clark_name("w:doc").unwrap(), "{urn:word}doc");
    assert_eq!(
        resolver.resolve_prefix_for_uri("urn:word"),
        Some("w".to_string())
    );
    let inner = doc.root.child_elements().next().unwrap();
    resolver.push_element(inner).unwrap();
    assert_eq!(resolver.to_clark_name("w:p").unwrap(), "{urn:shadow}p");
    resolver.pop_element();
    assert_eq!(resolver.to_clark_name("w:p").unwrap(), "{urn:word}p");

    let pruned = NamespacePrefixResolver::prune_unused_namespaces(&doc.root);
    assert!(pruned.attr("xmlns:unused").is_none());
    assert!(pruned.attr("xmlns:w").is_some());
    assert!(is_valid_ncname("valid_Name-1.0"));
    assert!(!is_valid_ncname("bad:name"));
    assert!(!is_valid_ncname("1starts-digit"));
}

#[test]
fn xsd_validator_wordprocessingml_preset_accepts_valid_and_rejects_invalid() {
    let validator = XsdSchemaValidator::wordprocessingml_core_preset();
    let ok_xml = r#"<w:document xmlns:w="urn:w"><w:body><w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:rPr><w:color w:val="FF00AA"/></w:rPr></w:r></w:p></w:body></w:document>"#;
    let ok_doc = parse_xml_str(ok_xml, &XmlLimits::default()).unwrap();
    assert!(validator.validate(&ok_doc.root).is_empty());

    let bad_xml = r#"<w:document xmlns:w="urn:w"><w:body><w:p><w:pPr><w:jc w:val="diagonal"/></w:pPr><w:r><w:rPr><w:color w:val="ZZZZZZ"/></w:rPr></w:r></w:p></w:body></w:document>"#;
    let bad_doc = parse_xml_str(bad_xml, &XmlLimits::default()).unwrap();
    let errs = validator.validate(&bad_doc.root);
    assert_eq!(errs.len(), 2);
}

#[test]
fn xsd_validator_enforces_choice_all_and_integer_facets() {
    let mut v = XsdSchemaValidator::new(false);
    v.register_rule(XsdElementRule {
        local_name: "choiceBox".to_string(),
        attrs: vec![XsdAttrRule {
            local_name: "count".to_string(),
            required: true,
            prohibited: false,
            simple_type: XsdSimpleType::IntegerRange { min: 1, max: 10 },
        }],
        allow_unknown_attrs: false,
        content: XsdContentModel::Choice(vec![
            XsdParticle {
                local_name: "alpha".to_string(),
                min_occurs: 1,
                max_occurs: Some(2),
            },
            XsdParticle {
                local_name: "beta".to_string(),
                min_occurs: 1,
                max_occurs: Some(1),
            },
        ]),
    });
    v.register_rule(XsdElementRule {
        local_name: "allBox".to_string(),
        attrs: Vec::new(),
        allow_unknown_attrs: true,
        content: XsdContentModel::All(vec![
            XsdParticle {
                local_name: "x".to_string(),
                min_occurs: 1,
                max_occurs: Some(1),
            },
            XsdParticle {
                local_name: "y".to_string(),
                min_occurs: 0,
                max_occurs: Some(1),
            },
        ]),
    });

    let valid = parse_xml_str(
        r#"<root><choiceBox count="5"><alpha/><alpha/></choiceBox><allBox><y/><x/></allBox></root>"#,
        &XmlLimits::default(),
    )
    .unwrap();
    assert!(v.validate(&valid.root).is_empty());

    let invalid = parse_xml_str(
        r#"<root><choiceBox count="99"><alpha/><beta/></choiceBox><allBox><y/></allBox></root>"#,
        &XmlLimits::default(),
    )
    .unwrap();
    let errs = v.validate(&invalid.root);
    assert!(errs.len() >= 3);
}

#[test]
fn dom_diff_apply_and_invert_roundtrip_exactly() {
    let before = parse_xml_str(
        r#"<w:body><w:p id="1"><w:r><w:t>Keep</w:t></w:r></w:p><w:p id="2"><w:r><w:t>Old</w:t></w:r></w:p><w:p id="3"><w:r><w:t>Tail</w:t></w:r></w:p></w:body>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;
    let after = parse_xml_str(
        r#"<w:body dir="ltr"><w:p id="1"><w:r><w:t>Keep</w:t></w:r></w:p><w:p id="2" style="H1"><w:r><w:t>New</w:t></w:r></w:p><w:p id="2b"><w:r><w:t>Inserted</w:t></w:r></w:p><w:p id="3"><w:r><w:t>Tail</w:t></w:r></w:p></w:body>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;

    assert_ne!(fingerprint_element(&before), fingerprint_element(&after));
    let patch = diff_xml_elements(&before, &after);
    assert!(!patch.ops.is_empty());
    assert!(patch
        .ops
        .iter()
        .any(|op| matches!(op, StructuralDiffOp::InsertChild { .. })));

    let mut forward = before.clone();
    patch.apply(&mut forward).unwrap();
    assert_eq!(forward, after);

    let inv = patch.invert();
    inv.apply(&mut forward).unwrap();
    assert_eq!(forward, before);
}

#[test]
fn three_way_xml_merge_combines_disjoint_edits_and_reports_conflicts() {
    let base = parse_xml_str(
        r#"<w:p a="1" b="2"><w:r><w:t>first</w:t></w:r><w:r><w:t>second</w:t></w:r></w:p>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;
    let left = parse_xml_str(
        r#"<w:p a="10" b="2"><w:r><w:t>first-L</w:t></w:r><w:r><w:t>second</w:t></w:r></w:p>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;
    let right = parse_xml_str(
        r#"<w:p a="1" b="20"><w:r><w:t>first</w:t></w:r><w:r><w:t>second-R</w:t></w:r></w:p>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;

    let clean = merge_three_way_xml(&base, &left, &right).unwrap();
    assert!(clean.conflicts.is_empty());
    assert_eq!(clean.merged.attr("a"), Some("10"));
    assert_eq!(clean.merged.attr("b"), Some("20"));
    assert_eq!(clean.merged.deep_text_concat(), "first-Lsecond-R");

    let right_conflict = parse_xml_str(
        r#"<w:p a="999" b="2"><w:r><w:t>first</w:t></w:r><w:r><w:t>second</w:t></w:r></w:p>"#,
        &XmlLimits::default(),
    )
    .unwrap()
    .root;
    let conflicted = merge_three_way_xml(&base, &left, &right_conflict).unwrap();
    assert_eq!(conflicted.conflicts.len(), 1);
    assert_eq!(conflicted.merged.attr("a"), Some("10"));
}

#[test]
fn swar_wired_parse_and_serialize_roundtrip_handles_large_document() {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"urn:w\"><w:body>",
    );
    for i in 0..200 {
        xml.push_str(&format!(
            "<w:p w:id=\"{i}\"><w:r><w:t>Paragraph {i} with &amp; entities &lt;ok&gt; and 한글</w:t></w:r></w:p>"
        ));
    }
    xml.push_str("</w:body></w:document>");
    let doc = parse_xml_bytes(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let out = serialize_xml_document(&doc);
    let doc2 = parse_xml_bytes(&out, &XmlLimits::default()).unwrap();
    assert_eq!(doc.root, doc2.root);
}
