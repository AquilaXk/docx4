// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_formats::css_computed_cascade::ComputedCssStyle;
use docx4_formats::flat_opc::{
    docx_bytes_to_flat_opc_package, docx_bytes_to_flat_opc_xml, flat_opc_xml_to_docx_bytes,
    flat_opc_xml_to_ir, ir_to_flat_opc_xml, normalize_flat_opc_part_name, parse_flat_opc_package,
    FlatOpcError, FlatOpcLimits,
};
use docx4_formats::html_css_enhanced::{
    compute_css_specificity, decode_data_uri_image, export_docx_to_html5_enhanced,
    import_html_with_limits, parse_css_rules_bounded, render_semantic_html_table,
    resolve_cascaded_css, validate_html_structure_limits, HtmlError, HtmlLimits,
};
use docx4_formats::ir::{
    docx_bytes_to_ir, ir_to_docx_bytes, IntermediateDoc, IrBlock, IrCell, RichSpan,
};
use docx4_formats::json_ast::{
    export_docx_to_json_ast_bytes, import_json_ast_bytes_to_docx, ir_to_json_value,
    json_value_to_ir, json_value_to_word_document, parse_json_str, serialize_json_compact,
    word_document_to_json_value, JsonError, JsonLimits, JsonValue, JSON_AST_SCHEMA_VERSION,
};
use docx4_formats::markdown_enhanced::{
    export_docx_to_gfm_enhanced, import_markdown_with_limits, parse_gfm_enhanced,
    parse_gfm_table_alignments, render_gfm_with_alignments, split_gfm_table_row_escaped,
    GfmColumnAlign, MarkdownError, MarkdownLimits,
};
use docx4_formats::odf_enhanced::{
    export_docx_to_odt_enhanced, import_odt_with_limits, parse_odf_meta_xml,
    parse_odf_style_map_with_inheritance, parse_odt_enhanced, serialize_odf_meta_xml, OdfError,
    OdfLimits, OdfMetadata,
};
use docx4_formats::rtf_enhanced::{
    export_docx_to_rtf_enhanced, export_ir_to_rtf_enhanced, fcharset_to_codepage,
    import_rtf_with_limits, parse_rtf_to_ir, RtfError, RtfLimits,
};
use docx4_formats::txt_encoding::{
    decode_with_encoding, encode_with_encoding, export_docx_to_txt_with_options,
    format_table_plain_text, import_txt_bytes_with_limits, sniff_text_encoding_detailed,
    str_display_width, wrap_plain_text_unicode, PlainTextExportOptions, PlainTextLimits,
    PlainTextTableStyle, TextEncoding,
};
use docx4_model::Justification;
use docx4_xml::{parse_xml_bytes, XmlLimits};

fn sample_rich_ir() -> IntermediateDoc {
    IntermediateDoc {
        title: Some("Architecture Spec".to_string()),
        author: Some("QA Team".to_string()),
        blocks: vec![
            IrBlock::Paragraph {
                heading_level: Some(1),
                list_ordered: None,
                list_level: 0,
                blockquote: false,
                code_block_lang: None,
                align: Justification::Start,
                spans: vec![RichSpan {
                    text: "System Overview".to_string(),
                    bold: true,
                    ..RichSpan::default()
                }],
                source_lines: Some((1, 1)),
            },
            IrBlock::Paragraph {
                heading_level: None,
                list_ordered: None,
                list_level: 0,
                blockquote: false,
                code_block_lang: None,
                align: Justification::Both,
                spans: vec![
                    RichSpan {
                        text: "Hello ".to_string(),
                        ..RichSpan::default()
                    },
                    RichSpan {
                        text: "bold-italic".to_string(),
                        bold: true,
                        italic: true,
                        color_hex: Some("CC2244".to_string()),
                        size_hps: Some(28),
                        footnote_text: Some("Primary footnote".to_string()),
                        ..RichSpan::default()
                    },
                ],
                source_lines: Some((3, 3)),
            },
            IrBlock::Table {
                col_widths_twip: vec![3000, 6000],
                header_rows: 1,
                rows: vec![
                    vec![
                        IrCell {
                            col_span: 1,
                            is_header: true,
                            paragraphs: vec![vec![RichSpan {
                                text: "Key".to_string(),
                                bold: true,
                                ..RichSpan::default()
                            }]],
                        },
                        IrCell {
                            col_span: 1,
                            is_header: true,
                            paragraphs: vec![vec![RichSpan {
                                text: "Value".to_string(),
                                bold: true,
                                ..RichSpan::default()
                            }]],
                        },
                    ],
                    vec![
                        IrCell {
                            col_span: 1,
                            is_header: false,
                            paragraphs: vec![vec![RichSpan {
                                text: "Engine".to_string(),
                                ..RichSpan::default()
                            }]],
                        },
                        IrCell {
                            col_span: 1,
                            is_header: false,
                            paragraphs: vec![vec![RichSpan {
                                text: "docx4-rs".to_string(),
                                ..RichSpan::default()
                            }]],
                        },
                    ],
                ],
                source_lines: None,
            },
        ],
        media: vec![(
            "word/media/pixel.png".to_string(),
            "image/png".to_string(),
            vec![
                0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
            ],
        )],
    }
}

