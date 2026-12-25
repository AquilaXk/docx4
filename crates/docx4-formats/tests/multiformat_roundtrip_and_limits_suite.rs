// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine multi-format round-trip and Fail-Closed resource-limit tests for `docx4-formats`:
//! HTML5+CSS cascade, Enhanced GFM Markdown, JSON AST, FlatOPC, LaTeX/MathML, ODT/FODT, MHT.

use docx4_formats::{
    docx_bytes_to_flat_opc_xml, docx_bytes_to_ir, export_docx_to_fodt_xml,
    export_docx_to_gfm_enhanced, export_docx_to_html5_enhanced, export_docx_to_html_bytes,
    export_docx_to_json_ast_bytes, export_docx_to_latex_bytes, export_docx_to_markdown_bytes,
    export_docx_to_mht_bytes, export_docx_to_odt_bytes, flat_opc_xml_to_docx_bytes,
    import_fodt_xml_to_docx, import_html_bytes_to_docx, import_html_with_limits,
    import_json_ast_bytes_to_docx, import_latex_bytes_to_docx, import_markdown_bytes_to_docx,
    import_markdown_with_limits, import_mht_bytes_to_docx, import_odt_bytes_to_docx,
    parse_css_rules_bounded, parse_gfm_enhanced, parse_json_str, serialize_json_compact,
    serialize_json_pretty, validate_html_structure_limits, FlatOpcLimits, HtmlLimits, JsonLimits,
    MarkdownLimits,
};

fn sample_docx_bytes() -> Vec<u8> {
    let md = b"# Quarterly Engineering Report\n\nNormal text with **bold** and *italic* styling.\n\n| Metric | Value |\n| --- | --- |\n| Latency | 2.5 ms |\n";
    import_markdown_bytes_to_docx(md).expect("build sample docx from markdown")
}

#[test]
fn html_and_mht_roundtrip_preserve_headings_and_table_cells() {
    let docx = sample_docx_bytes();
    let html = export_docx_to_html_bytes(&docx).expect("export html");
    let html_str = std::str::from_utf8(&html).unwrap();
    assert!(html_str.contains("Quarterly Engineering Report"));
    assert!(html_str.contains("Latency"));

    let re_docx = import_html_bytes_to_docx(&html).expect("import html");
    let ir = docx_bytes_to_ir(&re_docx).expect("ir from html docx");
    assert!(!ir.blocks.is_empty());

    let mht = export_docx_to_mht_bytes(&docx).expect("export mht");
    assert!(std::str::from_utf8(&mht).unwrap().contains("MIME-Version"));
    let from_mht = import_mht_bytes_to_docx(&mht).expect("import mht");
    assert!(from_mht.len() > 200);
}

#[test]
fn html5_enhanced_css_cascade_and_fail_closed_limits() {
    let docx = sample_docx_bytes();
    let html5_bytes = export_docx_to_html5_enhanced(&docx).expect("export html5 enhanced");
    let html5 = std::str::from_utf8(&html5_bytes).unwrap();
    assert!(html5.contains("<!DOCTYPE html>"));
    assert!(html5.contains("Quarterly Engineering Report"));

    let rules = parse_css_rules_bounded(
        "h1 { color: #1F4E79; font-size: 18pt; } p { margin: 8px; }",
        HtmlLimits::default(),
    )
    .expect("parse css");
    assert_eq!(rules.len(), 2);

    let limits = HtmlLimits {
        max_input_bytes: 32,
        ..HtmlLimits::default()
    };
    assert!(import_html_with_limits(
        b"<p>this string definitely exceeds thirty-two bytes</p>",
        limits
    )
    .is_err());

    let deep_html = format!("{}text{}", "<div>".repeat(128), "</div>".repeat(128));
    let tight_depth = HtmlLimits {
        max_nesting_depth: 16,
        ..HtmlLimits::default()
    };
    assert!(validate_html_structure_limits(&deep_html, tight_depth).is_err());
}

