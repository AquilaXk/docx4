// SPDX-License-Identifier: MIT OR Apache-2.0
//! Live corpus pagination regression suite (`61745.docx` == 1p, `spec_tbl-props.docx` == 2p)
//! and 150-DPI PNG rendering verification (`artifacts/docx4_phase5_reference.docx`).

use docx4_model::OpcPackageModelExt;
use std::path::PathBuf;
use std::sync::Arc;

use docx4_image::DecodedImage;
use docx4_layout::{LayoutEngine, MultiStoryContext, TrueTypeFontRegistry};
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_render::PagePixelRenderer;
use docx4_style::StyleSheet;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn load_docx_parts(rel_path: &str) -> (docx4_model::WordDocument, StyleSheet, MultiStoryContext) {
    let bytes = std::fs::read(repo_root().join(rel_path)).expect("read docx fixture");
    let pkg = OpcPackage::open(&bytes, &PackageLimits::word_reader_compatible()).expect("open opc");
    let limits = Default::default();
    let doc = pkg.load_main_document(&limits).expect("parse document.xml");
    let mut styles = pkg
        .part_bytes("word/styles.xml")
        .and_then(|b| StyleSheet::parse_styles_xml(b, &limits).ok())
        .unwrap_or_default();
    if let Some(theme) = pkg.part_bytes("word/theme/theme1.xml") {
        let _ = styles.apply_theme_xml(theme, &limits);
    }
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
    (doc, styles, stories)
}

#[test]
fn corpus_61745_paginates_to_single_page_matching_reference() {
    let (doc, styles, stories) = load_docx_parts("tests/corpus/poi_word_samples/61745.docx");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let res = engine.layout_document_with_stories(&doc, &styles, &fonts, &stories);
    assert_eq!(
        res.pages.len(),
        1,
        "61745.docx must paginate to 1 page matching headless reference renderer"
    );
}

#[test]
fn corpus_spec_tbl_props_paginates_to_two_pages_matching_reference() {
    let (doc, styles, stories) =
        load_docx_parts("tests/corpus/word_real_samples/spec_tbl-props.docx");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let res = engine.layout_document_with_stories(&doc, &styles, &fonts, &stories);
    assert_eq!(
        res.pages.len(),
        2,
        "spec_tbl-props.docx must paginate to 2 pages matching headless reference renderer"
    );
}

#[test]
fn phase5_reference_renders_two_a4_pages_at_150_dpi() {
    let (doc, styles, stories) = load_docx_parts("artifacts/docx4_phase5_reference.docx");
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut engine = LayoutEngine::default();
    let res = engine.layout_document_with_stories(&doc, &styles, &fonts, &stories);
    assert_eq!(res.pages.len(), 2);

    let mut renderer = PagePixelRenderer::new();
    let dump_dir = std::env::var("DOCX4_DUMP_DIR").ok().map(PathBuf::from);
    for (idx, page) in res.pages.iter().enumerate() {
        let pix = renderer.render_page(page, 150, &fonts);
        assert_eq!(pix.width, 1241);
        assert_eq!(pix.height, 1754);
        let png = pix.encode_png().expect("encode png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        if let Some(ref dir) = dump_dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join(format!("page_{:03}.png", idx + 1)), &png);
        }
    }
}
