// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runnable example: lay out a `.docx`, rasterize deterministic PNG pages,
//! export pure-Rust SVG 1.1, and verify byte-reproducible PDF 1.7 output.

use docx4::{Docx, MarkupViewMode, PdfExportOptions, RenderConfig, TrueTypeFontRegistry};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Docx::create_sample()?;
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();

    let png_pages = doc.render_all_pages_png(RenderConfig::new(120), &fonts)?;
    let svg_pages = doc.render_all_pages_svg(MarkupViewMode::AllMarkup, &fonts)?;

    let pdf_opts = PdfExportOptions {
        title: Some("docx4 Render & Export Example".to_string()),
        author: Some("docx4".to_string()),
        compress_streams: true,
        ..PdfExportOptions::default()
    };
    let pdf1 = doc.export_pdf_bytes(&fonts, &pdf_opts)?;
    let pdf2 = doc.export_pdf_bytes(&fonts, &pdf_opts)?;
    if pdf1 != pdf2 {
        return Err("PDF export was not byte-reproducible".into());
    }

    println!("docx4 render_and_export:");
    println!(
        "  png_pages: {} (page 1 = {} bytes)",
        png_pages.len(),
        png_pages.first().map(|b| b.len()).unwrap_or(0)
    );
    println!(
        "  svg_pages: {} (page 1 = {} bytes)",
        svg_pages.len(),
        svg_pages.first().map(|s| s.len()).unwrap_or(0)
    );
    println!(
        "  pdf_bytes: {} (byte-identical across repeated runs)",
        pdf1.len()
    );
    Ok(())
}
