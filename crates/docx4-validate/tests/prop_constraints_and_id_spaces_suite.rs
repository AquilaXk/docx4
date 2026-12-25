// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine unit & integration tests for `docx4-validate` property constraints,
//! ID-space uniqueness/syntax audits, OPC part graph & story ownership boundaries,
//! element contract descriptors, enumeration domain audits, and budget tracker profiles.

use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_validate::budget_tracker::{audit_package_candidate_budgets, CandidateBudgetLimits};
use docx4_validate::element_contracts::{
    audit_tree_element_contracts, lookup_element_contract, verify_element_against_descriptor,
    ElementContractAudit,
};
use docx4_validate::enum_domains::audit_tree_enumerations;
use docx4_validate::id_spaces::{audit_package_id_spaces, is_valid_word_bookmark_name};
use docx4_validate::part_graph::{
    base_dir_for_part, classify_rel_tail, rels_path_for_part, role_from_rel_tail, PartRole,
};
use docx4_validate::part_ownership::{
    classify_story_domain, is_cross_glossary_boundary_leak, is_substory_forbidden_outbound_rel,
    sharing_policy_for_domain, PartSharingPolicy, StoryDomain,
};
use docx4_validate::prop_constraints::{audit_package_property_constraints, is_valid_braced_guid};
use docx4_validate::ValidationReport;
use docx4_xml::{parse_xml_bytes, XmlLimits};

fn open_single_doc(doc_xml: &str) -> OpcPackage {
    let ct = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;
    let bytes = build_zip_from_named_parts(&[
        (
            "[Content_Types].xml".to_string(),
            ct.as_bytes().to_vec(),
            true,
        ),
        ("_rels/.rels".to_string(), rels.as_bytes().to_vec(), true),
        (
            "word/document.xml".to_string(),
            doc_xml.as_bytes().to_vec(),
            true,
        ),
    ]);
    OpcPackage::open(&bytes, &PackageLimits::word_reader_compatible()).expect("open single doc")
}

#[test]
fn braced_guid_validator_accepts_canonical_guids_and_rejects_malformed_inputs() {
    assert!(is_valid_braced_guid(
        "{12345678-9ABC-DEF0-1234-56789ABCDEF0}"
    ));
    assert!(is_valid_braced_guid(
        "{a0b1c2d3-e4f5-6789-abcd-ef0123456789}"
    ));
    assert!(!is_valid_braced_guid(
        "12345678-9ABC-DEF0-1234-56789ABCDEF0"
    ));
    assert!(!is_valid_braced_guid(
        "{12345678-9ABC-DEF0-1234-56789ABCDEF}"
    ));
    assert!(!is_valid_braced_guid(
        "{ZZZZZZZZ-9ABC-DEF0-1234-56789ABCDEF0}"
    ));
    assert!(!is_valid_braced_guid("{}"));
    assert!(!is_valid_braced_guid(""));
}

#[test]
fn word_bookmark_name_validator_enforces_length_and_identifier_rules() {
    assert!(is_valid_word_bookmark_name("Section_1"));
    assert!(is_valid_word_bookmark_name("_Toc123456"));
    assert!(is_valid_word_bookmark_name("AppendixA"));
    assert!(!is_valid_word_bookmark_name(""));
    assert!(!is_valid_word_bookmark_name("123startsWithDigit"));
    assert!(!is_valid_word_bookmark_name("has space"));
    assert!(!is_valid_word_bookmark_name("bad-hyphen"));
    let over_40 = "A".repeat(41);
    assert!(!is_valid_word_bookmark_name(&over_40));
}

#[test]
fn id_space_auditor_detects_duplicate_bookmark_and_docpr_ids_and_passes_unique_ids() {
    let clean_pkg = open_single_doc(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">
  <w:body>
    <w:p>
      <w:bookmarkStart w:id="0" w:name="bm_alpha"/>
      <w:r><w:t>Text</w:t></w:r>
      <w:bookmarkEnd w:id="0"/>
    </w:p>
    <w:p>
      <w:bookmarkStart w:id="1" w:name="bm_beta"/>
      <w:r><w:drawing><wp:inline><wp:extent cx="914400" cy="914400"/><wp:docPr id="1" name="Pic 1"/></wp:inline></w:drawing></w:r>
      <w:bookmarkEnd w:id="1"/>
    </w:p>
  </w:body>
</w:document>"#,
    );
    let mut rep_ok = ValidationReport::default();
    let id_ok = audit_package_id_spaces(&clean_pkg, true, &mut rep_ok);
    assert!(id_ok.unclosed_bookmarks.is_empty());
    assert!(id_ok.duplicate_bookmark_names.is_empty());
    assert!(
        rep_ok.is_word_editable_clean(),
        "findings: {:?}",
        rep_ok.findings
    );

    let dup_pkg = open_single_doc(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">
  <w:body>
    <w:p>
      <w:bookmarkStart w:id="5" w:name="bm_dup"/>
      <w:bookmarkEnd w:id="5"/>
      <w:bookmarkStart w:id="6" w:name="bm_dup"/>
      <w:bookmarkStart w:id="9" w:name="unclosed_bm"/>
      <w:r><w:drawing><wp:inline><wp:extent cx="914400" cy="914400"/><wp:docPr id="0" name="ZeroId"/></wp:inline></w:drawing></w:r>
    </w:p>
  </w:body>
</w:document>"#,
    );
    let mut rep_dup = ValidationReport::default();
    let id_dup = audit_package_id_spaces(&dup_pkg, true, &mut rep_dup);
    assert!(!id_dup.duplicate_bookmark_names.is_empty());
    assert!(!id_dup.unclosed_bookmarks.is_empty());
    assert!(!id_dup.zero_drawing_ids.is_empty());
    assert!(
        !rep_dup.findings.is_empty(),
        "duplicate bookmark/zero docPr IDs must be flagged"
    );
}