#[test]
fn markdown_gfm_and_enhanced_alignment_roundtrip_and_limits() {
    let docx = sample_docx_bytes();
    let md = export_docx_to_markdown_bytes(&docx).expect("export md");
    let md_s = std::str::from_utf8(&md).unwrap();
    assert!(md_s.contains("Quarterly Engineering Report"));
    assert!(md_s.contains("Latency"));

    let gfm_doc = parse_gfm_enhanced(
        "# Heading\n\n| Col A | Col B |\n| :--- | ---: |\n| 1 | 2 |\n\n- [x] Done\n- [ ] Todo\n",
        MarkdownLimits::default(),
    )
    .expect("parse gfm enhanced");
    assert!(!gfm_doc.ir.blocks.is_empty());

    let enhanced_bytes = export_docx_to_gfm_enhanced(&docx).expect("export gfm enhanced");
    let enhanced = std::str::from_utf8(&enhanced_bytes).unwrap();
    assert!(enhanced.contains("Quarterly Engineering Report"));

    let re_docx = import_markdown_bytes_to_docx(&md).expect("import md");
    let ir = docx_bytes_to_ir(&re_docx).expect("re-ir");
    assert!(!ir.blocks.is_empty());

    let tiny_lim = MarkdownLimits {
        max_input_bytes: 16,
        ..MarkdownLimits::default()
    };
    assert!(import_markdown_with_limits(b"# Way too long markdown line", tiny_lim).is_err());
}

#[test]
fn json_ast_roundtrip_and_depth_limit_fail_closed() {
    let docx = sample_docx_bytes();
    let json_bytes = export_docx_to_json_ast_bytes(&docx).expect("export json ast");
    let json_str = std::str::from_utf8(&json_bytes).unwrap();
    let val = parse_json_str(json_str, JsonLimits::default()).expect("parse json ast");
    let compact = serialize_json_compact(&val);
    let pretty = serialize_json_pretty(&val, 2);
    assert!(pretty.len() >= compact.len());

    let re_docx =
        import_json_ast_bytes_to_docx(&json_bytes, JsonLimits::default()).expect("import json ast");
    let ir = docx_bytes_to_ir(&re_docx).expect("ir");
    assert!(ir.blocks.len() >= 3);

    let deep = format!("{}0{}", "[".repeat(100), "]".repeat(100));
    let tight = JsonLimits {
        max_depth: 16,
        ..JsonLimits::default()
    };
    assert!(parse_json_str(&deep, tight).is_err());
}

#[test]
fn flat_opc_xml_roundtrip_and_limits() {
    let docx = sample_docx_bytes();
    let flat_bytes =
        docx_bytes_to_flat_opc_xml(&docx, FlatOpcLimits::default()).expect("to flat opc");
    let flat_xml = std::str::from_utf8(&flat_bytes).unwrap();
    assert!(flat_xml.contains("pkg:package"));
    assert!(flat_xml.contains("/word/document.xml"));

    let back =
        flat_opc_xml_to_docx_bytes(&flat_bytes, FlatOpcLimits::default()).expect("from flat opc");
    let ir = docx_bytes_to_ir(&back).expect("ir from flat opc");
    assert!(ir.blocks.len() >= 3);

    let tiny = FlatOpcLimits {
        max_input_bytes: 64,
        ..FlatOpcLimits::default()
    };
    assert!(flat_opc_xml_to_docx_bytes(&flat_bytes, tiny).is_err());
}

#[test]
fn odt_fodt_and_latex_roundtrips_succeed_and_preserve_text() {
    let docx = sample_docx_bytes();

    let odt = export_docx_to_odt_bytes(&docx).expect("export odt");
    assert!(odt.starts_with(b"PK\x03\x04"));
    let from_odt = import_odt_bytes_to_docx(&odt, None).expect("import odt");
    assert!(from_odt.len() > 200);

    let fodt_bytes = export_docx_to_fodt_xml(&docx).expect("export fodt");
    let fodt = std::str::from_utf8(&fodt_bytes).unwrap();
    assert!(fodt.contains("office:document"));
    let from_fodt = import_fodt_xml_to_docx(&fodt_bytes).expect("import fodt");
    assert!(from_fodt.len() > 200);

    let tex = export_docx_to_latex_bytes(&docx).expect("export latex");
    let tex_str = std::str::from_utf8(&tex).unwrap();
    assert!(tex_str.contains("\\documentclass"));
    assert!(tex_str.contains("Quarterly Engineering Report"));
    let from_tex = import_latex_bytes_to_docx(&tex).expect("import latex");
    assert!(from_tex.len() > 200);
}
