// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use std::error::Error as _;

use docx4::{
    Docx, DocxDiagnostic, DocxErrorSpan, EditSession, MarkupViewMode, OpcError, ParagraphBuilder,
    RenderConfig, TrueTypeFontRegistry, XmlError,
};

#[test]
fn docx_diagnostic_builders_display_error_source_and_opc_conversions() {
    let bare = DocxDiagnostic::new("E_CUSTOM", "something failed", "Check input.");
    assert_eq!(bare.code, "E_CUSTOM");
    assert_eq!(bare.part, None);
    assert_eq!(bare.message, "something failed");
    assert_eq!(bare.hint, "Check input.");
    assert!(bare.source().is_none());
    assert_eq!(
        bare.to_string(),
        "[E_CUSTOM]: something failed | hint: Check input."
    );

    let with_part = bare.clone().with_part("word/document.xml");
    assert_eq!(with_part.part.as_deref(), Some("word/document.xml"));
    assert_eq!(
        with_part.to_string(),
        "[E_CUSTOM] (word/document.xml): something failed | hint: Check input."
    );
    assert_ne!(bare, with_part);

    let span = DocxErrorSpan::new("word/styles.xml");
    assert_eq!(span.part, "word/styles.xml");
    assert_eq!(span.byte_offset, None);
    assert_eq!(span.element_path, None);

    // Verify all OpcError -> DocxDiagnostic machine codes
    let cases: Vec<(OpcError, &'static str, Option<&str>)> = vec![
        (
            OpcError::CompressionRatioBomb {
                part: "word/document.xml".to_string(),
                ratio: 250,
            },
            "E_OPC_B1_ZIP_BOMB",
            Some("word/document.xml"),
        ),
        (
            OpcError::EntryFlood {
                count: 500,
                limit: 100,
            },
            "E_OPC_B2_ENTRY_FLOOD",
            None,
        ),
        (
            OpcError::Xml(XmlError::DtdForbidden),
            "E_XML_B5_DTD_FORBIDDEN",
            None,
        ),
        (
            OpcError::Xml(XmlError::TableDepthLimitExceeded { limit: 16 }),
            "E_XML_B4_TABLE_DEPTH_BOMB",
            None,
        ),
        (
            OpcError::PathTraversalOrInvalidName("../etc/passwd".to_string()),
            "E_OPC_B6_PATH_TRAVERSAL",
            Some("../etc/passwd"),
        ),
        (
            OpcError::ForbiddenExternalRelationship {
                rel_type: "http://example/attachedTemplate".to_string(),
                target: "https://evil.example/t.dotm".to_string(),
            },
            "E_OPC_B7_EXTERNAL_BEACON",
            None,
        ),
        (
            OpcError::MacroContentForbidden("word/vbaProject.bin".to_string()),
            "E_OPC_B8_MACRO_FORBIDDEN",
            Some("word/vbaProject.bin"),
        ),
        (
            OpcError::ActiveScriptInAltChunk("word/afchunk1.html".to_string()),
            "E_OPC_B8_ALTCHUNK_SCRIPT",
            Some("word/afchunk1.html"),
        ),
        (
            OpcError::InvalidMediaMagicBytes {
                part: "word/media/img1.png".to_string(),
                expected_mime: "image/png".to_string(),
            },
            "E_OPC_B10_MEDIA_MAGIC",
            Some("word/media/img1.png"),
        ),
        (OpcError::NotAZipArchive, "E_OPC_PACKAGE", None),
    ];

    for (err, expected_code, expected_part) in cases {
        let diag = DocxDiagnostic::from(err);
        assert_eq!(diag.code, expected_code);
        assert_eq!(diag.part.as_deref(), expected_part);
        assert!(!diag.message.is_empty());
        assert!(!diag.hint.is_empty());
    }
}

#[test]
fn render_config_constructors_clamp_dpi_and_set_markup_mode() {
    let def = RenderConfig::default();
    assert_eq!(def.dpi, 150);
    assert_eq!(def.markup_mode, MarkupViewMode::AllMarkup);

    assert_eq!(RenderConfig::new(10).dpi, 36);
    assert_eq!(RenderConfig::new(120).dpi, 120);
    assert_eq!(RenderConfig::new(2400).dpi, 600);
    assert_eq!(
        RenderConfig::new(120).markup_mode,
        MarkupViewMode::AllMarkup
    );

    let cfg = RenderConfig::default()
        .with_dpi(5)
        .with_markup_mode(MarkupViewMode::FinalAccepted);
    assert_eq!(cfg.dpi, 36);
    assert_eq!(cfg.markup_mode, MarkupViewMode::FinalAccepted);

    let cfg_hi = cfg
        .with_dpi(900)
        .with_markup_mode(MarkupViewMode::AllMarkup);
    assert_eq!(cfg_hi.dpi, 600);
    assert_eq!(cfg_hi.markup_mode, MarkupViewMode::AllMarkup);
    assert_ne!(cfg, cfg_hi);
    assert!(format!("{:?}", cfg_hi).contains("600"));
}