#[test]
fn property_constraints_auditor_checks_duplicate_singleton_properties_and_clean_runs() {
    let clean_pkg = open_single_doc(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle w:val="Normal"/><w:jc w:val="left"/><w:spacing w:after="120"/></w:pPr>
      <w:r><w:rPr><w:b/><w:sz w:val="22"/><w:color w:val="1F4E79"/></w:rPr><w:t>Clean run</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
    );
    let mut rep_ok = ValidationReport::default();
    let pc_ok = audit_package_property_constraints(&clean_pkg, true, &mut rep_ok);
    assert!(pc_ok.ppr_checked + pc_ok.rpr_checked >= 2);
    assert!(
        rep_ok.is_word_editable_clean(),
        "findings: {:?}",
        rep_ok.findings
    );

    // Duplicate singleton <w:jc> inside <w:pPr>
    let dup_pkg = open_single_doc(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:jc w:val="left"/><w:jc w:val="center"/></w:pPr>
      <w:r><w:t>Duplicate jc</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
    );
    let mut rep_dup = ValidationReport::default();
    let _pc_dup = audit_package_property_constraints(&dup_pkg, true, &mut rep_dup);
    assert!(
        !rep_dup.findings.is_empty(),
        "duplicate w:jc singleton property must be flagged"
    );
}

#[test]
fn part_graph_path_and_role_helpers_classify_all_core_ooxml_parts() {
    assert_eq!(
        rels_path_for_part("word/document.xml"),
        "word/_rels/document.xml.rels"
    );
    assert_eq!(
        rels_path_for_part("word/charts/chart1.xml"),
        "word/charts/_rels/chart1.xml.rels"
    );
    assert_eq!(base_dir_for_part("word/document.xml"), "word");
    assert_eq!(base_dir_for_part("word/charts/chart1.xml"), "word/charts");
    assert_eq!(base_dir_for_part("docProps/core.xml"), "docProps");

    let tail_doc = classify_rel_tail(
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
    );
    assert_eq!(tail_doc, "officeDocument");
    assert_eq!(role_from_rel_tail(tail_doc), PartRole::MainDocument);
    assert_eq!(role_from_rel_tail("styles"), PartRole::Styles);
    assert_eq!(role_from_rel_tail("numbering"), PartRole::Numbering);
    assert_eq!(role_from_rel_tail("header"), PartRole::Header);
    assert_eq!(role_from_rel_tail("footer"), PartRole::Footer);
    assert_eq!(role_from_rel_tail("footnotes"), PartRole::Footnotes);
    assert_eq!(role_from_rel_tail("endnotes"), PartRole::Endnotes);
    assert_eq!(role_from_rel_tail("comments"), PartRole::Comments);
    assert_eq!(role_from_rel_tail("image"), PartRole::ImageMedia);
    assert_eq!(role_from_rel_tail("chart"), PartRole::Chart);
}

#[test]
fn part_ownership_enforces_story_domains_sharing_policies_and_glossary_isolation() {
    assert_eq!(
        classify_story_domain("word/document.xml", &["officeDocument".to_string()]),
        StoryDomain::MainDocument
    );
    assert_eq!(
        classify_story_domain("word/header1.xml", &["header".to_string()]),
        StoryDomain::HeaderStory
    );
    assert_eq!(
        classify_story_domain("word/footnotes.xml", &["footnotes".to_string()]),
        StoryDomain::FootnotesStory
    );
    assert_eq!(
        classify_story_domain("word/comments.xml", &["comments".to_string()]),
        StoryDomain::CommentsStory
    );
    assert_eq!(
        classify_story_domain(
            "word/glossary/document.xml",
            &["glossaryDocument".to_string()]
        ),
        StoryDomain::GlossaryDocument
    );

    let main_pol =
        sharing_policy_for_domain(StoryDomain::MainDocument, &["officeDocument".to_string()]);
    assert_eq!(main_pol, PartSharingPolicy::ExclusiveSingleOwner);

    // Sub-stories (headers/footers/notes/comments) cannot point to nested headers/footers/notes
    assert!(is_substory_forbidden_outbound_rel(
        StoryDomain::HeaderStory,
        "header"
    ));
    assert!(is_substory_forbidden_outbound_rel(
        StoryDomain::FootnotesStory,
        "footnotes"
    ));
    assert!(!is_substory_forbidden_outbound_rel(
        StoryDomain::HeaderStory,
        "image"
    ));

    // Glossary part pointing into main document story is a cross-glossary boundary leak
    assert!(is_cross_glossary_boundary_leak(
        "word/glossary/document.xml",
        "word/styles.xml",
        "styles"
    ));
    assert!(!is_cross_glossary_boundary_leak(
        "word/glossary/document.xml",
        "word/glossary/styles.xml",
        "styles"
    ));
}