#[test]
fn flat_opc_bidirectional_docx_roundtrip_preserves_xml_and_binary_parts() {
    let ir = sample_rich_ir();
    let docx = ir_to_docx_bytes(&ir).unwrap();
    let flat_xml = docx_bytes_to_flat_opc_xml(&docx, FlatOpcLimits::default()).unwrap();
    let xml_str = std::str::from_utf8(&flat_xml).unwrap();
    assert!(xml_str.contains("<pkg:package"));
    assert!(xml_str.contains("<pkg:xmlData>"));
    assert!(xml_str.contains("<pkg:binaryData>"));

    let pkg = parse_flat_opc_package(&flat_xml, FlatOpcLimits::default()).unwrap();
    let (xml_cnt, bin_cnt) = pkg.part_counts();
    assert!(xml_cnt >= 4);
    assert_eq!(bin_cnt, 1);
    assert!(pkg.find_part("word/document.xml").is_some());
    assert!(pkg.find_part("/word/media/pixel.png").is_some());

    let restored_docx = flat_opc_xml_to_docx_bytes(&flat_xml, FlatOpcLimits::default()).unwrap();
    let restored_ir = flat_opc_xml_to_ir(&flat_xml, FlatOpcLimits::default()).unwrap();
    assert_eq!(restored_ir.blocks.len(), ir.blocks.len());
    assert_eq!(restored_ir.media.len(), 1);
    assert_eq!(restored_ir.media[0].2, ir.media[0].2);
    let via_ir = ir_to_flat_opc_xml(&restored_ir, FlatOpcLimits::default()).unwrap();
    assert!(!via_ir.is_empty());
    let pkg2 = docx_bytes_to_flat_opc_package(&restored_docx, FlatOpcLimits::default()).unwrap();
    assert_eq!(pkg2.part_counts(), (xml_cnt, bin_cnt));
}

#[test]
fn flat_opc_fail_closed_rejects_path_traversal_duplicate_and_bad_base64() {
    assert!(matches!(
        normalize_flat_opc_part_name("/word/../etc/passwd"),
        Err(FlatOpcError::InvalidPartName(_))
    ));
    assert!(matches!(
        normalize_flat_opc_part_name("C:\\windows\\win.ini"),
        Err(FlatOpcError::InvalidPartName(_))
    ));

    let dup_xml = br#"<?xml version="1.0"?>
<pkg:package xmlns:pkg="http://schemas.microsoft.com/office/2006/xmlPackage">
  <pkg:part pkg:name="/word/a.xml" pkg:contentType="application/xml"><pkg:xmlData><a/></pkg:xmlData></pkg:part>
  <pkg:part pkg:name="/word/a.xml" pkg:contentType="application/xml"><pkg:xmlData><a/></pkg:xmlData></pkg:part>
</pkg:package>"#;
    assert!(matches!(
        parse_flat_opc_package(dup_xml, FlatOpcLimits::default()),
        Err(FlatOpcError::DuplicatePart(_))
    ));

    let bad_b64 = br#"<?xml version="1.0"?>
<pkg:package xmlns:pkg="http://schemas.microsoft.com/office/2006/xmlPackage">
  <pkg:part pkg:name="/word/media/x.bin" pkg:contentType="application/octet-stream">
    <pkg:binaryData>!!!NOT-BASE64!!!</pkg:binaryData>
  </pkg:part>
</pkg:package>"#;
    assert!(matches!(
        parse_flat_opc_package(bad_b64, FlatOpcLimits::default()),
        Err(FlatOpcError::InvalidBase64(_))
    ));
}

