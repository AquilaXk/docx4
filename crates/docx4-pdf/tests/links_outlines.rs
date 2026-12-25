// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::BTreeMap;
use std::sync::Arc;

use docx4_image::DecodedImage;
use docx4_layout::{DrawCmd, PageDisplayList, TrueTypeFontRegistry};
use docx4_pdf::images::{
    encode_1bit_stencil_mask, encode_png_predictor_rows, format_jpeg_xobject_dict,
    hash_image_rgba64, probe_jpeg_stream, split_rgba_to_rgb_and_alpha, JpegColorSpace,
};
use docx4_pdf::links::{
    auto_detect_links_in_pages, sanitize_rfc3986_uri, LinkHighlightMode, PdfLinkAnnot,
    PdfLinkTarget,
};
use docx4_pdf::outlines::{
    auto_extract_headings_from_pages, compile_outline_objects, PdfDestination, PdfOutlineItem,
};
use docx4_pdf::{export_pages_to_pdf_with_report, PdfExportOptions};
use docx4_units::{HalfPt, Twip};

fn make_page(idx: usize, cmds: Vec<DrawCmd>) -> PageDisplayList {
    PageDisplayList {
        page_index: idx,
        width_twip: Twip(11906),
        height_twip: Twip(16838),
        commands: cmds,
        placed_lines: Vec::new(),
        placed_shapes: Vec::new(),
        placed_charts: Vec::new(),
        placed_math_boxes: Vec::new(),
    }
}

