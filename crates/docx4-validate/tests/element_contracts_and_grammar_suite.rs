// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine tests for `docx4-validate` WML/DML/OMML grammar tables, strict/transitional URI
//! mapping, observation evidence registry, and rich terminal/Markdown/GitHub Actions formatters.

use docx4_validate::grammar_dml::{
    audit_dml_and_omml_tree, empirical_dml_children, empirical_omml_children,
    is_known_dml_local_name, is_known_omml_local_name,
};
use docx4_validate::grammar_wml::{
    empirical_wml_children, expected_part_root_local, infer_wml_attr_domain,
    is_known_wml_local_name,
};
use docx4_validate::observation_evidence_registry::{
    annotate_report_with_evidence, catalog_registered_contracts, infer_clause_for_unlisted_code,
    lookup_observation_contract,
};
use docx4_validate::report_formatter_rich::{
    format_compact_terminal_summary, format_github_actions_annotations,
    format_markdown_evidence_report,
};
use docx4_validate::strict_map::{
    decode_base64_clean, map_strict_uri_to_transitional, map_transitional_uri_to_strict,
};
use docx4_validate::{ValidationFinding, ValidationReport, WordConformanceTier};
use docx4_xml::{parse_xml_bytes, XmlLimits};

#[test]
fn wml_grammar_recognizes_core_elements_part_roots_and_children() {
    for tag in [
        "document",
        "body",
        "p",
        "pPr",
        "r",
        "rPr",
        "t",
        "tbl",
        "tblPr",
        "tblGrid",
        "tr",
        "tc",
        "sectPr",
        "styles",
        "numbering",
        "settings",
        "footnotes",
        "endnotes",
        "comments",
        "hdr",
        "ftr",
        "sdt",
        "drawing",
        "hyperlink",
        "bookmarkStart",
        "bookmarkEnd",
        "contextualSpacing",
    ] {
        assert!(is_known_wml_local_name(tag), "missing WML tag {}", tag);
    }
    assert!(!is_known_wml_local_name("notARealWmlElement"));

    assert_eq!(
        expected_part_root_local("word/document.xml"),
        Some("document")
    );
    assert_eq!(expected_part_root_local("word/styles.xml"), Some("styles"));
    assert_eq!(
        expected_part_root_local("word/numbering.xml"),
        Some("numbering")
    );
    assert_eq!(
        expected_part_root_local("word/settings.xml"),
        Some("settings")
    );
    assert_eq!(
        expected_part_root_local("word/footnotes.xml"),
        Some("footnotes")
    );
    assert_eq!(
        expected_part_root_local("word/endnotes.xml"),
        Some("endnotes")
    );
    assert_eq!(
        expected_part_root_local("word/comments.xml"),
        Some("comments")
    );
    assert_eq!(expected_part_root_local("word/header1.xml"), Some("hdr"));
    assert_eq!(expected_part_root_local("word/footer1.xml"), Some("ftr"));

    let ppr_kids = empirical_wml_children("pPr").expect("pPr children");
    assert!(ppr_kids.contains(&"pStyle"));
    assert!(ppr_kids.contains(&"numPr"));
    assert!(ppr_kids.contains(&"spacing"));
    assert!(ppr_kids.contains(&"ind"));
    assert!(ppr_kids.contains(&"contextualSpacing"));

    let body_kids = empirical_wml_children("body").expect("body children");
    assert!(body_kids.contains(&"p"));
    assert!(body_kids.contains(&"tbl"));
    assert!(body_kids.contains(&"sectPr"));
}

#[test]
fn wml_attr_scalar_domain_validation_checks_integers_hex_and_enums() {
    let dom_sz = infer_wml_attr_domain("sz", "val").expect("sz/@val domain");
    assert!(dom_sz.validate("24").is_ok());
    assert!(dom_sz.validate("not-a-number").is_err());

    let dom_pgsz = infer_wml_attr_domain("pgSz", "w").expect("pgSz/@w domain");
    assert!(dom_pgsz.validate("12240").is_ok());
    assert!(dom_pgsz.validate("-50").is_err());

    let dom_color = infer_wml_attr_domain("shd", "fill").expect("shd/@fill domain");
    assert!(dom_color.validate("1F4E79").is_ok());
    assert!(dom_color.validate("auto").is_ok());
}

