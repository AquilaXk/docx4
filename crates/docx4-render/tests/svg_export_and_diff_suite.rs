// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use std::sync::Arc;

use docx4_image::{decode_png, DecodedImage};
use docx4_layout::{DrawCmd, PageDisplayList};
use docx4_render::{compare_png_bytes, render_page_to_svg, RgbaPixmap};
use docx4_units::{DashPatternBits, HalfPt, PointTwip, Twip};

fn empty_page(width_twip: Twip, height_twip: Twip) -> PageDisplayList {
    PageDisplayList {
        page_index: 0,
        width_twip,
        height_twip,
        commands: Vec::new(),
        placed_lines: Vec::new(),
        placed_shapes: Vec::new(),
        placed_charts: Vec::new(),
        placed_math_boxes: Vec::new(),
    }
}

fn decode_base64_for_test(input: &str) -> Vec<u8> {
    fn val(b: u8) -> u8 {
        match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            other => panic!("unexpected base64 byte: {}", other),
        }
    }
    let bytes = input.as_bytes();
    assert_eq!(bytes.len() % 4, 0, "base64 length must be a multiple of 4");
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let mut i = 0;
    while i < bytes.len() {
        let a = val(bytes[i]);
        let b = val(bytes[i + 1]);
        out.push((a << 2) | (b >> 4));
        if bytes[i + 2] != b'=' {
            let c = val(bytes[i + 2]);
            out.push((b << 4) | (c >> 2));
            if bytes[i + 3] != b'=' {
                let d = val(bytes[i + 3]);
                out.push((c << 6) | d);
            }
        }
        i += 4;
    }
    out
}

