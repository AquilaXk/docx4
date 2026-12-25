use docx4_opc::zip64_preflight::build_deterministic_zip64_archive;
use docx4_validate::{
    run_deep_bundle_from_bytes, validate_flat_opc_or_wordml2003_xml, ValidationProfile,
    WordConformanceTier,
};
use docx4_xml::XmlLimits;

#[test]
fn glossary_boundary_leak_to_main_styles_is_flagged_by_deep_validator() {
    let ct = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
<Override PartName=\"/word/glossary/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml\"/>\
</Types>";
    let root_rels = "<?xml version=\"1.0\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";
    let doc_rels = "<?xml version=\"1.0\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdSt\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
<Relationship Id=\"rIdGl\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/glossaryDocument\" Target=\"glossary/document.xml\"/>\
</Relationships>";
    let leaky_glossary_rels = "<?xml version=\"1.0\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdLeak\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"../styles.xml\"/>\
</Relationships>";
    let doc_xml = "<?xml version=\"1.0\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p/></w:body></w:document>";
    let styles_xml = "<?xml version=\"1.0\"?><w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"/>";
    let gl_xml = "<?xml version=\"1.0\"?><w:glossaryDocument xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docParts><w:docPart><w:docPartPr><w:name w:val=\" Entry1\"/><w:guid w:val=\"{12345678-1234-1234-1234-123456789ABC}\"/></w:docPartPr><w:docPartBody><w:p/></w:docPartBody></w:docPart></w:docParts></w:glossaryDocument>";

    let zip = build_deterministic_zip64_archive(
        &[
            ("[Content_Types].xml".to_string(), ct.as_bytes().to_vec()),
            ("_rels/.rels".to_string(), root_rels.as_bytes().to_vec()),
            ("word/document.xml".to_string(), doc_xml.as_bytes().to_vec()),
            (
                "word/_rels/document.xml.rels".to_string(),
                doc_rels.as_bytes().to_vec(),
            ),
            (
                "word/styles.xml".to_string(),
                styles_xml.as_bytes().to_vec(),
            ),
            (
                "word/glossary/document.xml".to_string(),
                gl_xml.as_bytes().to_vec(),
            ),
            (
                "word/glossary/_rels/document.xml.rels".to_string(),
                leaky_glossary_rels.as_bytes().to_vec(),
            ),
        ],
        false,
    );

    let (rep, bundle_opt) =
        run_deep_bundle_from_bytes(&zip, ValidationProfile::IsoStrictConformance);
    let bundle = bundle_opt.expect("bundle");
    assert!(bundle.glossary.has_glossary_document);
    assert_eq!(bundle.glossary.doc_parts_count, 1);
    assert!(
        rep.findings
            .iter()
            .any(|f| f.code == "GLOSSARY_SHARES_MAIN_SUPPORT_PART"
                || f.code == "OWNERSHIP_GLOSSARY_BOUNDARY_LEAK"),
        "expected glossary leak finding, got: {:?}",
        rep.findings
    );
}

#[test]
fn strict_iso29500_profile_rejects_transitional_left_alignment_and_vml() {
    let ct = "<?xml version=\"1.0\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
</Types>";
    let rels = "<?xml version=\"1.0\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";
    let strict_doc_with_violations = "<?xml version=\"1.0\"?>\
<w:document w:conformance=\"strict\" xmlns:w=\"http://purl.oclc.org/ooxml/wordprocessingml/main\" xmlns:v=\"urn:schemas-microsoft-com:vml\">\
<w:body><w:p><w:pPr><w:jc w:val=\"left\"/><w:keepNext w:val=\"on\"/></w:pPr><w:r><w:pict><v:shape id=\"s1\"/></w:pict></w:r></w:p></w:body></w:document>";

    let zip = build_deterministic_zip64_archive(
        &[
            ("[Content_Types].xml".to_string(), ct.as_bytes().to_vec()),
            ("_rels/.rels".to_string(), rels.as_bytes().to_vec()),
            (
                "word/document.xml".to_string(),
                strict_doc_with_violations.as_bytes().to_vec(),
            ),
        ],
        false,
    );

    let (rep, bundle_opt) =
        run_deep_bundle_from_bytes(&zip, ValidationProfile::IsoStrictConformance);
    let bundle = bundle_opt.expect("bundle");
    assert!(bundle.strict_fsm.is_strict_package);
    assert!(bundle.strict_fsm.directional_alias_violations >= 1);
    assert!(bundle.strict_fsm.legacy_boolean_violations >= 1);
    assert!(bundle.strict_fsm.forbidden_legacy_elements >= 1);
    assert_eq!(rep.worst_tier, WordConformanceTier::EditRefusedCorrupt);
}

#[test]
fn wordml2003_and_flat_opc_single_xml_validators_check_inner_stories() {
    let wordml2003 = b"<?xml version=\"1.0\"?>\
<w:wordDocument xmlns:w=\"http://schemas.microsoft.com/office/word/2003/wordml\" xmlns:v=\"urn:schemas-microsoft-com:vml\">\
<w:body><w:p><w:r><w:pict><v:shape><v:imagedata src=\"wordml://03000001.png\"/></v:shape></w:pict></w:r></w:p></w:body>\
</w:wordDocument>";
    let (rep, audit) = validate_flat_opc_or_wordml2003_xml(wordml2003, &XmlLimits::default());
    assert_eq!(audit.container_kind, "wordml_2003");
    assert_eq!(audit.wordml_paragraphs_counted, 1);
    assert!(rep
        .findings
        .iter()
        .any(|f| f.code == "WORDML2003_DANGLING_BINDATA_REF"));
}
