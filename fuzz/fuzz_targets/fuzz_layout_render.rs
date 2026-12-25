#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(doc) = docx4::Docx::open_reader_lenient(data) {
        let fonts = docx4_layout::TrueTypeFontRegistry::default();
        if let Ok(laid) = doc.layout(&fonts, docx4_layout::MarkupViewMode::AllMarkup) {
            if let Some(first_page) = laid.pages.first() {
                let mut renderer = docx4_render::PagePixelRenderer::new();
                let _ = renderer.render_page(first_page, 72, &fonts);
            }
        }
    }
});