#[test]
fn svg_export_emits_fill_and_stroke_rects_with_opacity_and_clamping() {
    let mut tiny_page = empty_page(Twip(0), Twip(-100));
    tiny_page.commands.push(DrawCmd::FillRect {
        x: Twip(20),
        y: Twip(40),
        w: Twip(-10),
        h: Twip(100),
        rgba_hex: " #1F4E7980 ".to_string(),
    });
    tiny_page.commands.push(DrawCmd::FillRect {
        x: Twip(60),
        y: Twip(80),
        w: Twip(200),
        h: Twip(120),
        rgba_hex: "#AABBCCFF".to_string(),
    });
    tiny_page.commands.push(DrawCmd::FillRect {
        x: Twip(100),
        y: Twip(120),
        w: Twip(80),
        h: Twip(40),
        rgba_hex: "112233ZZ".to_string(),
    });
    tiny_page.commands.push(DrawCmd::FillRect {
        x: Twip(140),
        y: Twip(160),
        w: Twip(80),
        h: Twip(40),
        rgba_hex: "#123".to_string(),
    });
    tiny_page.commands.push(DrawCmd::StrokeRect {
        x: Twip(200),
        y: Twip(240),
        w: Twip(400),
        h: Twip(300),
        stroke_twip: Twip(40),
        rgba_hex: "0F172A".to_string(),
    });
    tiny_page.commands.push(DrawCmd::StrokeRect {
        x: Twip(220),
        y: Twip(260),
        w: Twip(-20),
        h: Twip(100),
        stroke_twip: Twip(0),
        rgba_hex: "#DC262680".to_string(),
    });

    let svg = render_page_to_svg(&tiny_page);
    assert!(svg.contains(r#"width="1.00pt" height="1.00pt" viewBox="0 0 1.00 1.00""#));
    assert!(svg.contains(
        r##"<rect x="1.00" y="2.00" width="0.00" height="5.00" fill="#1F4E79" fill-opacity="0.502"/>"##
    ));
    assert!(
        svg.contains(r##"<rect x="3.00" y="4.00" width="10.00" height="6.00" fill="#AABBCC"/>"##)
    );
    assert!(
        svg.contains(r##"<rect x="5.00" y="6.00" width="4.00" height="2.00" fill="#112233"/>"##)
    );
    assert!(
        svg.contains(r##"<rect x="7.00" y="8.00" width="4.00" height="2.00" fill="#000000"/>"##)
    );
    assert!(svg.contains(
        r##"<rect x="10.00" y="12.00" width="20.00" height="15.00" fill="none" stroke="#0F172A" stroke-width="2.00"/>"##
    ));
    assert!(svg.contains(
        r##"<rect x="11.00" y="13.00" width="0.00" height="5.00" fill="none" stroke="#DC2626" stroke-width="0.25" stroke-opacity="0.502"/>"##
    ));
}

#[test]
fn svg_export_emits_rounded_rects_for_all_fill_and_stroke_combinations() {
    let mut page = empty_page(Twip(11906), Twip(16838));
    // Opaque fill + opaque stroke
    page.commands.push(DrawCmd::FillRoundedRect {
        x: Twip(100),
        y: Twip(100),
        w: Twip(600),
        h: Twip(300),
        radius_twip: Twip(60),
        fill_hex: Some("2563EB".to_string()),
        stroke_hex: Some("1E3A8A".to_string()),
        stroke_twip: Twip(30),
    });
    // Semi-transparent fill + semi-transparent stroke
    page.commands.push(DrawCmd::FillRoundedRect {
        x: Twip(100),
        y: Twip(500),
        w: Twip(600),
        h: Twip(300),
        radius_twip: Twip(40),
        fill_hex: Some("10B98140".to_string()),
        stroke_hex: Some("065F4680".to_string()),
        stroke_twip: Twip(20),
    });
    // No fill + no stroke
    page.commands.push(DrawCmd::FillRoundedRect {
        x: Twip(100),
        y: Twip(900),
        w: Twip(400),
        h: Twip(200),
        radius_twip: Twip(-20),
        fill_hex: None,
        stroke_hex: None,
        stroke_twip: Twip(0),
    });
    // No fill + thin opaque stroke
    page.commands.push(DrawCmd::FillRoundedRect {
        x: Twip(100),
        y: Twip(1200),
        w: Twip(400),
        h: Twip(200),
        radius_twip: Twip(20),
        fill_hex: None,
        stroke_hex: Some("334155".to_string()),
        stroke_twip: Twip(1),
    });

    let svg = render_page_to_svg(&page);
    assert!(svg.contains(
        r##"<rect x="5.00" y="5.00" width="30.00" height="15.00" rx="3.00" ry="3.00" fill="#2563EB" stroke="#1E3A8A" stroke-width="1.50"/>"##
    ));
    assert!(svg.contains(
        r##"<rect x="5.00" y="25.00" width="30.00" height="15.00" rx="2.00" ry="2.00" fill="#10B981" fill-opacity="0.251" stroke="#065F46" stroke-width="1.00" stroke-opacity="0.502"/>"##
    ));
    assert!(svg.contains(
        r##"<rect x="5.00" y="45.00" width="20.00" height="10.00" rx="0.00" ry="0.00" fill="none"/>"##
    ));
    assert!(svg.contains(
        r##"<rect x="5.00" y="60.00" width="20.00" height="10.00" rx="1.00" ry="1.00" fill="none" stroke="#334155" stroke-width="0.25"/>"##
    ));
}

#[test]
fn svg_export_emits_lines_text_styles_xml_escaping_and_skips_empty_clusters() {
    let mut page = empty_page(Twip(11906), Twip(16838));
    page.commands.push(DrawCmd::DrawLine {
        x0: Twip(200),
        y0: Twip(400),
        x1: Twip(1200),
        y1: Twip(400),
        stroke_twip: Twip(30),
        rgba_hex: "111827".to_string(),
    });
    page.commands.push(DrawCmd::DrawLine {
        x0: Twip(200),
        y0: Twip(500),
        x1: Twip(1200),
        y1: Twip(600),
        stroke_twip: Twip(2),
        rgba_hex: "#EF444480".to_string(),
    });
    // Empty text cluster must be skipped
    page.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: "Carlito".to_string(),
        size_hps: HalfPt(24),
        bold: false,
        italic: false,
        color_hex: "000000".to_string(),
        x: Twip(200),
        baseline_y: Twip(700),
        text: String::new(),
    });
    // Bold + italic + semi-transparent + XML entities + control characters + kept whitespace
    page.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: "Font \"A\" & 'B'".to_string(),
        size_hps: HalfPt(0),
        bold: true,
        italic: true,
        color_hex: "33445580".to_string(),
        x: Twip(200),
        baseline_y: Twip(900),
        text: "a&b<c>d\"e'f\t\n\r\x00\x01\x1Fg".to_string(),
    });
    // Regular text (no bold, no italic)
    page.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: "Noto Sans".to_string(),
        size_hps: HalfPt(22),
        bold: false,
        italic: false,
        color_hex: "000000".to_string(),
        x: Twip(200),
        baseline_y: Twip(1100),
        text: "Plain line".to_string(),
    });

    let svg = render_page_to_svg(&page);
    assert!(svg.contains(
        r##"<line x1="10.00" y1="20.00" x2="60.00" y2="20.00" stroke="#111827" stroke-width="1.50"/>"##
    ));
    assert!(svg.contains(
        r##"<line x1="10.00" y1="25.00" x2="60.00" y2="30.00" stroke="#EF4444" stroke-width="0.25" stroke-opacity="0.502"/>"##
    ));
    // Only 2 <text elements emitted (empty cluster skipped)
    assert_eq!(svg.matches("<text ").count(), 2);
    assert!(svg.contains(r##"font-family="Font &quot;A&quot; &amp; &#39;B&#39;, sans-serif""##));
    assert!(svg.contains(r##"font-size="1.00" font-weight="bold" font-style="italic" fill="#334455" fill-opacity="0.502""##));
    assert!(svg.contains("a&amp;b&lt;c&gt;d&quot;e&#39;f\t\n\rg</text>"));
    assert!(!svg.contains('\x00'));
    assert!(!svg.contains('\x01'));
    assert!(!svg.contains('\x1F'));
    assert!(svg.contains(
        r##"<text x="10.00" y="55.00" font-family="Noto Sans, sans-serif" font-size="11.00" fill="#000000" xml:space="preserve">Plain line</text>"##
    ));
}

#[test]
fn svg_export_emits_polygons_and_polylines_open_closed_solid_and_dashed() {
    let mut page = empty_page(Twip(11906), Twip(16838));
    // Degenerate polygon (< 3 pts) must be skipped
    page.commands.push(DrawCmd::FillPolygon {
        points: vec![PointTwip::new(20, 20), PointTwip::new(40, 40)],
        fill_hex: "111111".to_string(),
    });
    // Semi-transparent polygon
    page.commands.push(DrawCmd::FillPolygon {
        points: vec![
            PointTwip::new(200, 200),
            PointTwip::new(600, 200),
            PointTwip::new(400, 500),
        ],
        fill_hex: "2563EB80".to_string(),
    });
    // Degenerate polyline (< 2 pts) must be skipped
    page.commands.push(DrawCmd::StrokePolyline {
        points: vec![PointTwip::new(100, 100)],
        closed: false,
        stroke_twip: Twip(20),
        dash: DashPatternBits(0),
        rgba_hex: "000000".to_string(),
    });
    // Open solid polyline (dash == 0)
    page.commands.push(DrawCmd::StrokePolyline {
        points: vec![
            PointTwip::new(100, 600),
            PointTwip::new(300, 700),
            PointTwip::new(500, 600),
        ],
        closed: false,
        stroke_twip: Twip(20),
        dash: DashPatternBits(0),
        rgba_hex: "0F172A".to_string(),
    });
    // Open solid polyline (dash == u16::MAX)
    page.commands.push(DrawCmd::StrokePolyline {
        points: vec![PointTwip::new(100, 800), PointTwip::new(500, 800)],
        closed: false,
        stroke_twip: Twip(20),
        dash: DashPatternBits(u16::MAX),
        rgba_hex: "1D4ED8".to_string(),
    });
    // Open dashed polyline
    page.commands.push(DrawCmd::StrokePolyline {
        points: vec![PointTwip::new(100, 900), PointTwip::new(500, 900)],
        closed: false,
        stroke_twip: Twip(10),
        dash: DashPatternBits(0xAAAA),
        rgba_hex: "059669".to_string(),
    });
    // Closed dashed semi-transparent polygon
    page.commands.push(DrawCmd::StrokePolyline {
        points: vec![
            PointTwip::new(200, 1000),
            PointTwip::new(600, 1000),
            PointTwip::new(400, 1300),
        ],
        closed: true,
        stroke_twip: Twip(1),
        dash: DashPatternBits(0xF0F0),
        rgba_hex: "DC262640".to_string(),
    });

    let svg = render_page_to_svg(&page);
    assert!(svg.contains(
        r##"<polygon points="10.00,10.00 30.00,10.00 20.00,25.00" fill="#2563EB" fill-opacity="0.502"/>"##
    ));
    assert!(svg.contains(
        r##"<polyline points="5.00,30.00 15.00,35.00 25.00,30.00" fill="none" stroke="#0F172A" stroke-width="1.00"/>"##
    ));
    assert!(svg.contains(
        r##"<polyline points="5.00,40.00 25.00,40.00" fill="none" stroke="#1D4ED8" stroke-width="1.00"/>"##
    ));
    assert!(svg.contains(
        r##"<polyline points="5.00,45.00 25.00,45.00" fill="none" stroke="#059669" stroke-width="0.50" stroke-dasharray="4,2"/>"##
    ));
    assert!(svg.contains(
        r##"<polygon points="10.00,50.00 30.00,50.00 20.00,65.00" fill="none" stroke="#DC2626" stroke-width="0.25" stroke-dasharray="4,2" stroke-opacity="0.251"/>"##
    ));
    assert_eq!(svg.matches("<polygon ").count(), 2);
    assert_eq!(svg.matches("<polyline ").count(), 3);
}

#[test]
fn svg_export_embeds_png_images_with_all_base64_padding_moduli() {
    // Deterministically find three small RGBA images whose encoded PNG byte lengths
    // cover length % 3 == 0, 1, and 2 so every branch of the base64 encoder is verified.
    let mut by_mod: [Option<(DecodedImage, Vec<u8>)>; 3] = [None, None, None];
    for w in 1u32..=12 {
        for h in 1u32..=12 {
            let mut pix = RgbaPixmap::new_solid(w, h, [(w * 19) as u8, (h * 37) as u8, 120, 255]);
            if w > 1 && h > 1 {
                pix.fill_rect(
                    0,
                    0,
                    (w / 2) as i32,
                    (h / 2) as i32,
                    [255, (w * 29) as u8, (h * 41) as u8, 200],
                );
            }
            let png = pix.encode_png().expect("encode valid png");
            let r = png.len() % 3;
            if by_mod[r].is_none() {
                by_mod[r] = Some((
                    DecodedImage {
                        width: w,
                        height: h,
                        rgba: pix.pixels,
                    },
                    png,
                ));
            }
            if by_mod.iter().all(Option::is_some) {
                break;
            }
        }
        if by_mod.iter().all(Option::is_some) {
            break;
        }
    }
    assert!(
        by_mod.iter().all(Option::is_some),
        "expected PNG samples covering all 3 base64 length moduli"
    );

    let mut page = empty_page(Twip(11906), Twip(16838));
    let mut expected_pngs = Vec::new();
    for (idx, slot) in by_mod.into_iter().enumerate() {
        let (img, png) = slot.unwrap();
        let (w_twip, h_twip) = if idx == 0 {
            (Twip(0), Twip(0)) // Verify .max(1.0) clamp on DrawImage dimensions
        } else {
            (Twip(400), Twip(240))
        };
        page.commands.push(DrawCmd::DrawImage {
            x: Twip(200 + (idx as i32) * 500),
            y: Twip(200),
            w: w_twip,
            h: h_twip,
            image: Arc::new(img),
        });
        expected_pngs.push(png);
    }

    let svg = render_page_to_svg(&page);
    assert!(svg.contains(
        r#"<image x="10.00" y="10.00" width="1.00" height="1.00" href="data:image/png;base64,"#
    ));

    let prefix = "href=\"data:image/png;base64,";
    let mut embedded_b64 = Vec::new();
    let mut rest = svg.as_str();
    while let Some(pos) = rest.find(prefix) {
        let after = &rest[pos + prefix.len()..];
        let end = after.find('"').expect("closing quote for href");
        embedded_b64.push(&after[..end]);
        rest = &after[end + 1..];
    }
    assert_eq!(embedded_b64.len(), 3);

    for (idx, (b64, expected_png)) in embedded_b64.iter().zip(expected_pngs.iter()).enumerate() {
        match idx {
            0 => assert!(!b64.ends_with('=')),
            1 => assert!(b64.ends_with("==")),
            2 => assert!(b64.ends_with('=') && !b64.ends_with("==")),
            _ => unreachable!(),
        }
        let decoded_bytes = decode_base64_for_test(b64);
        assert_eq!(&decoded_bytes, expected_png);
        let decoded_img = decode_png(&decoded_bytes).expect("embedded PNG must decode cleanly");
        assert!(decoded_img.width >= 1 && decoded_img.height >= 1);
    }
}

#[test]
fn render_diff_to_json_error_paths_and_alpha_only_mismatch() {
    let base = RgbaPixmap::new_solid(16, 16, [120, 140, 160, 255]);
    let a_png = base.encode_png().expect("encode base png");

    // Alpha-only mismatch must register as a differing pixel (mutate alpha directly without blending)
    let mut alpha_changed = base.clone();
    for y in 0..4usize {
        for x in 0..4usize {
            let off = (y * 16 + x) * 4;
            alpha_changed.pixels[off + 3] = 128;
        }
    }
    let b_png = alpha_changed.encode_png().expect("encode alpha png");

    let (metrics, diff_png) =
        compare_png_bytes(&a_png, &b_png, 2.0, true).expect("compare valid pngs");
    assert_eq!(metrics.width, 16);
    assert_eq!(metrics.height, 16);
    assert_eq!(metrics.total_pixels, 256);
    assert_eq!(metrics.mismatched_pixels, 16);
    assert!((metrics.mismatch_percent - 6.25).abs() < 1e-6);
    assert!(!metrics.passed);
    let diff_bytes = diff_png.expect("diff png requested");
    assert!(diff_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    let json = metrics.to_json();
    assert!(json.contains(r#""width":16"#));
    assert!(json.contains(r#""height":16"#));
    assert!(json.contains(r#""total_pixels":256"#));
    assert!(json.contains(r#""mismatched_pixels":16"#));
    assert!(json.contains(r#""mismatch_percent":6.2500"#));
    assert!(json.contains(r#""threshold":2.0000"#));
    assert!(json.contains(r#""passed":false"#));

    // Error paths: corrupt left PNG, corrupt right PNG, mismatched dimensions
    let err_left = compare_png_bytes(b"not a png", &a_png, 2.0, false).unwrap_err();
    assert!(err_left.to_string().contains("decode left PNG failed"));

    let err_right = compare_png_bytes(&a_png, b"not a png", 2.0, false).unwrap_err();
    assert!(err_right.to_string().contains("decode right PNG failed"));

    let smaller = RgbaPixmap::new_solid(8, 8, [255, 255, 255, 255])
        .encode_png()
        .expect("encode small png");
    let err_dim = compare_png_bytes(&a_png, &smaller, 2.0, false).unwrap_err();
    assert!(err_dim.to_string().contains("PNG dimension mismatch"));
}
