// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_image::budget::PixelBudget;
use docx4_image::DecodedImage;
use docx4_metafile::clip_raster::{emit_metafile_pdf_operators, render_metafile_with_budget};
use docx4_metafile::emf_builder::{
    validate_metafile_binary_strict, EmfStreamBuilder, PictV2Builder, WmfStreamBuilder,
};
use docx4_metafile::gdi_state::{
    decode_gdi_brush, decode_gdi_pen_style, GdiPlaybackContext, XForm2D,
};
use docx4_metafile::record_catalog::{emr_opcode_name, inspect_metafile_records, wmf_opcode_name};
use docx4_metafile::svg_emit::SvgEmitOptions;
use docx4_metafile::{
    decode_metafile, decode_metafile_with_limits, sniff_metafile_format, BrushSpec, ColorRgba,
    FillRule, HatchKind, LineCapStyle, LineDashStyle, LineJoinStyle, MetafileCommand,
    MetafileError, MetafileFontSpec, MetafileFormat, MetafileLimits, MetafilePicture, PathVerb,
    PenSpec, PointF, RectF,
};

fn build_emfplus_fill_rect_record(argb: u32, x: f32, y: f32, w: f32, h: f32) -> Vec<u8> {
    let mut rec = Vec::new();
    let header_type: u16 = 0x4001;
    let header_flags: u16 = 0x0001;
    rec.extend_from_slice(&header_type.to_le_bytes());
    rec.extend_from_slice(&header_flags.to_le_bytes());
    rec.extend_from_slice(&28u32.to_le_bytes());
    rec.extend_from_slice(&16u32.to_le_bytes());
    rec.extend_from_slice(&0xDBC0_1002u32.to_le_bytes());
    rec.extend_from_slice(&1u32.to_le_bytes());
    rec.extend_from_slice(&96u32.to_le_bytes());
    rec.extend_from_slice(&96u32.to_le_bytes());

    let fill_type: u16 = 0x400A;
    let fill_flags: u16 = 0x8000;
    rec.extend_from_slice(&fill_type.to_le_bytes());
    rec.extend_from_slice(&fill_flags.to_le_bytes());
    rec.extend_from_slice(&36u32.to_le_bytes());
    rec.extend_from_slice(&24u32.to_le_bytes());
    rec.extend_from_slice(&argb.to_le_bytes());
    rec.extend_from_slice(&1u32.to_le_bytes());
    for v in [x, y, w, h] {
        rec.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    rec
}

#[test]
fn emf_builder_parse_and_record_catalog_inspection() {
    let mut b = EmfStreamBuilder::new(RectF {
        left: 0.0,
        top: 0.0,
        right: 1440.0,
        bottom: 1440.0,
    });
    b.create_and_select_pen(
        1,
        0,
        20,
        ColorRgba {
            r: 220,
            g: 40,
            b: 30,
            a: 255,
        },
    )
    .create_and_select_brush(
        2,
        0,
        ColorRgba {
            r: 30,
            g: 120,
            b: 240,
            a: 255,
        },
        0,
    )
    .rectangle(RectF {
        left: 100.0,
        top: 100.0,
        right: 900.0,
        bottom: 700.0,
    })
    .ellipse(RectF {
        left: 200.0,
        top: 200.0,
        right: 800.0,
        bottom: 600.0,
    });
    let bytes = b.finish();

    assert_eq!(sniff_metafile_format(&bytes), Some(MetafileFormat::Emf));
    let val = validate_metafile_binary_strict(&bytes, &MetafileLimits::default()).unwrap();
    assert!(val.has_eof_record);
    assert!(val.record_count >= 6);

    let pic = decode_metafile(&bytes).unwrap();
    assert_eq!(pic.format, MetafileFormat::Emf);
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawRect { .. })));
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawEllipse { .. })));

    let diags = inspect_metafile_records(&bytes).unwrap();
    assert!(!diags.is_empty());
    assert_eq!(emr_opcode_name(43), "EMR_RECTANGLE");
    assert_eq!(wmf_opcode_name(0x041B), "META_RECTANGLE");
}

