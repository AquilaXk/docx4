// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_xml::{
    mc_preprocessor::{preprocess_markup_compatibility, McCapabilityProfile},
    xpath_query::{evaluate_xpath_text, mutate_xpath_value, parse_prefix_mappings},
    XmlDocument, XmlLimits,
};

#[test]
fn markup_compatibility_selects_wps_choice_on_word2024_and_vml_fallback_on_word2007() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
            xmlns:v="urn:schemas-microsoft-com:vml"
            xmlns:ext99="http://example.com/future/2099"
            mc:Ignorable="wps ext99"
            mc:ProcessContent="ext99:wrapper">
  <w:body>
    <w:p>
      <w:r>
        <mc:AlternateContent>
          <mc:Choice Requires="wps">
            <w:drawing><wps:wsp><wps:txbx><w:txbxContent><w:p><w:r><w:t>ModernDML</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></w:drawing>
          </mc:Choice>
          <mc:Fallback>
            <w:pict><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>LegacyVML</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict>
          </mc:Fallback>
        </mc:AlternateContent>
      </w:r>
    </w:p>
    <ext99:wrapper>
      <w:p><w:r><w:t>UnwrappedProcessContent</w:t></w:r></w:p>
    </ext99:wrapper>
    <ext99:droppedMeta>
      <w:p><w:r><w:t>MustBeIgnored</w:t></w:r></w:p>
    </ext99:droppedMeta>
  </w:body>
</w:document>"#;

    let parsed = XmlDocument::parse_streaming(xml, &XmlLimits::default()).unwrap();

    let modern = parsed.preprocess_mc_word2024().unwrap();
    let modern_txt = modern.root.deep_text_concat();
    assert!(modern_txt.contains("ModernDML"));
    assert!(!modern_txt.contains("LegacyVML"));
    assert!(modern_txt.contains("UnwrappedProcessContent"));
    assert!(!modern_txt.contains("MustBeIgnored"));

    let legacy_2007 =
        preprocess_markup_compatibility(&parsed, &McCapabilityProfile::word_2007_baseline())
            .unwrap();
    let legacy_txt = legacy_2007.root.deep_text_concat();
    assert!(legacy_txt.contains("LegacyVML"));
    assert!(!legacy_txt.contains("ModernDML"));
    assert!(legacy_txt.contains("UnwrappedProcessContent"));
    assert!(!legacy_txt.contains("MustBeIgnored"));
}

#[test]
fn markup_compatibility_enforces_must_understand_and_rejects_duplicate_fallbacks() {
    let must_fail =
        br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
        xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
        xmlns:unk="urn:unknown:feature"
        mc:MustUnderstand="unk"><w:body/></w:document>"#;
    let doc = XmlDocument::parse_streaming(must_fail, &XmlLimits::default()).unwrap();
    assert!(doc.preprocess_mc_word2024().is_err());

    let dup_fb =
        br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
        xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
        xmlns:unk="urn:unknown:feature">
        <w:body>
          <mc:AlternateContent>
            <mc:Choice Requires="unk"><w:p/></mc:Choice>
            <mc:Fallback><w:p/></mc:Fallback>
            <mc:Fallback><w:p/></mc:Fallback>
          </mc:AlternateContent>
        </w:body></w:document>"#;
    let doc2 = XmlDocument::parse_streaming(dup_fb, &XmlLimits::default()).unwrap();
    assert!(doc2.preprocess_mc_word2024().is_err());
}

#[test]
fn xpath_query_and_mutation_support_ooxml_custom_xml_data_bindings() {
    let custom_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<inv:invoice xmlns:inv="http://schemas.contoso.com/invoice/2026" currency="KRW">
  <inv:customer id="C-100">
    <inv:name>Seoul Precision Labs</inv:name>
  </inv:customer>
  <inv:items>
    <inv:line sku="A1"><inv:title>Core Engine</inv:title><inv:amount>4500000</inv:amount></inv:line>
    <inv:line sku="B2"><inv:title>Validator Suite</inv:title><inv:amount>1900000</inv:amount></inv:line>
  </inv:items>
</inv:invoice>"#;

    let mut doc = XmlDocument::parse_streaming(custom_xml, &XmlLimits::default()).unwrap();
    let mappings_str = "xmlns:ns0='http://schemas.contoso.com/invoice/2026'";
    let map = parse_prefix_mappings(mappings_str);

    assert_eq!(
        doc.query_xpath("/ns0:invoice/@currency", mappings_str)
            .unwrap(),
        Some(String::from("KRW"))
    );
    assert_eq!(
        doc.query_xpath("/ns0:invoice/ns0:customer/ns0:name", mappings_str)
            .unwrap(),
        Some(String::from("Seoul Precision Labs"))
    );
    assert_eq!(
        evaluate_xpath_text(
            &doc.root,
            "/ns0:invoice/ns0:items/ns0:line[2]/ns0:title",
            &map
        )
        .unwrap(),
        Some(String::from("Validator Suite"))
    );
    assert_eq!(
        evaluate_xpath_text(&doc.root, "//ns0:line[@sku='A1']/ns0:amount", &map).unwrap(),
        Some(String::from("4500000"))
    );

    assert!(mutate_xpath_value(
        &mut doc.root,
        "/ns0:invoice/ns0:items/ns0:line[2]/ns0:amount",
        &map,
        "2500000"
    )
    .unwrap());
    assert!(mutate_xpath_value(&mut doc.root, "/ns0:invoice/@currency", &map, "USD").unwrap());

    assert_eq!(
        evaluate_xpath_text(
            &doc.root,
            "/ns0:invoice/ns0:items/ns0:line[2]/ns0:amount",
            &map
        )
        .unwrap(),
        Some(String::from("2500000"))
    );
    assert_eq!(
        doc.query_xpath("/ns0:invoice/@currency", mappings_str)
            .unwrap(),
        Some(String::from("USD"))
    );
}