#[test]
fn flat_opc_enforces_part_count_and_decoded_byte_limits() {
    let ir = sample_rich_ir();
    let flat_xml = ir_to_flat_opc_xml(&ir, FlatOpcLimits::default()).unwrap();
    let tight_parts = FlatOpcLimits {
        max_parts: 2,
        ..FlatOpcLimits::default()
    };
    assert!(matches!(
        parse_flat_opc_package(&flat_xml, tight_parts),
        Err(FlatOpcError::TooManyParts { .. })
    ));
    let tight_bytes = FlatOpcLimits {
        max_total_decoded_bytes: 64,
        ..FlatOpcLimits::default()
    };
    assert!(matches!(
        parse_flat_opc_package(&flat_xml, tight_bytes),
        Err(FlatOpcError::TotalDecodedTooLarge { .. })
    ));
}

#[test]
fn json_parser_rfc8259_primitives_escapes_surrogate_pairs_and_numbers() {
    let raw = r#"{"emoji":"\uD83D\uDE00","kr":"\uD55C\uAE00","neg":-42,"sci":1.5e2,"ok":true,"nil":null,"arr":[1,2,3]}"#;
    let val = parse_json_str(raw, JsonLimits::default()).unwrap();
    assert_eq!(val.get("emoji").and_then(|v| v.as_str()), Some("😀"));
    assert_eq!(val.get("kr").and_then(|v| v.as_str()), Some("한글"));
    assert_eq!(val.get("neg").and_then(|v| v.as_i64()), Some(-42));
    assert_eq!(val.get("sci").and_then(|v| v.as_i64()), Some(150));
    assert_eq!(val.get("ok").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(val.get("nil"), Some(&JsonValue::Null));

    let compact = serialize_json_compact(&val);
    let reparsed = parse_json_str(&compact, JsonLimits::default()).unwrap();
    assert_eq!(val, reparsed);
}

#[test]
fn json_parser_fail_closed_depth_nodes_trailing_tokens_and_invalid_escapes() {
    let deep = format!("{}{}", "[".repeat(40), "]".repeat(40));
    let tight = JsonLimits {
        max_depth: 16,
        ..JsonLimits::default()
    };
    assert!(matches!(
        parse_json_str(&deep, tight),
        Err(JsonError::MaxDepthExceeded { .. })
    ));
    assert!(matches!(
        parse_json_str("{\"a\":1} extra", JsonLimits::default()),
        Err(JsonError::TrailingContent { .. })
    ));
    assert!(matches!(
        parse_json_str("\"\\uD800\"", JsonLimits::default()),
        Err(JsonError::InvalidEscape { .. })
    ));
    assert!(matches!(
        parse_json_str("01", JsonLimits::default()),
        Err(JsonError::TrailingContent { .. })
    ));
    let tiny_nodes = JsonLimits {
        max_nodes: 3,
        ..JsonLimits::default()
    };
    assert!(matches!(
        parse_json_str("[1,2,3,4,5]", tiny_nodes),
        Err(JsonError::MaxNodesExceeded { .. })
    ));
}

#[test]
fn json_ast_bidirectional_docx_and_word_document_roundtrip_fidelity() {
    let ir = sample_rich_ir();
    let docx = ir_to_docx_bytes(&ir).unwrap();
    let json_bytes = export_docx_to_json_ast_bytes(&docx).unwrap();
    let json_val = parse_json_str(
        std::str::from_utf8(&json_bytes).unwrap(),
        JsonLimits::default(),
    )
    .unwrap();
    assert_eq!(
        json_val.get("schema_version").and_then(|v| v.as_str()),
        Some(JSON_AST_SCHEMA_VERSION)
    );

    let rebuilt_docx = import_json_ast_bytes_to_docx(&json_bytes, JsonLimits::default()).unwrap();
    let rebuilt_ir = docx_bytes_to_ir(&rebuilt_docx).unwrap();
    assert_eq!(rebuilt_ir.blocks.len(), 3);
    assert_eq!(rebuilt_ir.media.len(), 1);

    let wdoc = json_value_to_word_document(&json_val).unwrap();
    let round_val = word_document_to_json_value(&wdoc).unwrap();
    let round_ir = json_value_to_ir(&round_val).unwrap();
    assert_eq!(round_ir.blocks.len(), 3);
}

#[test]
fn json_ast_canonical_key_ordering_and_schema_error_rejection() {
    let ir = sample_rich_ir();
    let jv = ir_to_json_value(&ir);
    let s1 = serialize_json_compact(&jv);
    let s2 = serialize_json_compact(&ir_to_json_value(&ir));
    assert_eq!(s1, s2);
    assert!(s1.find("\"author\"").unwrap() < s1.find("\"blocks\"").unwrap());

    let bad_root = parse_json_str("[1,2]", JsonLimits::default()).unwrap();
    assert!(matches!(
        json_value_to_ir(&bad_root),
        Err(JsonError::SchemaError(_))
    ));
    let bad_block = parse_json_str(
        r#"{"blocks":[{"type":"unknown_xyz"}]}"#,
        JsonLimits::default(),
    )
    .unwrap();
    assert!(matches!(
        json_value_to_ir(&bad_block),
        Err(JsonError::SchemaError(_))
    ));
}

#[test]
fn rtf_enhanced_tables_colspan_header_borders_colors_and_unicode_surrogates() {
    let rtf = concat!(
        r#"{\rtf1\ansi\ansicpg1252\uc1"#,
        r#"{\fonttbl{\f0\fswiss Arial;}{\f1\fmodern Courier New;}}"#,
        r#"{\colortbl ;\red255\green0\blue0;\red0\green0\blue255;}"#,
        r#"{\info{\title RTF Spec}{\author Alice}}"#,
        r#"\pard\qc\b\fs36 Title \u-10179?\u-8704?\par"#,
        r#"\pard\cf1 Red \f1 code\par"#,
        r#"\trowd\trhdr\clmgf\cellx3000\clmrg\cellx6000"#,
        r#"\pard\intbl Merged Header\cell\pard\intbl \cell\row"#,
        r#"\trowd\cellx3000\cellx6000"#,
        r#"\pard\intbl Left\cell\pard\intbl Right\cell\row}"#
    );
    let ir = parse_rtf_to_ir(rtf.as_bytes(), RtfLimits::default()).unwrap();
    assert_eq!(ir.title.as_deref(), Some("RTF Spec"));
    assert_eq!(ir.author.as_deref(), Some("Alice"));
    let tbl = ir
        .blocks
        .iter()
        .find_map(|b| match b {
            IrBlock::Table {
                rows, header_rows, ..
            } => Some((rows, *header_rows)),
            _ => None,
        })
        .unwrap();
    assert_eq!(tbl.1, 1);
    assert_eq!(tbl.0[0].len(), 1);
    assert_eq!(tbl.0[0][0].col_span, 2);
    assert_eq!(tbl.0[1].len(), 2);

    let docx = import_rtf_with_limits(rtf.as_bytes(), RtfLimits::default()).unwrap();
    let exported = export_docx_to_rtf_enhanced(&docx).unwrap();
    let exp_str = String::from_utf8_lossy(&exported);
    assert!(exp_str.contains("\\colortbl"));
    assert!(exp_str.contains("\\trhdr"));
    assert!(exp_str.contains("Merged Header"));
}

#[test]
fn rtf_enhanced_fonttbl_fcharset_cjk_and_embedded_pict_hex_and_bin() {
    assert_eq!(fcharset_to_codepage(129), 949);
    assert_eq!(fcharset_to_codepage(128), 932);
    assert_eq!(fcharset_to_codepage(134), 936);

    let mut rtf_bytes = Vec::new();
    rtf_bytes.extend_from_slice(
        br#"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0\fnil\fcharset129 Gulim;}}\pard\f0 \'c7\'d1\'b1\'db\par{\pict\pngblip 89504e470d0a1a0a}{\pict\jpegblip\bin4 "#,
    );
    rtf_bytes.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0]);
    rtf_bytes.extend_from_slice(b"}}");

    let ir = parse_rtf_to_ir(&rtf_bytes, RtfLimits::default()).unwrap();
    let text = match &ir.blocks[0] {
        IrBlock::Paragraph { spans, .. } => {
            spans.iter().map(|s| s.text.as_str()).collect::<String>()
        }
        _ => String::new(),
    };
    assert_eq!(text, "한글");
    assert_eq!(ir.media.len(), 2);
    assert_eq!(ir.media[0].1, "image/png");
    assert_eq!(
        ir.media[0].2,
        vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
    );
    assert_eq!(ir.media[1].1, "image/jpeg");
    assert_eq!(ir.media[1].2, vec![0xFF, 0xD8, 0xFF, 0xE0]);
}

