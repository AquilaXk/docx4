// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_layout::{DrawCmd, LayoutEngine, PageDisplayList, TrueTypeFontRegistry};
use docx4_render::{downsample_thumbnail, render_page_parallel_tiles, PagePixelRenderer};
use docx4_style::StyleSheet;
use docx4_units::{DashPatternBits, HalfPt, PointTwip, Twip};

#[test]
fn multi_threaded_tile_pool_matches_single_thread_zero_lsb_diff() {
    let xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>Multi-threaded Tile Pool 0 LSB Exact Equivalence Test \xED\x95\x9C\xEA\xB8\x80</w:t></w:r></w:p><w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:right=\"1440\"/></w:sectPr></w:body></w:document>";
    let doc = docx4_model::parse_document_xml(xml, &Default::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut layout = LayoutEngine::default();
    let mut pages: Vec<PageDisplayList> =
        layout.layout_document(&doc, &StyleSheet::default(), &fonts);
    pages[0].commands.push(DrawCmd::FillPolygon {
        points: vec![
            PointTwip {
                x: Twip(1440),
                y: Twip(3600),
            },
            PointTwip {
                x: Twip(5000),
                y: Twip(3600),
            },
            PointTwip {
                x: Twip(3200),
                y: Twip(7200),
            },
        ],
        fill_hex: "1F4E79".to_string(),
    });
    pages[0].commands.push(DrawCmd::StrokePolyline {
        points: vec![
            PointTwip {
                x: Twip(1440),
                y: Twip(2000),
            },
            PointTwip {
                x: Twip(8000),
                y: Twip(9500),
            },
        ],
        closed: false,
        stroke_twip: Twip(40),
        dash: DashPatternBits::DASH,
        rgba_hex: "C62828".to_string(),
    });
    let _ = HalfPt(24);

    let mut single_renderer = PagePixelRenderer::new();
    let single = single_renderer.render_page(&pages[0], 150, &fonts);
    let parallel_4 = render_page_parallel_tiles(&pages[0], 150, &fonts, 4);
    let parallel_8 = render_page_parallel_tiles(&pages[0], 150, &fonts, 8);

    assert_eq!(single.width, parallel_4.width);
    assert_eq!(single.height, parallel_4.height);
    assert_eq!(
        single.pixels, parallel_4.pixels,
        "4-tile render must match single-thread 0 LSB"
    );
    assert_eq!(
        single.pixels, parallel_8.pixels,
        "8-tile render must match single-thread 0 LSB"
    );

    let thumb = downsample_thumbnail(&parallel_4, 240, 320);
    assert!(thumb.width <= 240 && thumb.height <= 320);
    assert!(thumb
        .encode_png()
        .unwrap()
        .starts_with(b"\x89PNG\r\n\x1a\n"));
}