#[test]
fn element_contracts_lookup_and_tree_auditor_validate_wml_and_chart_descriptors() {
    let p_desc = lookup_element_contract("w", "p").expect("w:p contract");
    assert_eq!(p_desc.local_name, "p");
    let tbl_desc = lookup_element_contract("w", "tbl").expect("w:tbl contract");
    assert_eq!(tbl_desc.local_name, "tbl");
    let cs_desc = lookup_element_contract("c", "chartSpace").expect("c:chartSpace contract");
    assert_eq!(cs_desc.local_name, "chartSpace");

    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:jc w:val="left"/><w:contextualSpacing/></w:pPr>
      <w:r><w:rPr><w:b/></w:rPr><w:t>Contract OK</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#;
    let parsed = parse_xml_bytes(xml, &XmlLimits::default()).expect("parse xml");
    let mut rep = ValidationReport::default();
    let audit = audit_tree_element_contracts(&parsed.root, "word/document.xml", true, &mut rep);
    assert!(audit.checked_elements >= 5);
    assert!(rep.is_word_editable_clean(), "findings: {:?}", rep.findings);

    // Direct descriptor check on <w:p>
    let body = parsed.root.child_elements().next().unwrap();
    let para = body.child_elements().next().unwrap();
    let mut single_audit = ElementContractAudit::default();
    let mut single_rep = ValidationReport::default();
    verify_element_against_descriptor(
        p_desc,
        para,
        Some("body"),
        "word/document.xml",
        true,
        &mut single_audit,
        &mut single_rep,
    );
    assert!(single_rep.is_word_editable_clean());
}

#[test]
fn enum_domain_tree_auditor_accepts_valid_enums_and_rejects_invalid_jc_and_border_vals() {
    let good = parse_xml_bytes(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:jc w:val="both"/><w:spacing w:line="276" w:lineRule="auto"/></w:pPr><w:r><w:rPr><w:u w:val="single"/></w:rPr><w:t>Valid</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        &XmlLimits::default(),
    )
    .expect("parse good");
    let mut rep_good = ValidationReport::default();
    let res_good =
        audit_tree_enumerations(&good.root, "word/document.xml", false, true, &mut rep_good);
    assert!(res_good.checked >= 3);
    assert!(
        rep_good.findings.is_empty(),
        "unexpected findings: {:?}",
        rep_good.findings
    );

    let bad = parse_xml_bytes(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:jc w:val="diagonalUpsideDown"/></w:pPr><w:r><w:t>Bad enum</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        &XmlLimits::default(),
    )
    .expect("parse bad");
    let mut rep_bad = ValidationReport::default();
    let res_bad =
        audit_tree_enumerations(&bad.root, "word/document.xml", false, true, &mut rep_bad);
    assert!(!res_bad.invalid_values.is_empty() || !rep_bad.findings.is_empty());
}

#[test]
fn resource_budget_tracker_enforces_desktop_strict_and_constrained_profiles() {
    let desktop = CandidateBudgetLimits::word_desktop_default();
    let strict = CandidateBudgetLimits::strict_conformance_profile();
    let constrained = CandidateBudgetLimits::constrained_memory_profile();
    assert!(desktop.max_total_xml_nodes >= constrained.max_total_xml_nodes);
    assert!(strict.max_table_nesting_depth > 0);

    let pkg = open_single_doc(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Within budget</w:t></w:r></w:p></w:body>
</w:document>"#,
    );
    let mut rep_ok = ValidationReport::default();
    let acc_ok =
        audit_package_candidate_budgets(&pkg, &XmlLimits::default(), &constrained, &mut rep_ok);
    assert!(acc_ok.exhausted_counters.is_empty());
    assert!(rep_ok.is_word_editable_clean());

    let tiny = CandidateBudgetLimits {
        max_zip_entries: 1,
        ..constrained
    };
    let mut rep_fail = ValidationReport::default();
    let acc_fail =
        audit_package_candidate_budgets(&pkg, &XmlLimits::default(), &tiny, &mut rep_fail);
    assert!(!acc_fail.exhausted_counters.is_empty());
    assert!(!rep_fail.is_word_editable_clean());
}
