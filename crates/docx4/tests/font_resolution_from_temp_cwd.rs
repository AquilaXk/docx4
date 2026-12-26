// SPDX-License-Identifier: MIT OR Apache-2.0
//! Verifies bundled font/asset lookup succeeds from a non-repo working directory (`std::env::temp_dir()`)
//! without relying on CWD-relative `assets/fonts` paths or `DOCX4_FONT_DIR`.

use docx4::prelude::*;
use docx4::{PagePixelRenderer, TrueTypeFontRegistry};

#[test]
fn bundled_fonts_resolve_from_non_repo_temp_cwd_without_env_var() {
    let orig_cwd = std::env::current_dir().expect("read original cwd");
    let orig_env = std::env::var_os("DOCX4_FONT_DIR");

    let temp_dir = std::env::temp_dir();
    std::env::set_current_dir(&temp_dir).expect("switch cwd to temp_dir");
    // Rust 2021 edition test process: isolated single-test binary, no concurrent env readers.
    std::env::remove_var("DOCX4_FONT_DIR");

    let registry = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let sample = Docx::create_sample().expect("create sample");
    let layout = sample
        .layout(&registry, MarkupViewMode::AllMarkup)
        .expect("layout from temp cwd");
    let mut renderer = PagePixelRenderer::new();
    let pix = renderer.render_page(&layout.pages[0], 72, &registry);

    // Restore environment before assertions
    if let Some(val) = orig_env {
        std::env::set_var("DOCX4_FONT_DIR", val);
    }
    let _ = std::env::set_current_dir(orig_cwd);

    assert!(
        registry.latin_regular.is_some(),
        "expected bundled Carlito-Regular.ttf to resolve from temp_dir without DOCX4_FONT_DIR"
    );
    assert!(
        registry.latin_bold.is_some(),
        "expected bundled Carlito-Bold.ttf to resolve from temp_dir without DOCX4_FONT_DIR"
    );
    assert!(
        registry.named.contains_key("__serif_reg"),
        "expected bundled LiberationSerif-Regular.ttf to resolve from temp_dir"
    );
    assert!(
        registry.named.contains_key("__cambria_reg"),
        "expected bundled Caladea-Regular.ttf to resolve from temp_dir"
    );
    assert!(pix.width > 100 && pix.height > 100);
    let non_white_px = pix
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] < 245 || px[1] < 245 || px[2] < 245)
        .count();
    assert!(
        non_white_px > 500,
        "expected visible rendered glyph ink from temp_dir, got {} px",
        non_white_px
    );
}
