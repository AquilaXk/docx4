// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4::prelude::*;
use docx4_model::{
    convert_vml_shape_to_drawing_scene, evaluate_custom_xml_xpath, parse_ffdata_element,
    parse_sdt_element, parse_vml_shape_element, serialize_ffdata_element, serialize_sdt_control,
    update_custom_xml_xpath, LegacyFormKind, SdtKind, VmlPrimitiveKind,
};
use docx4_omml::{
    format_omml_to_latex, format_omml_to_mathml, format_omml_to_unicodemath,
    parse_latex_math_to_omml, parse_unicodemath_to_omml,
};
use docx4_xml::{parse_xml_bytes, XmlLimits};

#[test]
fn pr03_strict_ooxml_flat_opc_wordml2003_and_encrypted_agile_standard_roundtrips() {
    let mut doc = Docx::builder()
        .heading1("PR-03 Multi-Container & OffCrypto Verification")
        .paragraph("한국어 본문과 Strict OOXML, Flat OPC, WordML 2003, AES-256 Agile 왕복 검증")
        .build()
        .unwrap();
    let expected_text = doc.plain_text_body();

    let strict_bytes = doc.save_strict_bytes().unwrap();
    let reopened_strict = Docx::open_any_bytes(&strict_bytes, None).unwrap();
    assert_eq!(reopened_strict.plain_text_body(), expected_text);

    let flat_xml = doc.save_flat_opc_xml().unwrap();
    let reopened_flat = Docx::open_any_bytes(&flat_xml, None).unwrap();
    assert_eq!(reopened_flat.plain_text_body(), expected_text);

    let wml2003_xml = doc.save_wordml_2003_xml().unwrap();
    let reopened_2003 = Docx::open_any_bytes(&wml2003_xml, None).unwrap();
    assert!(reopened_2003.plain_text_body().contains("한국어 본문"));

    let enc_agile = doc
        .save_encrypted_agile_with_spins("AgilePass#2026", 1_500)
        .unwrap();
    assert!(Docx::open_any_bytes(&enc_agile, None).is_err());
    assert!(Docx::open_any_bytes(&enc_agile, Some("Wrong")).is_err());
    let dec_agile = Docx::open_any_bytes(&enc_agile, Some("AgilePass#2026")).unwrap();
    assert_eq!(dec_agile.plain_text_body(), expected_text);

    let enc_std = doc.save_encrypted_standard("StdPass#2007").unwrap();
    let dec_std = Docx::open_any_bytes(&enc_std, Some("StdPass#2007")).unwrap();
    assert_eq!(dec_std.plain_text_body(), expected_text);
}

#[test]
fn pr03_sdt_custom_xml_xpath_vml_legacy_forms_and_omml_bridges() {
    let sdt_xml = r##"<w:sdt xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"><w:sdtPr><w:id w:val="42"/><w:alias w:val="Customer"/><w:tag w:val="cust_tag"/><w:dataBinding w:xpath="/invoice/customer[@tier='VIP']/name"/><w14:checkbox><w14:checked w14:val="1"/></w14:checkbox></w:sdtPr><w:sdtContent><w:p><w:r><w:t>☒</w:t></w:r></w:p></w:sdtContent></w:sdt>"##.as_bytes();
    let sdoc = parse_xml_bytes(sdt_xml, &XmlLimits::default()).unwrap();
    let ctrl = parse_sdt_element(&sdoc.root).unwrap();
    assert_eq!(ctrl.id, Some(42));
    assert!(matches!(ctrl.kind, SdtKind::Checkbox { checked: true, .. }));
    let re_el = serialize_sdt_control(&ctrl);
    assert_eq!(
        parse_sdt_element(&re_el).unwrap().alias.as_deref(),
        Some("Customer")
    );

    let cxml = r##"<invoice id="INV-9"><customer tier="STD"><name>Alice</name></customer><customer tier="VIP"><name>김하늘</name></customer></invoice>"##.as_bytes();
    let mut cdoc = parse_xml_bytes(cxml, &XmlLimits::default()).unwrap();
    assert_eq!(
        evaluate_custom_xml_xpath(&cdoc.root, "/invoice/customer[@tier='VIP']/name").as_deref(),
        Some("김하늘")
    );
    assert_eq!(
        evaluate_custom_xml_xpath(&cdoc.root, "/invoice/@id").as_deref(),
        Some("INV-9")
    );
    assert!(update_custom_xml_xpath(
        &mut cdoc.root,
        "/invoice/customer[1]/name",
        "박서준"
    ));
    assert_eq!(
        evaluate_custom_xml_xpath(&cdoc.root, "/invoice/customer[1]/name").as_deref(),
        Some("박서준")
    );

    let ff_xml = r##"<w:ffData xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:name w:val="Dept"/><w:enabled/><w:ddList><w:result w:val="1"/><w:listEntry w:val="Core"/><w:listEntry w:val="Layout"/></w:ddList></w:ffData>"##.as_bytes();
    let fdoc = parse_xml_bytes(ff_xml, &XmlLimits::default()).unwrap();
    let ff = parse_ffdata_element(&fdoc.root).unwrap();
    assert!(
        matches!(&ff.kind, LegacyFormKind::DropDown { selected_index: 1, entries } if entries.len() == 2)
    );
    let ff_re = parse_ffdata_element(&serialize_ffdata_element(&ff)).unwrap();
    assert_eq!(ff_re.name.as_deref(), Some("Dept"));

    let vml_xml = r##"<v:roundrect xmlns:v="urn:schemas-microsoft-com:vml" xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" id="Rounded1" style="position:absolute;left:36pt;top:18pt;width:120pt;height:60pt;rotation:15" fillcolor="#1F4E79" strokecolor="#000000"><v:textbox><w:txbxContent><w:p><w:r><w:t>VML Box</w:t></w:r></w:p></w:txbxContent></v:textbox></v:roundrect>"##.as_bytes();
    let vdoc = parse_xml_bytes(vml_xml, &XmlLimits::default()).unwrap();
    let vshape = parse_vml_shape_element(&vdoc.root).unwrap();
    assert_eq!(vshape.primitive, VmlPrimitiveKind::RoundRect);
    assert_eq!(vshape.width_twip, Twip(2400));
    let scene = convert_vml_shape_to_drawing_scene(&vshape, 901);
    assert_eq!(scene.shapes.len(), 1);

    let expr = parse_latex_math_to_omml(r"\sum_{k=1}^{n} k^{2} = \frac{n(n+1)(2n+1)}{6}");
    assert!(format_omml_to_mathml(&expr, true).contains("<mfrac>"));
    let um = format_omml_to_unicodemath(&expr);
    assert!(!parse_unicodemath_to_omml(&um).nodes.is_empty());
    assert!(format_omml_to_latex(&expr).contains("\\frac"));
}
