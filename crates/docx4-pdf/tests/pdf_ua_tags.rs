// SPDX-License-Identifier: MIT OR Apache-2.0
use docx4_layout::{DrawCmd, PageDisplayList, TrueTypeFontRegistry};
use docx4_pdf::colorspace_halftone::{
    format_pdfa_output_intent_dict, synthesize_minimal_srgb_icc_profile, PdfColorSpaceSpec,
};
use docx4_pdf::metadata::{
    escape_pdf_literal, PdfConformanceProfile, PdfDocumentMetadata, PdfTimestamp,
};
use docx4_pdf::shading_gstate::{
    compile_interpolation_function, compile_shading_and_pattern_dicts,
    compile_tiling_pattern_stream, GradientStopRgb, HatchTilingKind, PdfBlendMode, PdfExtGState,
    PdfGradientSpec, PdfLineCap, PdfLineJoin,
};
use docx4_pdf::tags::{
    auto_tag_pages_from_display_lists, compile_struct_tree_objects, PdfArtifactKind, PdfRole,
    PdfStructNode, PdfTableCellAttr, PdfTableScope,
};
use docx4_pdf::viewer_prefs::{
    DuplexMode, NonFullScreenPageMode, PageBoxKind, PageLayoutMode, PageMode, PdfViewerPrefs,
    PrintScalingMode, ReadingDirection,
};
use docx4_pdf::{export_pages_to_pdf_with_report, PdfExportOptions};
use docx4_units::{HalfPt, Twip};

fn empty_page(index: usize) -> PageDisplayList {
    PageDisplayList {
        page_index: index,
        width_twip: Twip(11906),
        height_twip: Twip(16838),
        commands: Vec::new(),
        placed_lines: Vec::new(),
        placed_shapes: Vec::new(),
        placed_charts: Vec::new(),
        placed_math_boxes: Vec::new(),
    }
}

#[test]
fn maps_all_word_paragraph_styles_to_iso_14289_pdf_ua_roles() {
    let cases = [
        ("Title", PdfRole::H1),
        ("Heading 1", PdfRole::H1),
        ("Heading2", PdfRole::H2),
        ("Subtitle", PdfRole::H2),
        ("heading_3", PdfRole::H3),
        ("Heading 4", PdfRole::H4),
        ("Heading 5", PdfRole::H5),
        ("Heading 6", PdfRole::H6),
        ("Heading 9", PdfRole::H6),
        ("Caption", PdfRole::Caption),
        ("Table Caption", PdfRole::Caption),
        ("Quote", PdfRole::BlockQuote),
        ("Intense Quote", PdfRole::BlockQuote),
        ("List Paragraph", PdfRole::LI),
        ("TOC 1", PdfRole::TOCI),
        ("TOC 4", PdfRole::TOCI),
        ("Index 1", PdfRole::Index),
        ("Footnote Text", PdfRole::Note),
        ("Endnote Text", PdfRole::Note),
        ("Bibliography", PdfRole::BibEntry),
        ("HTML Code", PdfRole::Code),
        ("Normal", PdfRole::P),
        ("Body Text", PdfRole::P),
    ];
    for (style_id, expected) in cases {
        assert_eq!(
            PdfRole::from_word_style_id(style_id),
            expected,
            "style {}",
            style_id
        );
        assert!(expected.pdf_name().starts_with('/'));
    }

    let all_roles = [
        PdfRole::Document,
        PdfRole::Part,
        PdfRole::Art,
        PdfRole::Sect,
        PdfRole::Div,
        PdfRole::BlockQuote,
        PdfRole::Caption,
        PdfRole::TOC,
        PdfRole::TOCI,
        PdfRole::Index,
        PdfRole::NonStruct,
        PdfRole::Private,
        PdfRole::P,
        PdfRole::H,
        PdfRole::H1,
        PdfRole::H2,
        PdfRole::H3,
        PdfRole::H4,
        PdfRole::H5,
        PdfRole::H6,
        PdfRole::L,
        PdfRole::LI,
        PdfRole::Lbl,
        PdfRole::LBody,
        PdfRole::Table,
        PdfRole::TR,
        PdfRole::TH,
        PdfRole::TD,
        PdfRole::THead,
        PdfRole::TBody,
        PdfRole::TFoot,
        PdfRole::Span,
        PdfRole::Quote,
        PdfRole::Note,
        PdfRole::Reference,
        PdfRole::BibEntry,
        PdfRole::Code,
        PdfRole::Link,
        PdfRole::Annot,
        PdfRole::Ruby,
        PdfRole::RB,
        PdfRole::RT,
        PdfRole::RP,
        PdfRole::Warichu,
        PdfRole::Figure,
        PdfRole::Formula,
        PdfRole::Form,
    ];
    assert_eq!(all_roles.len(), 47);
    for r in all_roles {
        assert!(r.pdf_name().len() >= 2);
    }
}