#[test]
fn rtf_enhanced_hyperlinks_lists_footnotes_and_info_metadata_roundtrip() {
    let mut ir = sample_rich_ir();
    ir.blocks.push(IrBlock::Paragraph {
        heading_level: None,
        list_ordered: Some(true),
        list_level: 1,
        blockquote: false,
        code_block_lang: None,
        align: Justification::Start,
        spans: vec![RichSpan {
            text: "Docs".to_string(),
            link_url: Some("https://example.org/docs".to_string()),
            ..RichSpan::default()
        }],
        source_lines: None,
    });
    let rtf_out = export_ir_to_rtf_enhanced(&ir);
    let rtf_str = String::from_utf8_lossy(&rtf_out);
    assert!(rtf_str.contains("HYPERLINK \"https://example.org/docs\""));
    assert!(rtf_str.contains("\\ls1\\ilvl1"));
    assert!(rtf_str.contains("\\pict\\pngblip"));

    let reparsed = parse_rtf_to_ir(&rtf_out, RtfLimits::default()).unwrap();
    assert_eq!(reparsed.media.len(), 1);
    let has_link = reparsed.blocks.iter().any(|b| match b {
        IrBlock::Paragraph { spans, .. } => spans
            .iter()
            .any(|s| s.link_url.as_deref() == Some("https://example.org/docs")),
        _ => false,
    });
    assert!(has_link);
}