#[test]
fn emf_world_transform_and_save_restore_dc_state() {
    let mut b = EmfStreamBuilder::new(RectF {
        left: 0.0,
        top: 0.0,
        right: 1000.0,
        bottom: 1000.0,
    });
    b.save_dc()
        .set_world_transform(XForm2D {
            m11: 2.0,
            m12: 0.0,
            m21: 0.0,
            m22: 2.0,
            dx: 50.0,
            dy: 25.0,
        })
        .rectangle(RectF {
            left: 10.0,
            top: 10.0,
            right: 110.0,
            bottom: 110.0,
        })
        .restore_dc()
        .rectangle(RectF {
            left: 10.0,
            top: 10.0,
            right: 110.0,
            bottom: 110.0,
        });
    let bytes = b.finish();
    let pic = decode_metafile(&bytes).unwrap();
    let rects: Vec<RectF> = pic
        .commands
        .iter()
        .filter_map(|c| match c {
            MetafileCommand::DrawRect { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(rects.len(), 2);
    assert!(rects[0].width() > rects[1].width() * 1.5);
}

#[test]
fn emf_clip_rect_save_restore_and_polygon_records() {
    let mut b = EmfStreamBuilder::new(RectF {
        left: 0.0,
        top: 0.0,
        right: 1000.0,
        bottom: 1000.0,
    });
    b.save_dc()
        .intersect_clip_rect(RectF {
            left: 50.0,
            top: 50.0,
            right: 500.0,
            bottom: 500.0,
        })
        .polygon(&[
            PointF { x: 100.0, y: 100.0 },
            PointF { x: 400.0, y: 150.0 },
            PointF { x: 250.0, y: 450.0 },
        ])
        .restore_dc();
    let bytes = b.finish();
    let pic = decode_metafile(&bytes).unwrap();
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::SaveClip)));
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::IntersectClip(_))));
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawPolygon { .. })));
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::RestoreClip)));
}

#[test]
fn emfplus_dual_comment_record_parsing() {
    let plus_payload = build_emfplus_fill_rect_record(0xFF10_90F0, 10.0, 20.0, 100.0, 80.0);
    let mut b = EmfStreamBuilder::new(RectF {
        left: 0.0,
        top: 0.0,
        right: 1440.0,
        bottom: 1440.0,
    });
    b.emfplus_comment(&plus_payload);
    let bytes = b.finish();
    let pic = decode_metafile(&bytes).unwrap();
    assert!(
        pic.format == MetafileFormat::EmfPlusDual || pic.format == MetafileFormat::Emf,
        "unexpected format {:?}",
        pic.format
    );
    assert!(!pic.commands.is_empty());
}

#[test]
fn wmf_aldus_placeable_checksum_and_shapes_parsing() {
    let mut wmf = WmfStreamBuilder::new(1440, 1440, 1440);
    wmf.create_and_select_pen(
        0,
        15,
        ColorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        },
    )
    .create_and_select_brush(
        0,
        ColorRgba {
            r: 255,
            g: 128,
            b: 0,
            a: 255,
        },
        0,
    )
    .rectangle(100, 100, 900, 700)
    .ellipse(200, 200, 800, 600)
    .polygon(&[(100, 800), (500, 900), (300, 1200)]);
    let bytes = wmf.finish(true);
    assert_eq!(
        sniff_metafile_format(&bytes),
        Some(MetafileFormat::AldusPlaceableWmf)
    );

    let report = validate_metafile_binary_strict(&bytes, &MetafileLimits::default()).unwrap();
    assert_eq!(report.aldus_checksum_valid, Some(true));
    assert!(report.has_eof_record);

    let pic = decode_metafile(&bytes).unwrap();
    assert_eq!(pic.format, MetafileFormat::AldusPlaceableWmf);
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawRect { .. })));
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawEllipse { .. })));
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawPolygon { .. })));
}

#[test]
fn wmf_standard_header_without_aldus_prefix_parses() {
    let mut wmf = WmfStreamBuilder::new(800, 600, 96);
    wmf.create_and_select_brush(
        0,
        ColorRgba {
            r: 20,
            g: 200,
            b: 60,
            a: 255,
        },
        0,
    )
    .rectangle(50, 50, 400, 300);
    let bytes = wmf.finish(false);
    assert_eq!(
        sniff_metafile_format(&bytes),
        Some(MetafileFormat::StandardWmf)
    );
    let pic = decode_metafile(&bytes).unwrap();
    assert_eq!(pic.format, MetafileFormat::StandardWmf);
    assert!(!pic.commands.is_empty());
}

#[test]
fn mac_pict_v2_builder_and_parser() {
    let mut pict = PictV2Builder::new(200, 150);
    pict.set_fg_color(ColorRgba {
        r: 20,
        g: 90,
        b: 220,
        a: 255,
    })
    .paint_rect(10, 20, 100, 160)
    .frame_oval(15, 25, 95, 155);
    let bytes = pict.finish();
    assert_eq!(
        sniff_metafile_format(&bytes),
        Some(MetafileFormat::MacPictV2)
    );

    let report = validate_metafile_binary_strict(&bytes, &MetafileLimits::default()).unwrap();
    assert_eq!(report.format, MetafileFormat::MacPictV2);
    assert!(report.has_eof_record);

    let pic = decode_metafile(&bytes).unwrap();
    assert_eq!(pic.format, MetafileFormat::MacPictV2);
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawRect { .. })));
    assert!(pic
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawEllipse { .. })));
}