#[test]
fn compiles_table_colspan_rowspan_rolemap_and_parent_tree_bijection() {
    let mut doc = PdfStructNode::new(PdfRole::Document);
    let mut custom_h = PdfStructNode::new(PdfRole::H1).with_mcid(0, 0);
    custom_h.custom_type_alias = Some(String::from("ExecutiveTitle"));
    custom_h.title = Some(String::from("1. Overview"));
    custom_h.lang = Some(String::from("ko-KR"));
    doc.children.push(custom_h);

    let mut tbl = PdfStructNode::new(PdfRole::Table);
    tbl.bbox_pt = Some([72.0, 500.0, 523.0, 720.0]);
    let mut tr = PdfStructNode::new(PdfRole::TR);
    let mut th = PdfStructNode::new(PdfRole::TH).with_mcid(0, 1);
    th.table_attr = Some(PdfTableCellAttr {
        col_span: 2,
        row_span: 1,
        scope: Some(PdfTableScope::Column),
        headers: vec![String::from("hdr_metric")],
    });
    let mut td = PdfStructNode::new(PdfRole::TD).with_mcid(1, 0);
    td.table_attr = Some(PdfTableCellAttr {
        col_span: 1,
        row_span: 3,
        scope: Some(PdfTableScope::Row),
        headers: Vec::new(),
    });
    tr.children.push(th);
    tr.children.push(td);
    tbl.children.push(tr);
    doc.children.push(tbl);

    let fig = PdfStructNode::new(PdfRole::Figure)
        .with_mcid(1, 1)
        .with_alt("Architecture Diagram");
    doc.children.push(fig);
    assert_eq!(doc.total_elem_count(), 7);

    let compiled = compile_struct_tree_objects(&[doc], 20, &[4, 5]).unwrap();
    assert_eq!(compiled.struct_tree_root_id, 20);
    assert_eq!(compiled.page_struct_parents.get(&0), Some(&0));
    assert_eq!(compiled.page_struct_parents.get(&1), Some(&1));

    let joined: String = compiled
        .objects
        .iter()
        .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("/RoleMap << /ExecutiveTitle /H1 >>"));
    assert!(joined.contains("/ColSpan 2"));
    assert!(joined.contains("/RowSpan 3"));
    assert!(joined.contains("/Scope /Column"));
    assert!(joined.contains("/ParentTree 21 0 R"));
    assert!(joined.contains("/Alt <FEFF"));
}