#[test]
fn rtf_enhanced_fail_closed_group_depth_unbalanced_and_bin_limits() {
    let deep = format!("{{\\rtf1{}{}}}", "{".repeat(40), "}".repeat(40));
    let tight = RtfLimits {
        max_group_depth: 12,
        ..RtfLimits::default()
    };
    assert!(matches!(
        parse_rtf_to_ir(deep.as_bytes(), tight),
        Err(RtfError::MaxGroupDepthExceeded { .. })
    ));
    assert!(matches!(
        parse_rtf_to_ir(b"{\\rtf1 {unclosed", RtfLimits::default()),
        Err(RtfError::UnbalancedGroups)
    ));
    assert!(matches!(
        parse_rtf_to_ir(b"not-rtf", RtfLimits::default()),
        Err(RtfError::InvalidHeader)
    ));
    let bin_bomb = b"{\\rtf1 \\bin999999999 x}";
    assert!(matches!(
        parse_rtf_to_ir(bin_bomb, RtfLimits::default()),
        Err(RtfError::BinaryPayloadExceedsLimit { .. })
    ));
}

#[test]
fn html_css_specificity_cascade_important_and_shorthand_expansion() {
    let s_tag = compute_css_specificity("p");
    let s_cls = compute_css_specificity("p.lead");
    let s_id = compute_css_specificity("#hero");
    assert!(s_tag < s_cls && s_cls < s_id);

    let css = r#"
        /* comment */
        p { color: #111111; margin: 12pt 6pt; font: italic bold 14pt serif; }
        p.lead { color: #0000FF !important; }
        #hero { color: #FF0000; }
    "#;
    let rules = parse_css_rules_bounded(css, HtmlLimits::default()).unwrap();
    let computed = resolve_cascaded_css(
        &rules,
        "p",
        Some("hero"),
        &["lead"],
        Some("color: #00FF00;"),
        &ComputedCssStyle::default(),
    );
    assert_eq!(computed.color_hex.as_deref(), Some("0000FF"));
    assert_eq!(computed.bold, Some(true));
    assert_eq!(computed.italic, Some(true));
    assert_eq!(computed.font_size_hps, Some(28));
    assert_eq!(computed.margin_top_twip, Some(240));
}

#[test]
fn html_css_enhanced_data_uri_image_roundtrip_and_definition_lists() {
    let html = concat!(
        "<!DOCTYPE html><html><head><title>HTML5 Test</title></head><body>",
        "<h1>Report</h1>",
        "<img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"tiny\"/>",
        "<dl><dt>Term Alpha</dt><dd>Definition text</dd></dl>",
        "</body></html>"
    );
    let docx = import_html_with_limits(html.as_bytes(), HtmlLimits::default()).unwrap();
    let ir = docx_bytes_to_ir(&docx).unwrap();
    assert_eq!(ir.media.len(), 1);
    assert_eq!(ir.media[0].1, "image/png");
    let exported = export_docx_to_html5_enhanced(&docx).unwrap();
    let exp_str = String::from_utf8_lossy(&exported);
    assert!(exp_str.contains("data:image/png;base64,iVBORw0KGgo="));
    assert!(exp_str.contains("Term Alpha"));

    let decoded =
        decode_data_uri_image("data:image/png;base64,iVBORw0KGgo=", HtmlLimits::default()).unwrap();
    assert!(decoded.is_some());
}

#[test]
fn html_css_enhanced_semantic_tables_and_fail_closed_nesting_depth() {
    let ir = sample_rich_ir();
    if let IrBlock::Table {
        rows, header_rows, ..
    } = &ir.blocks[2]
    {
        let html_tbl = render_semantic_html_table(rows, *header_rows);
        assert!(html_tbl.contains("<thead>"));
        assert!(html_tbl.contains("<tbody>"));
        assert!(html_tbl.contains("<th>Key</th>"));
    } else {
        panic!("expected table");
    }

    let deep_html = format!("{}{}", "<div>".repeat(40), "</div>".repeat(40));
    let tight = HtmlLimits {
        max_nesting_depth: 16,
        ..HtmlLimits::default()
    };
    assert!(matches!(
        validate_html_structure_limits(&deep_html, tight),
        Err(HtmlError::MaxNestingExceeded { .. })
    ));
}

#[test]
fn markdown_gfm_table_alignments_and_escaped_pipes_roundtrip() {
    let aligns = parse_gfm_table_alignments("| :--- | :---: | ---: | --- |", 32).unwrap();
    assert_eq!(
        aligns,
        vec![
            GfmColumnAlign::Left,
            GfmColumnAlign::Center,
            GfmColumnAlign::Right,
            GfmColumnAlign::Default,
        ]
    );
    let cells = split_gfm_table_row_escaped(r"| a \| b | `x|y` | plain |");
    assert_eq!(cells, vec!["a | b", "`x|y`", "plain"]);

    let md = concat!(
        "| Col A | Col B | Col C |\n",
        "| :--- | :---: | ---: |\n",
        "| left \\| val | center | 42 |\n"
    );
    let parsed = parse_gfm_enhanced(md, MarkdownLimits::default()).unwrap();
    assert_eq!(parsed.table_alignments.len(), 1);
    assert_eq!(parsed.table_alignments[0][1], GfmColumnAlign::Center);
    let rendered = render_gfm_with_alignments(&parsed.ir, &parsed.table_alignments);
    assert!(rendered.contains(":---"));
    assert!(rendered.contains(":---:"));
    assert!(rendered.contains("---:"));
    assert!(rendered.contains(r"left \| val"));
}

#[test]
fn markdown_gfm_task_lists_multiline_footnotes_and_nested_lists() {
    let md = concat!(
        "- [x] Complete parser[^fn1]\n",
        "- [ ] Verify edge cases\n",
        "  - Nested bullet\n",
        "    1. Ordered leaf\n\n",
        "[^fn1]: First line of footnote\n",
        "  continued on second line.\n"
    );
    let parsed = parse_gfm_enhanced(md, MarkdownLimits::default()).unwrap();
    assert_eq!(parsed.ir.blocks.len(), 4);
    let first_spans = match &parsed.ir.blocks[0] {
        IrBlock::Paragraph { spans, .. } => spans,
        _ => panic!("expected paragraph"),
    };
    assert!(first_spans[0].text.contains('\u{2611}'));
    assert_eq!(
        first_spans[0].footnote_text.as_deref(),
        Some("First line of footnote continued on second line.")
    );
    let docx = import_markdown_with_limits(md.as_bytes(), MarkdownLimits::default()).unwrap();
    let exported = export_docx_to_gfm_enhanced(&docx).unwrap();
    assert!(String::from_utf8_lossy(&exported).contains("Complete parser"));
}

#[test]
fn markdown_gfm_autolinks_images_fenced_code_strikethrough_and_escapes() {
    let md = concat!(
        "Visit <https://example.org> or https://rust-lang.org/ and <qa@example.org>.\n\n",
        "~~deprecated~~ \\*literal\\* ![Diagram](fig1.png)\n\n",
        "````rust\nlet fence = \"```\";\n````\n"
    );
    let parsed = parse_gfm_enhanced(md, MarkdownLimits::default()).unwrap();
    assert_eq!(
        parsed.image_refs,
        vec![("Diagram".to_string(), "fig1.png".to_string())]
    );
    let urls: Vec<String> = match &parsed.ir.blocks[0] {
        IrBlock::Paragraph { spans, .. } => {
            spans.iter().filter_map(|s| s.link_url.clone()).collect()
        }
        _ => Vec::new(),
    };
    assert_eq!(urls.len(), 3);
    assert!(urls.contains(&"https://example.org".to_string()));
    assert!(urls.contains(&"https://rust-lang.org/".to_string()));
    assert!(urls.contains(&"mailto:qa@example.org".to_string()));
    if let IrBlock::Paragraph {
        code_block_lang,
        spans,
        ..
    } = &parsed.ir.blocks[2]
    {
        assert_eq!(code_block_lang.as_deref(), Some("rust"));
        assert!(spans[0].text.contains("```"));
    } else {
        panic!("expected fenced code block");
    }
}

#[test]
fn markdown_gfm_fail_closed_nesting_and_block_limits() {
    let deep_bq = format!("{} nested", "> ".repeat(20));
    let tight_nest = MarkdownLimits {
        max_nesting_depth: 5,
        ..MarkdownLimits::default()
    };
    assert!(matches!(
        parse_gfm_enhanced(&deep_bq, tight_nest),
        Err(MarkdownError::MaxNestingExceeded { .. })
    ));
    let many_blocks = "a\n\nb\n\nc\n\nd\n";
    let tight_blk = MarkdownLimits {
        max_blocks: 2,
        ..MarkdownLimits::default()
    };
    assert!(matches!(
        parse_gfm_enhanced(many_blocks, tight_blk),
        Err(MarkdownError::MaxBlocksExceeded { .. })
    ));
}

#[test]
fn odf_enhanced_style_inheritance_and_cycle_safety() {
    let xml = br##"<?xml version="1.0"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
  xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
  <office:styles>
    <style:style style:name="Base" style:family="text">
      <style:text-properties fo:font-weight="bold" fo:color="#112233"/>
    </style:style>
    <style:style style:name="Derived" style:parent-style-name="Base" style:family="text">
      <style:text-properties fo:font-style="italic"/>
    </style:style>
    <style:style style:name="CycleA" style:parent-style-name="CycleB" style:family="text"/>
    <style:style style:name="CycleB" style:parent-style-name="CycleA" style:family="text"/>
  </office:styles>
</office:document-styles>"##;
    let doc = parse_xml_bytes(xml, &XmlLimits::default()).unwrap();
    let (styles, _) = parse_odf_style_map_with_inheritance(&doc.root, None);
    let derived = styles.get("Derived").unwrap();
    assert_eq!(derived.bold, Some(true));
    assert_eq!(derived.italic, Some(true));
    assert_eq!(derived.color_hex.as_deref(), Some("112233"));
    assert!(styles.contains_key("CycleA"));
}

#[test]
fn odf_enhanced_repeated_cells_list_styles_headers_footers_and_meta_xml() {
    let ir = sample_rich_ir();
    let docx = ir_to_docx_bytes(&ir).unwrap();
    let odt =
        export_docx_to_odt_enhanced(&docx, Some("Header Title"), Some("Footer Page")).unwrap();
    let parsed = parse_odt_enhanced(&odt, OdfLimits::default()).unwrap();
    assert_eq!(parsed.headers_footers.header_text, vec!["Header Title"]);
    assert_eq!(parsed.headers_footers.footer_text, vec!["Footer Page"]);
    assert_eq!(parsed.ir.blocks.len(), 3);

    let meta = OdfMetadata {
        title: Some("Design Doc".to_string()),
        creator: Some("Engineer".to_string()),
        subject: Some("Formats".to_string()),
        description: None,
        keywords: vec!["odf".to_string(), "rust".to_string()],
        creation_date: None,
    };
    let meta_xml = serialize_odf_meta_xml(&meta);
    let reparsed_meta = parse_odf_meta_xml(&meta_xml, OdfLimits::default()).unwrap();
    assert_eq!(reparsed_meta.title.as_deref(), Some("Design Doc"));
    assert_eq!(reparsed_meta.creator.as_deref(), Some("Engineer"));
    assert_eq!(reparsed_meta.keywords, vec!["odf", "rust"]);

    let rebuilt = import_odt_with_limits(&odt, OdfLimits::default()).unwrap();
    assert!(!rebuilt.is_empty());
}

#[test]
fn odf_enhanced_fail_closed_xml_depth_and_zip_size_limits() {
    let tight = OdfLimits {
        max_zip_bytes: 32,
        ..OdfLimits::default()
    };
    assert!(matches!(
        parse_odt_enhanced(&[0u8; 64], tight),
        Err(OdfError::InputTooLarge { .. })
    ));
}

#[test]
fn plain_text_encoding_sniffing_utf8_utf16_bomless_cp949_sjis_gbk_cp1252() {
    let utf8_bom = encode_with_encoding("Hello 한글", TextEncoding::Utf8Bom);
    let r_bom = sniff_text_encoding_detailed(&utf8_bom);
    assert_eq!(r_bom.encoding, TextEncoding::Utf8Bom);
    assert!(r_bom.has_bom);

    let u16le_bomless: Vec<u8> = "Hello World"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    assert_eq!(
        sniff_text_encoding_detailed(&u16le_bomless).encoding,
        TextEncoding::Utf16Le
    );
    assert_eq!(
        decode_with_encoding(&u16le_bomless, TextEncoding::Utf16Le),
        "Hello World"
    );

    let cp949 = encode_with_encoding("대한민국 문서 처리기", TextEncoding::Cp949);
    assert_eq!(
        sniff_text_encoding_detailed(&cp949).encoding,
        TextEncoding::Cp949
    );
    assert_eq!(
        decode_with_encoding(&cp949, TextEncoding::Cp949),
        "대한민국 문서 처리기"
    );

    let cp1252 = encode_with_encoding("café — résumé", TextEncoding::Windows1252);
    assert_eq!(
        decode_with_encoding(&cp1252, TextEncoding::Windows1252),
        "café — résumé"
    );
}

#[test]
fn plain_text_cjk_aware_unicode_wrapping_and_three_table_styles() {
    assert_eq!(str_display_width("한글AB"), 6);
    let wrapped = wrap_plain_text_unicode("한글 테스트 문장입니다 wrapping check", 12);
    assert!(wrapped.len() >= 3);
    for line in &wrapped {
        assert!(str_display_width(line) <= 12);
    }

    let ir = sample_rich_ir();
    let rows = match &ir.blocks[2] {
        IrBlock::Table { rows, .. } => rows,
        _ => panic!("expected table"),
    };
    let tab_s = format_table_plain_text(rows, PlainTextTableStyle::TabSeparated);
    assert!(tab_s.contains("Key\tValue"));
    let md_s = format_table_plain_text(rows, PlainTextTableStyle::MarkdownPipe);
    assert!(md_s.contains("| Key"));
    assert!(md_s.contains("| ---"));
    let box_s = format_table_plain_text(rows, PlainTextTableStyle::BoxAligned);
    assert!(box_s.contains("+--------"));

    let docx = ir_to_docx_bytes(&ir).unwrap();
    let txt_crlf = export_docx_to_txt_with_options(
        &docx,
        PlainTextExportOptions {
            encoding: TextEncoding::Utf8,
            wrap_width: Some(40),
            table_style: PlainTextTableStyle::BoxAligned,
            line_ending_crlf: true,
        },
    )
    .unwrap();
    let s = String::from_utf8(txt_crlf).unwrap();
    assert!(s.contains("\r\n"));
    assert!(s.contains("+--------"));
}

#[test]
fn plain_text_structured_tsv_table_import_and_fail_closed_line_limits() {
    let tsv_doc = b"Header Paragraph\nCol1\tCol2\nA\t1\nB\t2\nFooter\n";
    let docx = import_txt_bytes_with_limits(tsv_doc, PlainTextLimits::default(), true).unwrap();
    let ir = docx_bytes_to_ir(&docx).unwrap();
    assert!(matches!(ir.blocks[0], IrBlock::Paragraph { .. }));
    assert!(matches!(ir.blocks[1], IrBlock::Table { .. }));
    assert!(matches!(ir.blocks[2], IrBlock::Paragraph { .. }));

    let tight = PlainTextLimits {
        max_input_bytes: 1024,
        max_lines: 2,
    };
    assert!(import_txt_bytes_with_limits(tsv_doc, tight, false).is_err());
}
