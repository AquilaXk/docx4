#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = docx4_xml::XmlLimits::default();
    if let Ok(doc) = docx4_xml::parse_xml_bytes(data, &limits) {
        let serialized = docx4_xml::serialize_xml_document(&doc);
        let _ = docx4_xml::parse_xml_bytes(&serialized, &limits);
    }
});