#[test]
fn auto_tags_headers_footers_as_artifacts_and_exports_pdf_ua_xmp_metadata() {
    let mut p0 = empty_page(0);
    p0.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: String::from("Carlito"),
        size_hps: HalfPt(18),
        bold: false,
        italic: false,
        color_hex: String::from("666666"),
        x: Twip(1440),
        baseline_y: Twip(720),
        text: String::from("Running Header"),
    });
    p0.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: String::from("Carlito"),
        size_hps: HalfPt(36),
        bold: true,
        italic: false,
        color_hex: String::from("112233"),
        x: Twip(1440),
        baseline_y: Twip(2400),
        text: String::from("1. PDF/UA Heading"),
    });
    p0.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: String::from("Noto Sans CJK KR"),
        size_hps: HalfPt(22),
        bold: false,
        italic: false,
        color_hex: String::from("000000"),
        x: Twip(1440),
        baseline_y: Twip(3100),
        text: String::from("본문 단락 접근성 태그 검증"),
    });
    p0.commands.push(DrawCmd::DrawGlyphCluster {
        font_family: String::from("Carlito"),
        size_hps: HalfPt(18),
        bold: false,
        italic: false,
        color_hex: String::from("666666"),
        x: Twip(1440),
        baseline_y: Twip(16200),
        text: String::from("Page 1 of 1"),
    });

    let page_refs = [&p0];
    let (roots, bindings) = auto_tag_pages_from_display_lists(&page_refs);
    assert_eq!(roots.len(), 1);
    assert_eq!(bindings[0].len(), 4);
    assert!(PdfArtifactKind::Watermark
        .format_bdc_header()
        .contains("/Watermark"));
    assert!(PdfArtifactKind::PageNumber
        .format_bdc_header()
        .contains("/Pagination"));
    assert!(PdfArtifactKind::Background
        .format_bdc_header()
        .contains("/Background"));

    let mut meta = PdfDocumentMetadata {
        title: Some(String::from("접근성 표준 문서")),
        author: Some(String::from("docx4 Engine")),
        subject: Some(String::from("ISO 14289-1 Conformance")),
        keywords: vec![String::from("OOXML"), String::from("PDF/UA-1")],
        created: Some(PdfTimestamp {
            year: 2026,
            month: 12,
            day: 23,
            hour: 10,
            minute: 45,
            second: 12,
            tz_offset_minutes: 540,
        }),
        modified: Some(PdfTimestamp::default()),
        trapped: Some(false),
        profile: PdfConformanceProfile::PdfUa1,
        emit_xmp_stream: true,
        ..PdfDocumentMetadata::default()
    };

    let xmp = String::from_utf8(meta.build_xmp_packet_bytes(None, None)).unwrap();
    assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
    assert!(xmp.contains("2026-12-23T10:45:12+09:00"));
    meta.profile = PdfConformanceProfile::PdfA2u;
    let xmp_a2u = String::from_utf8(meta.build_xmp_packet_bytes(None, None)).unwrap();
    assert!(xmp_a2u.contains("<pdfaid:part>2</pdfaid:part>"));
    assert!(xmp_a2u.contains("<pdfaid:conformance>U</pdfaid:conformance>"));
    assert_eq!(escape_pdf_literal("a(b)c\\d"), "a\\(b\\)c\\\\d");

    let mut vprefs = PdfViewerPrefs::for_rtl_book();
    vprefs.hide_toolbar = true;
    vprefs.fit_window = true;
    vprefs.center_window = true;
    vprefs.non_full_screen_page_mode = Some(NonFullScreenPageMode::UseThumbs);
    vprefs.view_area = Some(PageBoxKind::TrimBox);
    vprefs.view_clip = Some(PageBoxKind::CropBox);
    vprefs.print_area = Some(PageBoxKind::BleedBox);
    vprefs.print_clip = Some(PageBoxKind::MediaBox);
    vprefs.print_scaling = Some(PrintScalingMode::None);
    vprefs.duplex = Some(DuplexMode::DuplexFlipShortEdge);
    vprefs.pick_tray_by_pdf_size = Some(true);
    vprefs.print_page_range = vec![(1, 1)];
    vprefs.num_copies = Some(2);
    vprefs.page_layout = Some(PageLayoutMode::TwoColumnLeft);
    vprefs.page_mode = Some(PageMode::UseOutlines);
    vprefs.direction = Some(ReadingDirection::R2L);

    let fonts = TrueTypeFontRegistry::default();
    let rep = export_pages_to_pdf_with_report(
        &[p0],
        &fonts,
        &PdfExportOptions {
            compress_streams: false,
            emit_pdf_ua_tags: true,
            metadata: meta,
            viewer_prefs: vprefs,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    assert!(rep.struct_elem_count >= 4);
    let pdf_str = String::from_utf8_lossy(&rep.pdf_bytes);
    assert!(pdf_str.contains("/StructTreeRoot"));
    assert!(pdf_str.contains("/MarkInfo << /Marked true /Suspects false >>"));
    assert!(pdf_str.contains("/Metadata"));
    assert!(pdf_str.contains("/ViewerPreferences"));
}

#[test]
fn compiles_extgstate_gradients_tiling_patterns_and_icc_spot_colorspaces() {
    for bm in PdfBlendMode::ALL {
        let mut gs = PdfExtGState::with_alpha(0.65, 0.85);
        gs.blend_mode = bm;
        gs.alpha_is_shape = true;
        gs.text_knockout = Some(true);
        gs.overprint_fill = Some(false);
        gs.overprint_stroke = Some(true);
        gs.overprint_mode = Some(1);
        gs.line_cap = Some(PdfLineCap::Round);
        gs.line_join = Some(PdfLineJoin::Bevel);
        gs.miter_limit = Some(10.0);
        gs.flatness = Some(1.5);
        let d = String::from_utf8(gs.to_pdf_dict_bytes()).unwrap();
        assert!(d.contains(bm.pdf_name()));
        assert!(d.contains("/ca 0.6500"));
        assert!(d.contains("/LC 1 /LJ 2"));
    }

    let stops = vec![
        GradientStopRgb {
            offset: 0.0,
            rgb: [0.1, 0.2, 0.6],
        },
        GradientStopRgb {
            offset: 0.5,
            rgb: [0.3, 0.7, 0.8],
        },
        GradientStopRgb {
            offset: 1.0,
            rgb: [0.9, 0.95, 1.0],
        },
    ];
    let fn_dict = String::from_utf8(compile_interpolation_function(&stops).unwrap()).unwrap();
    assert!(fn_dict.contains("/FunctionType 3"));
    assert!(fn_dict.contains("/Bounds [0.5000]"));

    let axial = PdfGradientSpec::LinearAxial {
        x0_pt: 0.0,
        y0_pt: 0.0,
        x1_pt: 400.0,
        y1_pt: 200.0,
        stops: stops.clone(),
        extend_start: true,
        extend_end: true,
    };
    let (sh_b, pat_b) = compile_shading_and_pattern_dicts(&axial, 12, 13);
    assert!(String::from_utf8(sh_b).unwrap().contains("/ShadingType 2"));
    assert!(String::from_utf8(pat_b)
        .unwrap()
        .contains("/PatternType 2 /Shading 13 0 R"));

    let radial = PdfGradientSpec::RadialConcentric {
        x0_pt: 100.0,
        y0_pt: 100.0,
        r0_pt: 5.0,
        x1_pt: 100.0,
        y1_pt: 100.0,
        r1_pt: 120.0,
        stops,
        extend_start: false,
        extend_end: true,
    };
    let (rsh_b, _) = compile_shading_and_pattern_dicts(&radial, 14, 15);
    assert!(String::from_utf8(rsh_b).unwrap().contains("/ShadingType 3"));

    for hk in [
        HatchTilingKind::HorizontalLines,
        HatchTilingKind::VerticalLines,
        HatchTilingKind::DiagonalForward,
        HatchTilingKind::DiagonalBackward,
        HatchTilingKind::CrossGrid,
        HatchTilingKind::DiagonalCross,
        HatchTilingKind::PolkaDots,
    ] {
        let tile =
            compile_tiling_pattern_stream(hk, 8.0, [0.2, 0.3, 0.4], Some([1.0, 1.0, 1.0]), 0.8);
        assert!(String::from_utf8_lossy(&tile).contains("/PatternType 1"));
    }

    let cal_rgb =
        String::from_utf8(PdfColorSpaceSpec::d65_srgb_calibrated().to_pdf_array_bytes()).unwrap();
    assert!(cal_rgb.contains("/CalRGB"));
    let lab =
        String::from_utf8(PdfColorSpaceSpec::d50_lab_standard().to_pdf_array_bytes()).unwrap();
    assert!(lab.contains("/Lab"));
    let spot = PdfColorSpaceSpec::SpotSeparation {
        spot_name: String::from("PANTONE 286 C"),
        cmyk_equivalent: [1.0, 0.66, 0.0, 0.02],
    };
    assert!(String::from_utf8(spot.to_pdf_array_bytes())
        .unwrap()
        .contains("/Separation /PANTONE_286_C"));

    let icc = synthesize_minimal_srgb_icc_profile();
    assert_eq!(&icc[36..40], b"acsp");
    let oi = String::from_utf8(format_pdfa_output_intent_dict(42, "sRGB IEC61966-2.1")).unwrap();
    assert!(oi.contains("/DestOutputProfile 42 0 R"));
}
