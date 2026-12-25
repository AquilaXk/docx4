use crate::{validate_docx_bytes, ValidationReport, WordConformanceTier};
use docx4_opc::build_zip_from_named_parts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinCalibrationCase {
    pub id: u8,
    pub slug: &'static str,
    pub expected_tier: WordConformanceTier,
    pub expected_code: Option<&'static str>,
    pub package_bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinCalibrationVerification {
    pub total_cases: usize,
    pub passed_cases: usize,
    pub failed_slugs: Vec<(&'static str, WordConformanceTier, WordConformanceTier)>,
}

const BASE_CT_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Default Extension=\"png\" ContentType=\"image/png\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
</Types>";

const BASE_ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";

const BASE_CLEAN_DOC: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"\
 xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"\
 xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"\
 xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"\
 xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">\
<w:body><w:p><w:r><w:t>Calibration baseline paragraph</w:t></w:r></w:p>\
<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\"/></w:sectPr>\
</w:body></w:document>";

fn make_zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let owned: Vec<(String, Vec<u8>)> = parts
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.to_vec()))
        .collect();
    let triples: Vec<(String, Vec<u8>, bool)> =
        owned.into_iter().map(|(n, b)| (n, b, true)).collect();
    build_zip_from_named_parts(&triples)
}

pub fn synthesize_all_30_word_calibration_vectors() -> Vec<BuiltinCalibrationCase> {
    let mut cases = Vec::with_capacity(30);

    cases.push(BuiltinCalibrationCase {
        id: 0,
        slug: "00-control",
        expected_tier: WordConformanceTier::Clean,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 1,
        slug: "01-not-a-zip",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: Some("ZIP_NOT_ARCHIVE"),
        package_bytes: b"not-a-pkzip-stream".to_vec(),
    });

    cases.push(BuiltinCalibrationCase {
        id: 2,
        slug: "02-missing-content-types",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: Some("CT_MISSING"),
        package_bytes: make_zip(&[
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 3,
        slug: "03-missing-main-document",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: Some("OPC_NO_MAIN_DOCUMENT"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
        ]),
    });

    let wrong_main_ct = BASE_CT_XML.replace(
        "wordprocessingml.document.main+xml",
        "wordprocessingml.styles+xml",
    );
    cases.push(BuiltinCalibrationCase {
        id: 4,
        slug: "04-main-wrong-content-type",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: Some("CT_MAIN_TYPE_MISMATCH"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", wrong_main_ct.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 5,
        slug: "05-malformed-main-xml",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: Some("XML_MALFORMED_REFERENCED"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            (
                "word/document.xml",
                b"<?xml version=\"1.0\"?><w:document><unclosed>",
            ),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 6,
        slug: "06-dtd-doctype-forbidden",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: Some("XML_DTD_FORBIDDEN"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", b"<?xml version=\"1.0\"?><!DOCTYPE doc><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body/></w:document>"),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 7,
        slug: "07-undeclared-xml-prefix",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", b"<?xml version=\"1.0\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><z:foo/></w:body></w:document>"),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 8,
        slug: "08-zip-duplicate-entry",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: Some("ZIP_DUP_ENTRY"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 9,
        slug: "09-zip-case-collision",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: Some("ZIP_CASE_COLLISION"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            ("word/media/Image1.png", b"\x89PNG\r\n\x1a\n"),
            ("word/media/image1.png", b"\x89PNG\r\n\x1a\n"),
        ]),
    });

    let dangling_hdr_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdHdr1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header99.xml\"/>\
</Relationships>";
    let hdr_doc = BASE_CLEAN_DOC.replace(
        "<w:sectPr>",
        "<w:sectPr><w:headerReference w:type=\"default\" r:id=\"rIdHdr1\"/>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 10,
        slug: "10-dangling-header-part",
        expected_tier: WordConformanceTier::OpenRefusedFatal,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", hdr_doc.as_bytes()),
            ("word/_rels/document.xml.rels", dangling_hdr_rels.as_bytes()),
        ]),
    });

    let dup_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdDup\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.com\" TargetMode=\"External\"/>\
<Relationship Id=\"rIdDup\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.org\" TargetMode=\"External\"/>\
</Relationships>";
    cases.push(BuiltinCalibrationCase {
        id: 11,
        slug: "11-duplicate-rel-id",
        expected_tier: WordConformanceTier::EditRefusedCorrupt,
        expected_code: Some("REL_DUP_ID"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            ("word/_rels/document.xml.rels", dup_rels.as_bytes()),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 12,
        slug: "12-undeclared-part-mime",
        expected_tier: WordConformanceTier::EditRefusedCorrupt,
        expected_code: Some("CT_UNDECLARED_PART"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            ("word/media/asset.xyz", b"opaque"),
        ]),
    });

    let unbal_begin_doc = BASE_CLEAN_DOC.replace(
        "<w:t>Calibration baseline paragraph</w:t>",
        "<w:fldChar w:fldCharType=\"begin\"/>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 13,
        slug: "13-unbalanced-fldchar-begin",
        expected_tier: WordConformanceTier::EditRefusedCorrupt,
        expected_code: Some("FIELD_UNBALANCED_BEGIN"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", unbal_begin_doc.as_bytes()),
        ]),
    });

    let unbal_end_doc = BASE_CLEAN_DOC.replace(
        "<w:t>Calibration baseline paragraph</w:t>",
        "<w:fldChar w:fldCharType=\"end\"/>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 14,
        slug: "14-unbalanced-fldchar-end",
        expected_tier: WordConformanceTier::EditRefusedCorrupt,
        expected_code: Some("FIELD_UNBALANCED_END"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", unbal_end_doc.as_bytes()),
        ]),
    });

    let frac_dml_doc = BASE_CLEAN_DOC.replace(
        "<w:t>Calibration baseline paragraph</w:t>",
        "<w:drawing><wp:inline><wp:extent cx=\"914400.5\" cy=\"914400\"/><wp:docPr id=\"1\" name=\"Pic\"/><a:graphic/></wp:inline></w:drawing>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 15,
        slug: "15-dml-fractional-coord-active",
        expected_tier: WordConformanceTier::EditRefusedCorrupt,
        expected_code: Some("DML_FRACTIONAL_COORD"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", frac_dml_doc.as_bytes()),
        ]),
    });

    let ct_with_comments = BASE_CT_XML.replace(
        "</Types>",
        "<Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/></Types>",
    );
    let comments_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdCm\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"comments.xml\"/>\
</Relationships>";
    let dup_comments_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:comments xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:comment w:id=\"1\" w:author=\"A\"><w:p><w:r><w:t>One</w:t></w:r></w:p></w:comment>\
<w:comment w:id=\"1\" w:author=\"B\"><w:p><w:r><w:t>Two</w:t></w:r></w:p></w:comment>\
</w:comments>";
    cases.push(BuiltinCalibrationCase {
        id: 16,
        slug: "16-duplicate-comment-id",
        expected_tier: WordConformanceTier::EditRefusedCorrupt,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", ct_with_comments.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            ("word/_rels/document.xml.rels", comments_rels.as_bytes()),
            ("word/comments.xml", dup_comments_xml.as_bytes()),
        ]),
    });

    let dangling_cm_doc = BASE_CLEAN_DOC.replace(
        "<w:p>",
        "<w:p><w:commentRangeStart w:id=\"77\"/><w:commentRangeEnd w:id=\"77\"/>",
    );
    let single_comment_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:comments xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:comment w:id=\"1\" w:author=\"A\"><w:p><w:r><w:t>One</w:t></w:r></w:p></w:comment>\
</w:comments>";
    cases.push(BuiltinCalibrationCase {
        id: 17,
        slug: "17-dangling-comment-reference",
        expected_tier: WordConformanceTier::EditRefusedCorrupt,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", ct_with_comments.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", dangling_cm_doc.as_bytes()),
            ("word/_rels/document.xml.rels", comments_rels.as_bytes()),
            ("word/comments.xml", single_comment_xml.as_bytes()),
        ]),
    });

    let wrong_reltype_styles = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdSt\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"styles.xml\"/>\
</Relationships>";
    let ct_with_styles = BASE_CT_XML.replace(
        "</Types>",
        "<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>",
    );
    let minimal_styles = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"/>";
    cases.push(BuiltinCalibrationCase {
        id: 18,
        slug: "18-wrong-part-reltype-contenttype",
        expected_tier: WordConformanceTier::EditRefusedCorrupt,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", ct_with_styles.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            (
                "word/_rels/document.xml.rels",
                wrong_reltype_styles.as_bytes(),
            ),
            ("word/styles.xml", minimal_styles.as_bytes()),
        ]),
    });

    let dangling_img_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdImg\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/missing.png\"/>\
</Relationships>";
    cases.push(BuiltinCalibrationCase {
        id: 19,
        slug: "19-dangling-media-rel",
        expected_tier: WordConformanceTier::ContentLoss,
        expected_code: Some("REL_DANGLING_TARGET"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            ("word/_rels/document.xml.rels", dangling_img_rels.as_bytes()),
        ]),
    });

    let unpaired_move_doc = BASE_CLEAN_DOC.replace(
        "<w:p>",
        "<w:moveFromRangeStart w:id=\"1\" w:name=\"mv1\"/><w:p>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 20,
        slug: "20-unpaired-move-tracking",
        expected_tier: WordConformanceTier::ContentLoss,
        expected_code: Some("REV_MOVE_UNPAIRED"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", unpaired_move_doc.as_bytes()),
        ]),
    });

    let img_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdImg1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/fake.png\"/>\
</Relationships>";
    cases.push(BuiltinCalibrationCase {
        id: 21,
        slug: "21-mismatched-media-magic",
        expected_tier: WordConformanceTier::ContentLoss,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            ("word/_rels/document.xml.rels", img_rels.as_bytes()),
            ("word/media/fake.png", b"GIF89a-not-a-png-header"),
        ]),
    });

    let ct_with_fn = BASE_CT_XML.replace(
        "</Types>",
        "<Override PartName=\"/word/footnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml\"/></Types>",
    );
    let fn_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdFn\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>\