#[test]
fn gdi_playback_context_save_restore_xform_and_pen_brush_decoding() {
    let mut ctx = GdiPlaybackContext::new(
        RectF {
            left: 0.0,
            top: 0.0,
            right: 1000.0,
            bottom: 1000.0,
        },
        MetafileLimits::default(),
    );
    ctx.save_dc().unwrap();
    ctx.state.world_xform = XForm2D {
        m11: 0.0,
        m12: 1.0,
        m21: -1.0,
        m22: 0.0,
        dx: 100.0,
        dy: 200.0,
    };
    let (mx, my) = ctx.state.world_xform.apply(10.0, 20.0);
    assert!((mx - 80.0).abs() < 1e-3 && (my - 210.0).abs() < 1e-3);
    ctx.restore_dc(-1).unwrap();
    assert_eq!(ctx.state.world_xform, XForm2D::default());

    let (dash, cap, join) = decode_gdi_pen_style(0x0001_2201);
    assert_eq!(dash, LineDashStyle::Dash);
    assert_eq!(cap, LineCapStyle::Flat);
    assert_eq!(join, LineJoinStyle::Miter);
    assert_eq!(decode_gdi_pen_style(0x0001_1201).2, LineJoinStyle::Bevel);
    assert_eq!(decode_gdi_pen_style(0x0001_0201).2, LineJoinStyle::Round);

    let hatch_brush = decode_gdi_brush(
        2,
        ColorRgba {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        }
        .to_colorref(),
        4,
        None,
    );
    assert!(matches!(
        hatch_brush,
        BrushSpec::Hatch {
            kind: HatchKind::Cross,
            ..
        }
    ));
}

#[test]
fn emf_writer_roundtrip_preserves_shapes_paths_text_and_bitmap() {
    let bmp = DecodedImage {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ],
    };
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 1440.0,
            bottom: 1440.0,
        },
        commands: vec![
            MetafileCommand::SaveClip,
            MetafileCommand::IntersectClip(RectF {
                left: 10.0,
                top: 10.0,
                right: 1400.0,
                bottom: 1400.0,
            }),
            MetafileCommand::DrawRect {
                rect: RectF {
                    left: 100.0,
                    top: 100.0,
                    right: 500.0,
                    bottom: 400.0,
                },
                corner_rx: 20.0,
                corner_ry: 20.0,
                pen: Some(PenSpec::default()),
                brush: Some(BrushSpec::Solid(ColorRgba {
                    r: 50,
                    g: 150,
                    b: 250,
                    a: 255,
                })),
            },
            MetafileCommand::DrawPath {
                verbs: vec![
                    PathVerb::MoveTo(PointF { x: 200.0, y: 600.0 }),
                    PathVerb::CubicTo(
                        PointF { x: 300.0, y: 500.0 },
                        PointF { x: 500.0, y: 700.0 },
                        PointF { x: 600.0, y: 600.0 },
                    ),
                    PathVerb::Close,
                ],
                pen: Some(PenSpec::default()),
                brush: Some(BrushSpec::Solid(ColorRgba {
                    r: 200,
                    g: 80,
                    b: 40,
                    a: 255,
                })),
                fill_rule: FillRule::NonZeroWinding,
            },
            MetafileCommand::DrawText {
                origin: PointF { x: 100.0, y: 900.0 },
                text: "EMF Roundtrip".to_string(),
                font: MetafileFontSpec::default(),
                color: ColorRgba::BLACK,
                bg: None,
            },
            MetafileCommand::DrawBitmap {
                dest: RectF {
                    left: 700.0,
                    top: 700.0,
                    right: 900.0,
                    bottom: 900.0,
                },
                image: bmp,
            },
            MetafileCommand::RestoreClip,
        ],
        record_count: 7,
    };
    let emf_bytes = pic.to_emf_bytes();
    let decoded = decode_metafile(&emf_bytes).unwrap();
    assert!(decoded
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawRect { .. })));
    assert!(decoded
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawPath { .. })));
    assert!(decoded
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawText { text, .. } if text == "EMF Roundtrip")));
    assert!(decoded
        .commands
        .iter()
        .any(|c| matches!(c, MetafileCommand::DrawBitmap { .. })));
}

#[test]
fn svg_bridge_and_svg_emitter_roundtrip_preserves_geometry() {
    let svg_in = br##"<svg viewBox="0 0 200 100"><rect x="10" y="10" width="80" height="40" fill="#ff0000"/><ellipse cx="140" cy="50" rx="30" ry="20" fill="#00aa00"/><path d="M 10 80 L 180 80" stroke="#0000ff" stroke-width="2" fill="none"/></svg>"##;
    let pic = MetafilePicture::from_svg_bytes(svg_in).unwrap();
    assert!(pic.commands.len() >= 3);

    let emitted = pic.to_svg_string(SvgEmitOptions::default()).unwrap();
    assert!(emitted.starts_with("<svg "));
    assert!(emitted.contains("<rect "));
    assert!(emitted.contains("<ellipse "));
    assert!(emitted.contains("</svg>"));

    let reparsed = MetafilePicture::from_svg_bytes(emitted.as_bytes()).unwrap();
    assert!(reparsed.commands.len() >= 3);
}

