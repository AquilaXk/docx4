// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_model::OpcPackageModelExt;
use docx4_opc::{
    lenient_recover::{open_package_lenient, RecoveryIssueKind},
    zip64_preflight::build_deterministic_zip64_archive,
    OpcPackage, PackageLimits,
};
use docx4_xml::XmlLimits;

#[test]
fn lenient_recovery_salvages_document_when_central_directory_is_truncated() {
    let parts = vec![
        (
            String::from("word/document.xml"),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Recovered After Crash</w:t></w:r></w:p></w:body>
</w:document>"#
                .to_vec(),
        ),
        (
            String::from("word/styles.xml"),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#
                .to_vec(),
        ),
    ];

    let full_zip = build_deterministic_zip64_archive(&parts, false);
    let truncated_len = full_zip.len() - 48;
    let damaged_zip = &full_zip[..truncated_len];

    assert!(OpcPackage::open(damaged_zip, &PackageLimits::default()).is_err());

    let outcome = OpcPackage::open_lenient_with_warnings(damaged_zip, &PackageLimits::default())
        .expect("lenient recovery succeeds");
    assert!(outcome.used_local_header_salvage);
    assert!(outcome
        .warnings
        .iter()
        .any(|w| w.kind == RecoveryIssueKind::MissingCentralDirectory));
    assert!(outcome
        .warnings
        .iter()
        .any(|w| w.kind == RecoveryIssueKind::SynthesizedContentTypes));
    assert!(outcome
        .warnings
        .iter()
        .any(|w| w.kind == RecoveryIssueKind::SynthesizedRootRels));

    let doc = outcome
        .package
        .load_main_document(&XmlLimits::default())
        .expect("recovered main document parses");
    assert_eq!(doc.plain_text().trim(), "Recovered After Crash");

    let resaved = outcome.package.save().expect("resaved clean archive");
    let clean_reopen = OpcPackage::open(&resaved, &PackageLimits::default()).unwrap();
    assert_eq!(
        clean_reopen
            .load_main_document(&XmlLimits::default())
            .unwrap()
            .plain_text()
            .trim(),
        "Recovered After Crash"
    );
}

#[test]
fn lenient_recovery_drops_corrupt_sidecar_xml_while_keeping_main_story_and_tolerating_bad_crc() {
    let parts = vec![
        (
            String::from("word/document.xml"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Primary Story Intact</w:t></w:r></w:p></w:body>
</w:document>"#
                .to_vec(),
        ),
        (
            String::from("word/comments.xml"),
            b"<w:comments><unclosed_corrupt_tag>".to_vec(),
        ),
    ];
    let mut raw = build_deterministic_zip64_archive(&parts, false);
    raw[14] ^= 0xFF;
    let cut = raw.len() - 30;
    raw.truncate(cut);

    let outcome = open_package_lenient(&raw, &PackageLimits::default()).unwrap();
    assert!(outcome.used_local_header_salvage);
    assert!(outcome
        .warnings
        .iter()
        .any(|w| w.kind == RecoveryIssueKind::InvalidXmlPartDropped));
    assert!(outcome.package.part_bytes("word/comments.xml").is_none());
    let main_doc = outcome
        .package
        .load_main_document(&XmlLimits::default())
        .unwrap();
    assert_eq!(main_doc.plain_text().trim(), "Primary Story Intact");
}