</Relationships>";
    let fn_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:footnotes xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:footnote w:id=\"1\"><w:p><w:r><w:t>Note 1</w:t></w:r></w:p></w:footnote>\
</w:footnotes>";
    let dangling_fn_doc =
        BASE_CLEAN_DOC.replace("<w:r>", "<w:r><w:footnoteReference w:id=\"42\"/>");
    cases.push(BuiltinCalibrationCase {
        id: 22,
        slug: "22-dangling-footnote-reference",
        expected_tier: WordConformanceTier::ContentLoss,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", ct_with_fn.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", dangling_fn_doc.as_bytes()),
            ("word/_rels/document.xml.rels", fn_rels.as_bytes()),
            ("word/footnotes.xml", fn_xml.as_bytes()),
        ]),
    });

    cases.push(BuiltinCalibrationCase {
        id: 23,
        slug: "23-unreferenced-malformed-xml",
        expected_tier: WordConformanceTier::Warning,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", BASE_CLEAN_DOC.as_bytes()),
            ("customXml/unreferenced_broken.xml", b"<broken><unclosed>"),
        ]),
    });

    let empty_tc_doc = BASE_CLEAN_DOC.replace(
        "<w:p><w:r><w:t>Calibration baseline paragraph</w:t></w:r></w:p>",
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr><w:tc><w:tcPr/></w:tc></w:tr></w:tbl>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 24,
        slug: "24-table-cell-without-paragraph",
        expected_tier: WordConformanceTier::Warning,
        expected_code: Some("TABLE_TC_NO_PARAGRAPH"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", empty_tc_doc.as_bytes()),
        ]),
    });

    let deltext_outside_doc = BASE_CLEAN_DOC.replace(
        "<w:t>Calibration baseline paragraph</w:t>",
        "<w:delText>Outside del</w:delText>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 25,
        slug: "25-deltext-outside-del",
        expected_tier: WordConformanceTier::Warning,
        expected_code: Some("REV_DELTEXT_OUTSIDE_DEL"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", deltext_outside_doc.as_bytes()),
        ]),
    });

    let t_inside_del_doc = BASE_CLEAN_DOC.replace(
        "<w:r><w:t>Calibration baseline paragraph</w:t></w:r>",
        "<w:del w:id=\"1\" w:author=\"Ed\"><w:r><w:t>Inside del</w:t></w:r></w:del>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 26,
        slug: "26-w-t-inside-w-del",
        expected_tier: WordConformanceTier::Warning,
        expected_code: Some("REV_T_INSIDE_DEL"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", t_inside_del_doc.as_bytes()),
        ]),
    });

    let styles_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdSt\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