#[test]
fn legacy_clip_raster_and_pdf_operator_emission() {
    let pic = MetafilePicture {
        format: MetafileFormat::Emf,
        bounds_twip: RectF {
            left: 0.0,
            top: 0.0,
            right: 1000.0,
            bottom: 1000.0,
        },
        commands: vec![MetafileCommand::DrawRect {
            rect: RectF {
                left: 100.0,
                top: 100.0,
                right: 900.0,
                bottom: 900.0,
            },
            corner_rx: 0.0,
            corner_ry: 0.0,
            pen: Some(PenSpec::default()),
            brush: Some(BrushSpec::Solid(ColorRgba {
                r: 20,
                g: 120,
                b: 220,
                a: 255,
            })),
        }],
        record_count: 1,
    };
    let rendered = render_metafile_with_budget(&pic, 64, 64, &PixelBudget::default()).unwrap();
    assert_eq!((rendered.width, rendered.height), (64, 64));
    let mid = (32 * 64 + 32) * 4;
    assert_eq!(rendered.rgba[mid], 20);
    assert_eq!(rendered.rgba[mid + 2], 220);

    let pdf_ops = emit_metafile_pdf_operators(
        &pic,
        RectF {
            left: 0.0,
            top: 0.0,
            right: 72.0,
            bottom: 72.0,
        },
        792.0,
    );
    assert!(pdf_ops.contains("re"));
}

#[test]
fn fail_closed_rejects_unrecognized_truncated_and_limit_exceeded_metafiles() {
    assert_eq!(
        decode_metafile(b"not a metafile"),
        Err(MetafileError::UnrecognizedFormat)
    );
    assert!(
        validate_metafile_binary_strict(b"not a metafile", &MetafileLimits::default()).is_err()
    );

    let mut b = EmfStreamBuilder::new(RectF {
        left: 0.0,
        top: 0.0,
        right: 500.0,
        bottom: 500.0,
    });
    for i in 0..20 {
        b.rectangle(RectF {
            left: (i * 10) as f32,
            top: 10.0,
            right: (i * 10 + 50) as f32,
            bottom: 60.0,
        });
    }
    let valid_emf = b.finish();
    let strict_limits = MetafileLimits {
        max_records: 5,
        ..MetafileLimits::default()
    };
    assert!(matches!(
        decode_metafile_with_limits(&valid_emf, &strict_limits),
        Err(MetafileError::RecordLimitExceeded { .. })
    ));
    assert!(matches!(
        validate_metafile_binary_strict(&valid_emf, &strict_limits),
        Err(MetafileError::RecordLimitExceeded { .. })
    ));

    let truncated = &valid_emf[..96];
    assert!(validate_metafile_binary_strict(truncated, &MetafileLimits::default()).is_err());
}

#[test]
fn fail_closed_aldus_wmf_detects_corrupted_header_checksum() {
    let mut wmf = WmfStreamBuilder::new(500, 500, 1440);
    wmf.rectangle(10, 10, 100, 100);
    let mut bytes = wmf.finish(true);
    bytes[20] ^= 0xFF;
    let report = validate_metafile_binary_strict(&bytes, &MetafileLimits::default()).unwrap();
    assert_eq!(report.aldus_checksum_valid, Some(false));
}

#[test]
fn color_rgba_colorref_and_argb_conversions() {
    let c = ColorRgba {
        r: 0x12,
        g: 0x34,
        b: 0x56,
        a: 0xFF,
    };
    assert_eq!(ColorRgba::from_colorref(c.to_colorref()), c);
    let argb = ColorRgba::from_argb(0x80AA_BBCC);
    assert_eq!(
        argb,
        ColorRgba {
            r: 0xAA,
            g: 0xBB,
            b: 0xCC,
            a: 0x80
        }
    );
}

#[test]
fn emf_zero_sized_record_is_rejected_without_infinite_loop() {
    let b = EmfStreamBuilder::new(RectF {
        left: 0.0,
        top: 0.0,
        right: 200.0,
        bottom: 200.0,
    });
    let mut bytes = b.finish();
    bytes[92..96].copy_from_slice(&0u32.to_le_bytes());
    assert!(validate_metafile_binary_strict(&bytes, &MetafileLimits::default()).is_err());
    assert!(decode_metafile(&bytes).is_err());
}