#[test]
fn dml_and_omml_grammar_tables_cover_charts_shapes_and_math_constructs() {
    for dml in [
        "inline",
        "anchor",
        "extent",
        "docPr",
        "graphic",
        "graphicData",
        "pic",
        "blipFill",
        "blip",
        "spPr",
        "xfrm",
        "prstGeom",
        "solidFill",
        "srgbClr",
        "chartSpace",
        "plotArea",
    ] {
        assert!(is_known_dml_local_name(dml), "missing DML tag {}", dml);
    }
    assert!(!is_known_dml_local_name("bogusDmlTag"));

    for omml in [
        "oMathPara",
        "oMath",
        "f",
        "num",
        "den",
        "rad",
        "deg",
        "e",
        "sSup",
        "sSub",
        "m",
        "mr",
        "nary",
        "d",
    ] {
        assert!(is_known_omml_local_name(omml), "missing OMML tag {}", omml);
    }
    assert!(!is_known_omml_local_name("bogusOmmlTag"));

    assert!(empirical_dml_children("chartSpace").is_some());
    assert!(empirical_omml_children("mathPr").is_some());
}

#[test]
fn dml_omml_tree_auditor_flags_fractional_coordinates_in_active_choice() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">
  <w:body>
    <w:p><w:r><w:drawing>
      <wp:inline>
        <wp:extent cx="914400.5" cy="914400"/>
        <wp:docPr id="1" name="Frac"/>
      </wp:inline>
    </w:drawing></w:r></w:p>
  </w:body>
</w:document>"#;
    let parsed = parse_xml_bytes(xml, &XmlLimits::default()).expect("parse xml");
    let mut rep = ValidationReport::default();
    let stats = audit_dml_and_omml_tree(&parsed.root, "word/document.xml", false, true, &mut rep);
    assert!(stats.drawing_nodes >= 2);
    assert!(
        !rep.findings.is_empty(),
        "fractional EMU coordinate should emit finding"
    );
}

#[test]
fn strict_and_transitional_uri_mapping_is_bijective_and_base64_clean_decodes() {
    let trans_wml = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let strict_wml = map_transitional_uri_to_strict(trans_wml);
    assert!(strict_wml.contains("purl.oclc.org/ooxml/wordprocessingml/main"));
    assert_eq!(map_strict_uri_to_transitional(&strict_wml), trans_wml);

    let trans_rel =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
    let strict_rel = map_transitional_uri_to_strict(trans_rel);
    assert!(strict_rel.contains("purl.oclc.org/ooxml/officeDocument/relationships/officeDocument"));
    assert_eq!(map_strict_uri_to_transitional(&strict_rel), trans_rel);

    assert_eq!(
        decode_base64_clean("SGVsbG8gV29ybGQh").unwrap(),
        b"Hello World!"
    );
    assert_eq!(decode_base64_clean("  YWJj\r\n  ").unwrap(), b"abc");
    assert!(decode_base64_clean("not!valid!base64!").is_err());
}

#[test]
fn observation_evidence_registry_and_rich_report_formatters_cover_all_tiers() {
    let catalog = catalog_registered_contracts();
    assert!(
        catalog.len() >= 10,
        "expected >= 10 registered empirical contracts"
    );
    let first_code = catalog[0].code;
    assert!(lookup_observation_contract(first_code).is_some());

    let (clause, _summary, _cap) = infer_clause_for_unlisted_code("CUSTOM_TABLE_UNLISTED");
    assert!(!clause.is_empty());

    let rep = ValidationReport {
        worst_tier: WordConformanceTier::EditRefusedCorrupt,
        findings: vec![
            ValidationFinding {
                tier: WordConformanceTier::EditRefusedCorrupt,
                code: "TABLE_EMPTY_ROW",
                part: Some("word/document.xml".to_string()),
                detail: "Table row contains zero cells".to_string(),
            },
            ValidationFinding {
                tier: WordConformanceTier::Warning,
                code: "MISSING_STYLE_DEF",
                part: Some("word/styles.xml".to_string()),
                detail: "Referenced style not declared".to_string(),
            },
        ],
    };

    let annotated = annotate_report_with_evidence(&rep);
    assert_eq!(annotated.len(), 2);

    let gha = format_github_actions_annotations("sample.docx", &rep);
    assert!(gha.contains("TABLE_EMPTY_ROW"));
    assert!(gha.contains("sample.docx"));

    let md = format_markdown_evidence_report("Audit Sample", &rep);
    assert!(md.contains("Audit Sample"));
    assert!(md.contains("TABLE_EMPTY_ROW"));

    let term = format_compact_terminal_summary("sample.docx", &rep);
    assert!(term.contains("sample.docx"));
}