</Relationships>";
    let one_style = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:style w:type=\"paragraph\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>\
</w:styles>";
    let missing_style_doc = BASE_CLEAN_DOC.replace(
        "<w:p>",
        "<w:p><w:pPr><w:pStyle w:val=\"GhostHeading\"/></w:pPr>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 27,
        slug: "27-undefined-style-reference",
        expected_tier: WordConformanceTier::Warning,
        expected_code: Some("STYLE_UNKNOWN_REF"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", ct_with_styles.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", missing_style_doc.as_bytes()),
            ("word/_rels/document.xml.rels", styles_rels.as_bytes()),
            ("word/styles.xml", one_style.as_bytes()),
        ]),
    });

    let dup_bmk_doc = BASE_CLEAN_DOC.replace(
        "<w:p>",
        "<w:p><w:bookmarkStart w:id=\"5\" w:name=\"B1\"/><w:bookmarkStart w:id=\"5\" w:name=\"B2\"/><w:bookmarkEnd w:id=\"5\"/>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 28,
        slug: "28-duplicate-bookmark-id",
        expected_tier: WordConformanceTier::Warning,
        expected_code: None,
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", dup_bmk_doc.as_bytes()),
        ]),
    });

    let fallback_frac_doc = BASE_CLEAN_DOC.replace(
        "<w:t>Calibration baseline paragraph</w:t>",
        "<mc:AlternateContent><mc:Choice Requires=\"wp\"><w:t>Clean choice</w:t></mc:Choice><mc:Fallback><w:drawing><wp:inline><wp:extent cx=\"914400.75\" cy=\"914400\"/><wp:docPr id=\"2\" name=\"Fb\"/><a:graphic/></wp:inline></w:drawing></mc:Fallback></mc:AlternateContent>",
    );
    cases.push(BuiltinCalibrationCase {
        id: 29,
        slug: "29-dml-fallback-fractional",
        expected_tier: WordConformanceTier::Warning,
        expected_code: Some("DML_FRACTIONAL_COORD"),
        package_bytes: make_zip(&[
            ("[Content_Types].xml", BASE_CT_XML.as_bytes()),
            ("_rels/.rels", BASE_ROOT_RELS.as_bytes()),
            ("word/document.xml", fallback_frac_doc.as_bytes()),
        ]),
    });

    cases
}

pub fn verify_builtin_30_calibration_contracts() -> BuiltinCalibrationVerification {
    let vectors = synthesize_all_30_word_calibration_vectors();
    let total = vectors.len();
    let mut passed = 0usize;
    let mut failed = Vec::new();

    for case in &vectors {
        let rep: ValidationReport = validate_docx_bytes(&case.package_bytes);
        let code_ok = match case.expected_code {
            Some(c) => rep.findings.iter().any(|f| f.code == c),
            None => true,
        };
        if rep.worst_tier == case.expected_tier && code_ok {
            passed += 1;
        } else {
            failed.push((case.slug, case.expected_tier, rep.worst_tier));
        }
    }

    BuiltinCalibrationVerification {
        total_cases: total,
        passed_cases: passed,
        failed_slugs: failed,
    }
}