#[test]
fn compiles_nested_outlines_with_open_collapsed_counts_and_auto_heading_extraction() {
    let mut ch1 = PdfOutlineItem::new_xyz("1. 아키텍처 개요", 0, 760.0);
    ch1.bold = true;
    ch1.color_rgb = Some([0.10, 0.25, 0.55]);
    let mut sec1_1 = PdfOutlineItem::new_xyz("1.1 메모리 모델", 0, 520.0);
    sec1_1.italic = true;
    sec1_1
        .children
        .push(PdfOutlineItem::new_xyz("1.1.1 BitChunk64", 0, 340.0));
    ch1.children.push(sec1_1);

    let mut ch2 = PdfOutlineItem::new_xyz("2. 벤치마크 결과", 1, 780.0);
    ch2.open = false;
    ch2.dest = PdfDestination::FitH {
        page_index: 1,
        top_pt: Some(780.0),
    };
    ch2.children
        .push(PdfOutlineItem::new_xyz("2.1 증분 조판", 1, 600.0));
    ch2.children
        .push(PdfOutlineItem::new_xyz("2.2 픽셀 정합성", 1, 400.0));

    let roots = vec![ch1, ch2];
    let (root_id, objs) = compile_outline_objects(&roots, 50, &[10, 11]).unwrap();
    assert_eq!(root_id, 50);
    assert_eq!(objs.len(), 7);

    let dumped: String = objs
        .iter()
        .map(|o| String::from_utf8_lossy(&o.dict_bytes).into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(dumped.contains("/Type /Outlines /First 51 0 R /Last 52 0 R /Count 4"));
    assert!(dumped.contains("/Count -2"));
    assert!(dumped.contains("/F 2"));
    assert!(dumped.contains("/F 1"));

    let p0 = make_page(
        0,
        vec![
            DrawCmd::DrawGlyphCluster {
                font_family: String::from("Carlito"),
                size_hps: HalfPt(36),
                bold: true,
                italic: false,
                color_hex: String::from("000000"),
                x: Twip(1440),
                baseline_y: Twip(2200),
                text: String::from("Chapter 1 Introduction"),
            },
            DrawCmd::DrawGlyphCluster {
                font_family: String::from("Carlito"),
                size_hps: HalfPt(28),
                bold: true,
                italic: false,
                color_hex: String::from("000000"),
                x: Twip(1440),
                baseline_y: Twip(3200),
                text: String::from("1.1 Core Goals"),
            },
        ],
    );
    let extracted = auto_extract_headings_from_pages(&[&p0]);
    assert_eq!(extracted.len(), 1);
    assert_eq!(extracted[0].title, "Chapter 1 Introduction");
    assert_eq!(extracted[0].children.len(), 1);
    assert_eq!(extracted[0].children[0].title, "1.1 Core Goals");
}

#[test]
fn detects_external_urls_toc_pagerefs_and_serializes_quadpoint_link_annots() {
    assert_eq!(
        sanitize_rfc3986_uri("https://example.com/path with spaces/<tag>"),
        "https://example.com/path%20with%20spaces/%3Ctag%3E"
    );

    let p0 = make_page(
        0,
        vec![
            DrawCmd::DrawGlyphCluster {
                font_family: String::from("Carlito"),
                size_hps: HalfPt(22),
                bold: false,
                italic: false,
                color_hex: String::from("0000FF"),
                x: Twip(1440),
                baseline_y: Twip(2600),
                text: String::from("Reference repo: https://github.com/storytold/wordcraft."),
            },
            DrawCmd::DrawGlyphCluster {
                font_family: String::from("Carlito"),
                size_hps: HalfPt(22),
                bold: false,
                italic: false,
                color_hex: String::from("000000"),
                x: Twip(1440),
                baseline_y: Twip(3200),
                text: String::from("2. Performance Evaluation ................ 2"),
            },
        ],
    );
    let p1 = make_page(1, Vec::new());

    let detected = auto_detect_links_in_pages(&[&p0, &p1]);
    assert_eq!(detected.len(), 2);
    assert_eq!(
        detected[0].target,
        PdfLinkTarget::ExternalUri(String::from("https://github.com/storytold/wordcraft"))
    );

    let mut named_link = PdfLinkAnnot {
        page_index: 0,
        rect_pt: [72.0, 600.0, 240.0, 616.0],
        quad_points: vec![[72.0, 616.0, 240.0, 616.0, 72.0, 600.0, 240.0, 600.0]],
        target: PdfLinkTarget::NamedBookmark(String::from("sec_perf")),
        highlight: LinkHighlightMode::Push,
        border_width_pt: 1.0,
        border_color_rgb: Some([0.0, 0.4, 0.9]),
        contents_tooltip: Some(String::from("Jump to Section 2")),
    };
    let named_dests = vec![(
        String::from("sec_perf"),
        PdfDestination::Fit { page_index: 1 },
    )];
    let dict = String::from_utf8(named_link.to_pdf_annot_dict(&[10, 11], &named_dests)).unwrap();
    assert!(dict.contains("/Subtype /Link"));
    assert!(dict.contains("/QuadPoints ["));
    assert!(dict.contains("/Dest [11 0 R /Fit]"));
    assert!(dict.contains("/H /P"));
    named_link.highlight = LinkHighlightMode::Outline;
    assert_eq!(named_link.highlight.pdf_name(), "/O");
}

#[test]
fn probes_raw_jpeg_dctdecode_headers_and_encodes_png_predictor_15_streams() {
    let fake_rgb_jpeg: Vec<u8> = vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0,
        0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0x2C, 0x01, 0x90, 0x03, 1, 0x22, 0, 2, 0x11, 1, 3,
        0x11, 1, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0xAA, 0xFF, 0xD9,
    ];
    let info = probe_jpeg_stream(&fake_rgb_jpeg).unwrap();
    assert_eq!(info.width, 400);
    assert_eq!(info.height, 300);
    assert_eq!(info.color_space, JpegColorSpace::DeviceRgb);
    assert!(!info.is_progressive);
    assert!(format_jpeg_xobject_dict(&info).contains("/Filter /DCTDecode"));

    let fake_cmyk_jpeg: Vec<u8> = vec![
        0xFF, 0xD8, 0xFF, 0xEE, 0x00, 0x0E, b'A', b'd', b'o', b'b', b'e', 0, 100, 0, 0, 0, 0, 2,
        0xFF, 0xC2, 0x00, 0x14, 0x08, 0x00, 0x40, 0x00, 0x80, 0x04, 1, 0x11, 0, 2, 0x11, 0, 3,
        0x11, 0, 4, 0x11, 0, 0xFF, 0xD9,
    ];
    let cmyk_info = probe_jpeg_stream(&fake_cmyk_jpeg).unwrap();
    assert_eq!(cmyk_info.width, 128);
    assert_eq!(cmyk_info.height, 64);
    assert!(cmyk_info.is_progressive);
    assert_eq!(
        cmyk_info.color_space,
        JpegColorSpace::DeviceCmyk {
            adobe_inverted: true
        }
    );
    assert!(format_jpeg_xobject_dict(&cmyk_info).contains("/Decode [1 0 1 0 1 0 1 0]"));

    let mut rgba = Vec::with_capacity(8 * 8 * 4);
    for y in 0..8u8 {
        for x in 0..8u8 {
            rgba.extend_from_slice(&[x * 20, y * 20, (x + y) * 10, if x < 4 { 128 } else { 255 }]);
        }
    }
    let img = Arc::new(DecodedImage {
        width: 8,
        height: 8,
        rgba,
    });
    let (rgb, alpha) = split_rgba_to_rgb_and_alpha(&img);
    assert_eq!(rgb.len(), 8 * 8 * 3);
    let alpha_bytes = alpha.unwrap();
    let stencil = encode_1bit_stencil_mask(&alpha_bytes, 8, 8, 200);
    assert_eq!(stencil.len(), 8);
    assert_eq!(stencil[0], 0xF0);

    let pred = encode_png_predictor_rows(&rgb, 8, 3);
    assert_eq!(pred.len(), 8 * (8 * 3 + 1));
    assert_ne!(hash_image_rgba64(&img), 0);

    let ptr_key = Arc::as_ptr(&img) as usize;
    let mut raw_map = BTreeMap::new();
    raw_map.insert(ptr_key, Arc::<[u8]>::from(fake_rgb_jpeg));

    let p = make_page(
        0,
        vec![DrawCmd::DrawImage {
            x: Twip(1440),
            y: Twip(1440),
            w: Twip(4000),
            h: Twip(3000),
            image: img,
        }],
    );
    let rep = export_pages_to_pdf_with_report(
        &[p],
        &TrueTypeFontRegistry::default(),
        &PdfExportOptions {
            raw_jpeg_streams: raw_map,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    assert_eq!(rep.jpeg_passthrough_images, 1);
    assert!(String::from_utf8_lossy(&rep.pdf_bytes).contains("/Filter /DCTDecode"));
}
