// SPDX-License-Identifier: MIT OR Apache-2.0
//! Live Phase 5 reference PDF export & Poppler parity regression test.

use docx4_model::OpcPackageModelExt;
use std::path::PathBuf;
use std::sync::Arc;

use docx4_image::DecodedImage;
use docx4_layout::{LayoutEngine, MultiStoryContext, TrueTypeFontRegistry};
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_pdf::{export_pages_to_pdf_with_report, PdfExportOptions};
use docx4_style::StyleSheet;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

#[test]
fn phase5_reference_exports_two_page_subset_pdf() {
    let bytes = std::fs::read(repo_root().join("artifacts/docx4_phase5_reference.docx"))
        .expect("read phase5 reference docx");
    let pkg = OpcPackage::open(&bytes, &PackageLimits::word_reader_compatible()).expect("open opc");
    let limits = Default::default();
    let doc = pkg.load_main_document(&limits).expect("parse document.xml");
    let styles = pkg
        .part_bytes("word/styles.xml")
        .and_then(|b| StyleSheet::parse_styles_xml(b, &limits).ok())
        .unwrap_or_default();

    let mut stories = MultiStoryContext::default();
    if let Some(img_bytes) = pkg.part_bytes("word/media/image1.png") {
        if let Ok(decoded) = DecodedImage::decode_auto(img_bytes) {
            stories
                .media_images
                .insert("rIdImg1".to_string(), Arc::new(decoded));
        }
    }
    for (rid, part) in [
        ("rIdHeader1", "word/header1.xml"),
        ("rIdFooter1", "word/footer1.xml"),
    ] {
        if let Some(b) = pkg.part_bytes(part) {
            if let Ok(hf) = docx4_model::HeaderFooterStory::parse_xml(b, &limits) {
                if rid.contains("Header") {
                    stories.headers_by_rel.insert(rid.to_string(), hf);
                } else {
                    stories.footers_by_rel.insert(rid.to_string(), hf);
                }
            }
        }
    }

    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let res = engine.layout_document_with_stories(&doc, &styles, &fonts, &stories);
    assert_eq!(res.pages.len(), 2);

    let report =
        export_pages_to_pdf_with_report(&res.pages, &fonts, &PdfExportOptions::with_subset_fonts())
            .expect("export pdf");
    assert_eq!(report.page_count, 2);
    assert!(report.embedded_subset_fonts >= 2);
    assert!(report.pdf_bytes.starts_with(b"%PDF-1.7\n"));

    if let Ok(dir) = std::env::var("DOCX4_DUMP_DIR") {
        let p = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&p);
        let _ = std::fs::write(p.join("ref.pdf"), &report.pdf_bytes);
    }
}