#[test]
fn create_sample_and_render_all_pages_svg_cover_single_and_multipage_export() {
    let mut sample = Docx::create_sample().expect("create_sample should succeed");
    let plain = sample.plain_text_body();
    assert!(plain.contains("docx4 Engineering Showcase Report"));
    assert!(plain.contains("Quarterly Throughput") || plain.contains("Architecture"));

    let saved = sample.save_bytes().expect("save sample bytes");
    let report = Docx::validate_bytes(&saved);
    assert!(
        report.is_word_editable_clean(),
        "sample validation findings: {:?}",
        report.findings
    );

    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let laid = sample
        .layout(&fonts, MarkupViewMode::AllMarkup)
        .expect("layout sample");
    let svgs = sample
        .render_all_pages_svg(MarkupViewMode::AllMarkup, &fonts)
        .expect("render sample svg");
    assert_eq!(svgs.len(), laid.pages.len());
    assert!(!svgs.is_empty());
    for svg in &svgs {
        assert!(svg.starts_with(r#"<?xml version="1.0" encoding="UTF-8"?>"#));
        assert!(svg.contains(r#"<svg xmlns="http://www.w3.org/2000/svg""#));
        assert!(svg.ends_with("</svg>\n"));
    }
    for token in ["docx4", "Engineering", "Showcase", "Report"] {
        assert!(
            svgs[0].contains(token),
            "expected sample SVG page 1 to contain '{}'",
            token
        );
    }

    // Multi-page SVG export via explicit page_break_before
    let base = Docx::builder()
        .heading1("PageOneTitle")
        .paragraph("First page paragraph content.")
        .build()
        .expect("build base doc");
    let mut session = EditSession::from_docx(base);
    session.append_paragraph(
        ParagraphBuilder::new()
            .page_break_before(true)
            .text("SecondPageMarker")
            .build(),
    );
    let multi = session.into_docx();
    let multi_svgs = multi
        .render_all_pages_svg(MarkupViewMode::FinalAccepted, &fonts)
        .expect("render multipage svg");
    assert_eq!(multi_svgs.len(), 2);
    assert!(multi_svgs[0].contains("PageOneTitle"));
    assert!(!multi_svgs[0].contains("SecondPageMarker"));
    assert!(multi_svgs[1].contains("SecondPageMarker"));
}

#[test]
fn open_reader_lenient_records_human_readable_warnings_for_malformed_optional_parts() {
    let mut doc = Docx::builder()
        .paragraph("Resilient main body text")
        .build()
        .expect("build base docx");
    let bytes = doc.save_bytes().expect("save base docx");
    let mut pkg = docx4::OpcPackage::open(&bytes, &docx4::PackageLimits::default())
        .expect("open opc package");

    let malformed_parts = [
        "word/styles.xml",
        "word/theme/theme1.xml",
        "word/numbering.xml",
        "word/settings.xml",
        "word/footnotes.xml",
        "word/endnotes.xml",
        "word/comments.xml",
    ];
    for part in malformed_parts {
        pkg.entries.insert(
            part.to_string(),
            docx4_opc::EntryPayload::DirtyUncompressed(b"<broken><unclosed>".to_vec()),
        );
    }
    let broken_zip = pkg.try_save_unchecked().expect("serialize zip");

    let reopened = Docx::open_reader_lenient(&broken_zip).expect("lenient open should recover");
    assert!(reopened
        .plain_text_body()
        .contains("Resilient main body text"));

    for expected_part in malformed_parts {
        let warning = reopened
            .warnings()
            .iter()
            .find(|w| w.part == expected_part)
            .unwrap_or_else(|| panic!("expected warning for {}", expected_part));
        assert!(
            !warning.detail.is_empty(),
            "warning detail for {} should be non-empty",
            expected_part
        );
        // Formatted via Display (e.g. "unclosed XML elements..."), not raw Debug enum syntax
        assert!(
            !warning.detail.contains("UnclosedTags"),
            "warning detail for {} should use Display, got: {}",
            expected_part,
            warning.detail
        );
    }
}
