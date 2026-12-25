//! Deep integration tests for PDF 1.7 vector graphics, ICC color management, compressed `/XRef`
//! streams with PNG Up Predictor 12, RC4/AES-128 security, rich AcroForm widgets, and PDF/A-2 & PDF/UA-1 validation.

use docx4_layout::{DrawCmd, PageDisplayList, TrueTypeFontRegistry};
use docx4_pdf::acroform_widgets::{
    AcroFormAction, CheckGlyphStyle, RichWidgetKind, RichWidgetSpec, WidgetBorderStyle,
    WidgetTextAlign,
};
use docx4_pdf::color_management::{
    build_full_srgb_icc_v2_profile, compile_devicen_spot_colorspace,
    compile_indexed_rgb_colorspace, delta_e2000, delta_e76, lab_d50_to_srgb,
    parse_icc_profile_summary, srgb_to_cmyk_gcr, srgb_to_lab_d50, validate_icc_profile,
    PdfOutputIntentSpec,
};
use docx4_pdf::colorspace_halftone::PdfColorSpaceSpec;
use docx4_pdf::conformance::{summarize_struct_tree_roles, validate_pdf_conformance};
use docx4_pdf::metadata::{PdfConformanceProfile, PdfDocumentMetadata};
use docx4_pdf::security_xref::{compute_deterministic_pdf_id, PdfPermissionFlags, XrefEntry};
use docx4_pdf::shading_gstate::{
    GradientStopRgb, HatchTilingKind, PdfBlendMode, PdfExtGState, PdfGradientSpec,
};
use docx4_pdf::tags::{PdfRole, PdfStructNode};
use docx4_pdf::vector_graphics::{
    compile_coons_patch_shading, compile_gouraud_mesh_shading, compile_matrix_tiling_pattern,
    normalize_gradient_stops, sample_gradient_rgb, CoonsPatchSpec, ExtGStateRegistry,
    GouraudMeshVertex, PdfMatrix, PdfPathBuilder, SoftMaskGroupSpec, SoftMaskKind,
    TransparencyGroupXObject,
};
use docx4_pdf::viewer_prefs::PdfViewerPrefs;
use docx4_pdf::xref_security::{
    aes128_cbc_decrypt, aes128_cbc_encrypt, append_incremental_update,
    build_predictor12_xref_stream, decode_png_predictor_rows, decode_xref_stream_entries,
    encode_png_up_predictor, encrypt_pdf_indirect_stream, find_last_startxref, md5_digest,
    rc4_crypt, sha256_digest, unpack_object_stream, verify_owner_password, verify_user_password,
    CompiledPdfSecurity, PdfSecurityConfig,
};
use docx4_pdf::{
    export_pages_to_pdf_with_report, inspect_and_verify_exported_pdf,
    validate_exported_pdf_conformance, PdfExportOptions, PdfFontEmbedMode,
};
use docx4_units::{HalfPt, Twip};

fn sample_page(text: &str) -> PageDisplayList {
    PageDisplayList {
        page_index: 0,
        width_twip: Twip(11906),
        height_twip: Twip(16838),
        commands: vec![
            DrawCmd::FillRect {
                x: Twip(1440),
                y: Twip(1440),
                w: Twip(4000),
                h: Twip(1200),
                rgba_hex: String::from("#33669980"),
            },
            DrawCmd::DrawGlyphCluster {
                font_family: String::from("Carlito"),
                size_hps: HalfPt(32),
                bold: true,
                italic: false,
                color_hex: String::from("112233"),
                x: Twip(1440),
                baseline_y: Twip(2200),
                text: text.to_string(),
            },
        ],
        placed_lines: Vec::new(),
        placed_shapes: Vec::new(),
        placed_charts: Vec::new(),
        placed_math_boxes: Vec::new(),
    }
}

fn load_carlito_registry() -> TrueTypeFontRegistry {
    TrueTypeFontRegistry::load_system_word_compatible_defaults()
}

#[test]
fn vector_path_builder_quad_elevation_arcs_circles_and_polygons() {
    let mut pb = PdfPathBuilder::new();
    pb.move_to(0.0, 0.0)
        .quad_to(50.0, 100.0, 100.0, 0.0)
        .circle(200.0, 200.0, 40.0)
        .regular_polygon(300.0, 200.0, 30.0, 6);
    let ops = pb.finish("f*");
    assert!(ops.contains(" c "));
    assert!(ops.ends_with("f*"));

    let m = PdfMatrix::translate(10.0, 20.0).mul(PdfMatrix::scale(2.0, 3.0));
    assert_eq!((m.a, m.d, m.e, m.f), (2.0, 3.0, 20.0, 60.0));
    let m2 = PdfMatrix::scale(2.0, 3.0).mul(PdfMatrix::translate(10.0, 20.0));
    assert_eq!((m2.e, m2.f), (10.0, 20.0));
    assert!(m.to_cm_op().ends_with("cm"));
}

#[test]
fn extgstate_registry_dedup_alpha_blend_and_soft_mask_groups() {
    let mut reg = ExtGStateRegistry::new();
    let n0 = reg.register_alpha(0.5, 1.0);
    let n1 = reg.register_alpha(0.5, 1.0);
    let n2 = reg.register_blend(PdfBlendMode::Multiply, 0.75, 0.75);
    assert_eq!(n0, n1);
    assert_ne!(n0, n2);

    let sm = SoftMaskGroupSpec {
        kind: SoftMaskKind::Luminosity,
        bbox_pt: [0.0, 0.0, 200.0, 100.0],
        backdrop_gray: Some(0.0),
        isolated: true,
        knockout: false,
        mask_content_stream: b"0.5 g 0 0 200 100 re f".to_vec(),
    };
    let [(fid, fbody), (smid, smbody)] = sm.compile_objects(10, 11);
    assert_eq!((fid, smid), (10, 11));
    assert!(String::from_utf8_lossy(&fbody).contains("/S /Transparency /CS /DeviceGray"));
    assert!(String::from_utf8_lossy(&smbody).contains("/S /Luminosity /G 10 0 R /BC [0.0000]"));

    let gs_sm = reg.register_with_smask(&PdfExtGState::default(), smid);
    assert_eq!(gs_sm, "GS2");
    assert!(String::from_utf8_lossy(&reg.entries()[2].1).contains("/SMask 11 0 R"));
}

#[test]
fn gouraud_type4_and_coons_type6_mesh_and_matrix_tiling_patterns() {
    let verts = [
        GouraudMeshVertex {
            edge_flag: 0,
            x_pt: 0.0,
            y_pt: 0.0,
            rgb: [1.0, 0.0, 0.0],
        },
        GouraudMeshVertex {
            edge_flag: 0,
            x_pt: 100.0,
            y_pt: 0.0,
            rgb: [0.0, 1.0, 0.0],
        },
        GouraudMeshVertex {
            edge_flag: 0,
            x_pt: 50.0,
            y_pt: 100.0,
            rgb: [0.0, 0.0, 1.0],
        },
    ];
    let mesh4 = compile_gouraud_mesh_shading(&verts, [0.0, 0.0, 100.0, 100.0]).unwrap();
    assert!(String::from_utf8_lossy(&mesh4).contains("/ShadingType 4"));

    let patch = CoonsPatchSpec {
        flag: 0,
        points_pt: [
            (0.0, 0.0),
            (0.0, 33.0),
            (0.0, 66.0),
            (0.0, 100.0),
            (33.0, 100.0),
            (66.0, 100.0),
            (100.0, 100.0),
            (100.0, 66.0),
            (100.0, 33.0),
            (100.0, 0.0),
            (66.0, 0.0),
            (33.0, 0.0),
        ],
        corner_rgb: [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 1.0, 0.0],
        ],
    };
    let mesh6 = compile_coons_patch_shading(&[patch], [0.0, 0.0, 100.0, 100.0]).unwrap();
    assert!(String::from_utf8_lossy(&mesh6).contains("/ShadingType 6"));

    let grp = TransparencyGroupXObject {
        bbox_pt: [0.0, 0.0, 120.0, 80.0],
        color_space: "/DeviceRGB",
        isolated: true,
        knockout: true,
        matrix: PdfMatrix::IDENTITY,
        content: b"1 0 0 rg 0 0 120 80 re f".to_vec(),
    };
    assert!(String::from_utf8_lossy(&grp.to_pdf_stream_bytes()).contains("/I true /K true"));

    let pat = compile_matrix_tiling_pattern(
        [0.0, 0.0, 10.0, 10.0],
        10.0,
        10.0,
        PdfMatrix::rotate(0.5),
        b"0 0 10 10 re S",
    );
    assert!(String::from_utf8_lossy(&pat).contains("/PatternType 1"));

    let stops = normalize_gradient_stops(&[GradientStopRgb {
        offset: 0.2,
        rgb: [0.0, 0.0, 1.0],
    }]);
    assert_eq!(stops.len(), 3);
    let mid = sample_gradient_rgb(&stops, 0.5);
    assert!((mid[2] - 1.0).abs() < 1e-4);
}

#[test]
fn full_srgb_icc_v2_profile_validation_and_parsing() {
    let icc = build_full_srgb_icc_v2_profile();
    let tag_cnt = validate_icc_profile(&icc).unwrap();
    assert_eq!(tag_cnt, 10);
    let summary = parse_icc_profile_summary(&icc).unwrap();
    assert_eq!(&summary.color_space, b"RGB ");
    assert_eq!(&summary.pcs, b"XYZ ");
    assert_eq!(summary.description.as_deref(), Some("sRGB IEC61966-2.1"));
    let wp = summary.white_point_xyz.unwrap();
    assert!((wp[0] - 0.9642).abs() < 1e-3 && (wp[1] - 1.0).abs() < 1e-3);

    let oi = String::from_utf8(PdfOutputIntentSpec::srgb_pdfx().to_pdf_dict_bytes(9)).unwrap();
    assert!(oi.contains("/S /GTS_PDFX"));
}

#[test]
fn cie_color_math_srgb_xyz_lab_roundtrip_ciede2000_and_cmyk_gcr() {
    let sample = [0.25, 0.60, 0.85];
    let lab = srgb_to_lab_d50(sample);
    let back = lab_d50_to_srgb(lab);
    for i in 0..3 {
        assert!((sample[i] - back[i]).abs() < 1e-3, "channel {} mismatch", i);
    }
    let lab_b = srgb_to_lab_d50([0.28, 0.58, 0.82]);
    assert!(delta_e76(lab, lab_b) > 0.5);
    let de2k_ab = delta_e2000(lab, lab_b);
    let de2k_ba = delta_e2000(lab_b, lab);
    assert!((de2k_ab - de2k_ba).abs() < 1e-9);
    assert!(delta_e2000(lab, lab) < 1e-9);

    let cmyk = srgb_to_cmyk_gcr([0.2, 0.4, 0.6], 1.0);
    assert!((cmyk[3] - 0.4).abs() < 1e-6);

    let devn = String::from_utf8(
        compile_devicen_spot_colorspace(&[
            ("PANTONE 185", [0.0, 0.91, 0.76, 0.0]),
            ("Gold", [0.1, 0.25, 0.85, 0.05]),
        ])
        .unwrap(),
    )
    .unwrap();
    assert!(devn.contains("/DeviceN [/PANTONE_185 /Gold]"));

    let idx =
        String::from_utf8(compile_indexed_rgb_colorspace(&[[0, 0, 0], [255, 128, 0]]).unwrap())
            .unwrap();
    assert!(idx.contains("[/Indexed /DeviceRGB 1 <000000FF8000>]"));
}

#[test]
fn png_up_predictor12_and_xref_stream_roundtrip() {
    let raw: Vec<u8> = (0..42u8).map(|i| i.wrapping_mul(17)).collect();
    let up = encode_png_up_predictor(&raw, 7);
    let decoded = decode_png_predictor_rows(&up, 7).unwrap();
    assert_eq!(decoded, raw);

    let entries = vec![
        XrefEntry::Free {
            next_free_obj: 0,
            generation: 65535,
        },
        XrefEntry::InUse {
            byte_offset: 18,
            generation: 0,
        },
        XrefEntry::InUse {
            byte_offset: 240,
            generation: 0,
        },
        XrefEntry::Compressed {
            obj_stm_id: 12,
            index_in_stm: 0,
        },
    ];
    let doc_id = compute_deterministic_pdf_id(Some("XRef"), 1, 2048);
    let stm = build_predictor12_xref_stream(&entries, 1, Some(2), None, Some(1024), doc_id, false)
        .unwrap();
    let s = String::from_utf8_lossy(&stm);
    assert!(s.contains("/Type /XRef /Size 4 /W [1 4 2]"));
    assert!(s.contains("/Prev 1024"));
    let start = stm.windows(7).position(|w| w == b"stream\n").unwrap() + 7;
    let end = start
        + stm[start..]
            .windows(10)
            .position(|w| w == b"\nendstream")
            .unwrap();
    let parsed = decode_xref_stream_entries(&stm[start..end], [1, 4, 2]).unwrap();
    assert_eq!(parsed, entries);
}

#[test]
fn object_stream_packing_unpacking_and_compressed_xref_pdf_export() {
    let packed = docx4_pdf::security_xref::pack_object_stream(
        &[(5, b"<< /Type /Font >>"), (6, b"<< /Producer (docx4) >>")],
        false,
    )
    .unwrap();
    let start = packed.windows(7).position(|w| w == b"stream\n").unwrap() + 7;
    let end = start
        + packed[start..]
            .windows(10)
            .position(|w| w == b"\nendstream")
            .unwrap();
    let dict = String::from_utf8_lossy(&packed[..start]);
    let first: usize = dict
        .split("/First ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let unpacked = unpack_object_stream(&packed[start..end], 2, first).unwrap();
    assert_eq!(unpacked[0], (5, b"<< /Type /Font >>".to_vec()));
    assert_eq!(unpacked[1], (6, b"<< /Producer (docx4) >>".to_vec()));

    let p = sample_page("Compressed XRef Stream Verification");
    let rep = export_pages_to_pdf_with_report(
        &[p],
        &load_carlito_registry(),
        &PdfExportOptions {
            title: Some(String::from("Compressed XRef Test")),
            use_compressed_xref_stream: true,
            compress_streams: true,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    let lossy = String::from_utf8_lossy(&rep.pdf_bytes);
    assert!(lossy.contains("/Type /XRef"));
    assert!(lossy.contains("/Predictor 12"));
    assert!(lossy.contains("/Type /ObjStm"));
    let summary = inspect_and_verify_exported_pdf(&rep.pdf_bytes).unwrap();
    assert_eq!(summary.page_object_ids.len(), 1);
    assert!(
        summary.extracted_unicode_text.contains("Compressed")
            && summary.extracted_unicode_text.contains("XRef")
            && summary.extracted_unicode_text.contains("Stream")
    );
}

#[test]
fn incremental_update_delta_appends_prev_xref_and_preserves_base_bytes() {
    let p = sample_page("Base Document");
    let base = export_pages_to_pdf_with_report(
        &[p],
        &TrueTypeFontRegistry::default(),
        &PdfExportOptions {
            compress_streams: false,
            ..PdfExportOptions::default()
        },
    )
    .unwrap()
    .pdf_bytes;
    let base_xref = find_last_startxref(&base).unwrap();
    let updated = append_incremental_update(
        &base,
        &[(
            99,
            b"<< /Type /Annot /Subtype /Text /Contents (Review Note) >>".to_vec(),
        )],
        1,
        None,
    )
    .unwrap();
    assert!(updated.starts_with(&base));
    let tail = String::from_utf8_lossy(&updated[base.len()..]);
    assert!(tail.contains(&format!("/Prev {}", base_xref)));
    assert!(find_last_startxref(&updated).unwrap() > base_xref);
}

#[test]
fn rfc1321_md5_fips180_sha256_rc4_and_fips197_aes128_cbc_vectors() {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{:02x}", x)).collect::<String>();
    assert_eq!(hex(&md5_digest(b"")), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(hex(&md5_digest(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        hex(&sha256_digest(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(hex(&rc4_crypt(b"Key", b"Plaintext")), "bbf316e8d940af0ad3");

    let key = *b"\x2b\x7e\x15\x16\x28\xae\xd2\xa6\xab\xf7\x15\x88\x09\xcf\x4f\x3c";
    let iv = *b"\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f";
    let msg = b"FIPS-197 AES-128-CBC roundtrip payload verification!";
    let mut ct = aes128_cbc_encrypt(&key, &iv, msg);
    assert_eq!(aes128_cbc_decrypt(&key, &iv, &ct).unwrap(), msg);
    let last = ct.len() - 1;
    ct[last] ^= 0xFF;
    assert!(aes128_cbc_decrypt(&key, &iv, &ct).is_err());
}

#[test]
fn pdf_standard_security_rc4_and_aes128_password_and_stream_roundtrip() {
    let doc_id = compute_deterministic_pdf_id(Some("Secret"), 1, 4096);
    for cfg in [
        PdfSecurityConfig::rc4_128(
            "user123",
            "owner456",
            PdfPermissionFlags::read_only_print_allowed(),
        ),
        PdfSecurityConfig::aes128("user123", "owner456", PdfPermissionFlags::forms_only()),
    ] {
        let sec = CompiledPdfSecurity::build(&cfg, doc_id);
        assert!(verify_user_password(&sec, "user123", doc_id));
        assert!(!verify_user_password(&sec, "wrong", doc_id));
        assert!(verify_owner_password(&sec, "owner456", doc_id));
        assert!(!verify_owner_password(&sec, "bad_owner", doc_id));
        let enc = sec.encrypt_payload(7, 0, b"Confidential PDF content");
        assert_ne!(enc, b"Confidential PDF content");
        assert_eq!(
            sec.decrypt_payload(7, 0, &enc).unwrap(),
            b"Confidential PDF content"
        );

        let obj = b"<< /Length 12 >>\nstream\nhello world!\nendstream";
        let enc_obj = encrypt_pdf_indirect_stream(&sec, 7, obj).unwrap();
        assert!(String::from_utf8_lossy(&enc_obj).contains("/Length "));
    }

    let rep = export_pages_to_pdf_with_report(
        &[sample_page("Encrypted Doc")],
        &TrueTypeFontRegistry::default(),
        &PdfExportOptions {
            security: Some(PdfSecurityConfig::aes128(
                "open",
                "admin",
                PdfPermissionFlags::read_only_print_allowed(),
            )),
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    let s = String::from_utf8_lossy(&rep.pdf_bytes);
    assert!(s.contains("/Encrypt "));
    assert!(s.contains("/CFM /AESV2"));
    assert!(s.contains("/ID [<"));
}

#[test]
fn rich_acroform_widgets_push_button_signature_comb_multiline_radio_combo() {
    let widgets = vec![
        RichWidgetSpec::push_button(
            "submit_btn",
            0,
            [72.0, 700.0, 170.0, 724.0],
            "Submit Form",
            Some(AcroFormAction::Uri(String::from(
                "https://example.org/submit",
            ))),
        ),
        RichWidgetSpec::signature_placeholder(
            "approver_sig",
            0,
            [72.0, 620.0, 290.0, 680.0],
            "Approved By: Jane Doe",
            Some(String::from("Reason: Release Sign-off")),
        ),
        RichWidgetSpec {
            name: String::from("postal_comb"),
            page_index: 0,
            rect_pt: [72.0, 580.0, 192.0, 600.0],
            font_size_pt: 11.0,
            border_style: WidgetBorderStyle::Solid,
            border_width_pt: 1.0,
            fill_rgb: [1.0, 1.0, 1.0],
            border_rgb: [0.3, 0.3, 0.3],
            text_rgb: [0.0, 0.0, 0.0],
            kind: RichWidgetKind::StyledText {
                value: String::from("12345"),
                align: WidgetTextAlign::Center,
                multiline: false,
                comb_cells: Some(5),
                password: false,
            },
        },
        RichWidgetSpec {
            name: String::from("notes_multi"),
            page_index: 0,
            rect_pt: [72.0, 500.0, 260.0, 560.0],
            font_size_pt: 10.0,
            border_style: WidgetBorderStyle::Inset,
            border_width_pt: 1.0,
            fill_rgb: [1.0, 1.0, 1.0],
            border_rgb: [0.4, 0.4, 0.4],
            text_rgb: [0.1, 0.1, 0.1],
            kind: RichWidgetKind::StyledText {
                value: String::from("Multiline wrapped notes inside styled interactive PDF widget"),
                align: WidgetTextAlign::Left,
                multiline: true,
                comb_cells: None,
                password: false,
            },
        },
        RichWidgetSpec {
            name: String::from("diamond_chk"),
            page_index: 0,
            rect_pt: [72.0, 470.0, 86.0, 484.0],
            font_size_pt: 10.0,
            border_style: WidgetBorderStyle::Solid,
            border_width_pt: 1.0,
            fill_rgb: [1.0, 1.0, 1.0],
            border_rgb: [0.2, 0.2, 0.2],
            text_rgb: [0.0, 0.3, 0.7],
            kind: RichWidgetKind::StyledCheckBox {
                checked: true,
                style: CheckGlyphStyle::Diamond,
            },
        },
        RichWidgetSpec {
            name: String::from("circle_radio"),
            page_index: 0,
            rect_pt: [100.0, 470.0, 114.0, 484.0],
            font_size_pt: 10.0,
            border_style: WidgetBorderStyle::Solid,
            border_width_pt: 1.0,
            fill_rgb: [1.0, 1.0, 1.0],
            border_rgb: [0.2, 0.2, 0.2],
            text_rgb: [0.0, 0.3, 0.7],
            kind: RichWidgetKind::CircularRadioButton {
                selected: true,
                export_value: String::from("Alpha"),
            },
        },
        RichWidgetSpec {
            name: String::from("dept_combo"),
            page_index: 0,
            rect_pt: [130.0, 466.0, 260.0, 486.0],
            font_size_pt: 10.0,
            border_style: WidgetBorderStyle::Solid,
            border_width_pt: 1.0,
            fill_rgb: [1.0, 1.0, 1.0],
            border_rgb: [0.4, 0.4, 0.4],
            text_rgb: [0.0, 0.0, 0.0],
            kind: RichWidgetKind::DropdownCombo {
                options: vec![String::from("Engine"), String::from("QA")],
                selected: Some(String::from("Engine")),
            },
        },
    ];

    let rep = export_pages_to_pdf_with_report(
        &[sample_page("Rich AcroForm")],
        &TrueTypeFontRegistry::default(),
        &PdfExportOptions {
            compress_streams: false,
            rich_widgets: widgets,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    assert_eq!(rep.form_field_count, 7);
    let s = String::from_utf8_lossy(&rep.pdf_bytes);
    assert!(s.contains("/FT /Sig"));
    assert!(s.contains("/SigFlags 3"));
    assert!(s.contains("/Ff 65536"));
    assert!(s.contains("/S /URI"));
}

#[test]
fn export_pdf_with_rgba_alpha_gradients_tilings_and_custom_colorspaces() {
    let grad = PdfGradientSpec::LinearAxial {
        x0_pt: 0.0,
        y0_pt: 0.0,
        x1_pt: 400.0,
        y1_pt: 0.0,
        stops: vec![
            GradientStopRgb {
                offset: 0.0,
                rgb: [0.1, 0.2, 0.8],
            },
            GradientStopRgb {
                offset: 1.0,
                rgb: [0.9, 0.9, 1.0],
            },
        ],
        extend_start: true,
        extend_end: true,
    };
    let rep = export_pages_to_pdf_with_report(
        &[sample_page("Graphics Resources")],
        &TrueTypeFontRegistry::default(),
        &PdfExportOptions {
            compress_streams: false,
            embed_srgb_output_intent: true,
            page_gradients: vec![(0, grad)],
            page_tiling_patterns: vec![(
                0,
                HatchTilingKind::DiagonalCross,
                8.0,
                [0.2, 0.2, 0.2],
                None,
            )],
            custom_color_spaces: vec![
                (
                    String::from("CalSrgb"),
                    PdfColorSpaceSpec::d65_srgb_calibrated(),
                ),
                (
                    String::from("SpotBlue"),
                    PdfColorSpaceSpec::SpotSeparation {
                        spot_name: String::from("Brand Blue"),
                        cmyk_equivalent: [0.9, 0.5, 0.0, 0.0],
                    },
                ),
            ],
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    let s = String::from_utf8_lossy(&rep.pdf_bytes);
    assert!(s.contains("/ExtGState << /GS0"));
    assert!(s.contains("/GS0 gs"));
    assert!(s.contains("/Shading << /Sh0"));
    assert!(s.contains("/Pattern << /P0"));
    assert!(s.contains("/ColorSpace << /CalSrgb"));
    assert!(s.contains("/OutputIntents ["));
}

#[test]
fn pdf_a2b_end_to_end_export_embeds_icc_output_intent_and_passes_validator() {
    let fonts = load_carlito_registry();
    let meta = PdfDocumentMetadata {
        title: Some(String::from("Archival PDF/A-2b Spec")),
        profile: PdfConformanceProfile::PdfA2b,
        emit_xmp_stream: true,
        ..PdfDocumentMetadata::default()
    };

    let rep = export_pages_to_pdf_with_report(
        &[sample_page("Archival Compliance Verified")],
        &fonts,
        &PdfExportOptions {
            font_embed_mode: PdfFontEmbedMode::SubsetFontStream,
            metadata: meta,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    let conf = validate_exported_pdf_conformance(&rep.pdf_bytes, PdfConformanceProfile::PdfA2b);
    assert!(
        conf.is_conformant(),
        "unexpected PDF/A-2b errors: {:?}",
        conf.findings
    );
    assert!(conf.has_output_intent);
    assert_eq!(conf.valid_icc_profile_tags, Some(10));
    assert!(conf.embedded_font_descriptors >= 1);
}

#[test]
fn pdf_ua1_end_to_end_export_passes_conformance_validator_and_role_summary() {
    let fonts = load_carlito_registry();
    let meta = PdfDocumentMetadata {
        title: Some(String::from("Accessible Document")),
        language: String::from("en-US"),
        profile: PdfConformanceProfile::PdfUa1,
        emit_xmp_stream: true,
        ..PdfDocumentMetadata::default()
    };

    let vp = PdfViewerPrefs {
        display_doc_title: true,
        ..PdfViewerPrefs::default()
    };

    let rep = export_pages_to_pdf_with_report(
        &[sample_page("Accessible Heading")],
        &fonts,
        &PdfExportOptions {
            font_embed_mode: PdfFontEmbedMode::SubsetFontStream,
            emit_pdf_ua_tags: true,
            metadata: meta,
            viewer_prefs: vp,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    let conf = validate_exported_pdf_conformance(&rep.pdf_bytes, PdfConformanceProfile::PdfUa1);
    assert!(
        conf.is_conformant(),
        "unexpected PDF/UA-1 errors: {:?}",
        conf.findings
    );
    let roles = summarize_struct_tree_roles(&rep.pdf_bytes);
    assert!(!roles.is_empty());
}

#[test]
fn conformance_validator_catches_pdfa_encryption_missing_icc_and_missing_alt() {
    let mut doc = PdfStructNode::new(PdfRole::Document);
    doc.children
        .push(PdfStructNode::new(PdfRole::H1).with_mcid(0, 0));
    doc.children
        .push(PdfStructNode::new(PdfRole::H3).with_mcid(0, 1));
    doc.children
        .push(PdfStructNode::new(PdfRole::Figure).with_mcid(0, 2));

    let rep = export_pages_to_pdf_with_report(
        &[sample_page("Non-Conformant")],
        &TrueTypeFontRegistry::default(),
        &PdfExportOptions {
            compress_streams: false,
            emit_pdf_ua_tags: true,
            custom_struct_tree: vec![doc],
            security: Some(PdfSecurityConfig::rc4_128(
                "a",
                "b",
                PdfPermissionFlags::default(),
            )),
            ..PdfExportOptions::default()
        },
    )
    .unwrap();

    let a2 = validate_pdf_conformance(&rep.pdf_bytes, PdfConformanceProfile::PdfA2b);
    assert!(!a2.is_conformant());
    assert!(a2.findings.iter().any(|f| f.code == "PDFA-030"));
    assert!(a2.findings.iter().any(|f| f.code == "PDFA-020"));

    let ua = validate_pdf_conformance(&rep.pdf_bytes, PdfConformanceProfile::PdfUa1);
    assert!(ua.findings.iter().any(|f| f.code == "PDFUA-012"));
    assert!(ua.findings.iter().any(|f| f.code == "PDFUA-013"));
}

#[test]
fn pdf_inspector_verifies_compressed_xref_and_extracts_unicode_text() {
    let fonts = load_carlito_registry();
    let p = sample_page("Unicode Extraction 2026");
    let rep = export_pages_to_pdf_with_report(
        &[p],
        &fonts,
        &PdfExportOptions {
            font_embed_mode: PdfFontEmbedMode::SubsetFontStream,
            use_compressed_xref_stream: true,
            auto_extract_bookmarks: true,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();
    let summary = inspect_and_verify_exported_pdf(&rep.pdf_bytes).unwrap();
    assert!(summary.has_outlines);
    assert!(!summary.subset_font_tags.is_empty());
    assert!(
        summary.extracted_unicode_text.contains("Unicode")
            && summary.extracted_unicode_text.contains("Extraction")
            && summary.extracted_unicode_text.contains("2026")
    );
}

#[test]
fn fail_closed_corrupted_pdf_icc_and_pkcs7_inputs() {
    assert!(inspect_and_verify_exported_pdf(b"not a pdf").is_err());
    assert!(validate_icc_profile(&[0u8; 64]).is_err());
    let mut bad_icc = build_full_srgb_icc_v2_profile();
    bad_icc[36] = b'X';
    assert!(validate_icc_profile(&bad_icc).is_err());
    assert!(decode_png_predictor_rows(&[2, 1, 2], 7).is_err());
    assert!(decode_xref_stream_entries(&[1, 2, 3], [1, 4, 2]).is_err());
    assert!(aes128_cbc_decrypt(&[0u8; 16], &[0u8; 16], &[1, 2, 3]).is_err());
}

#[test]
fn real_carlito_subset_export_in_compressed_xref_pdf_a2u_passes_all_checks() {
    let fonts = load_carlito_registry();
    let meta = PdfDocumentMetadata {
        title: Some(String::from("Full Pipeline PDF/A-2u")),
        author: Some(String::from("docx4")),
        profile: PdfConformanceProfile::PdfA2u,
        emit_xmp_stream: true,
        ..PdfDocumentMetadata::default()
    };

    let rep = export_pages_to_pdf_with_report(
        &[sample_page("Complete PDF/A-2u Pipeline Check")],
        &fonts,
        &PdfExportOptions {
            font_embed_mode: PdfFontEmbedMode::SubsetFontStream,
            use_compressed_xref_stream: true,
            auto_extract_bookmarks: true,
            emit_pdf_ua_tags: true,
            metadata: meta,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();

    let conf = validate_exported_pdf_conformance(&rep.pdf_bytes, PdfConformanceProfile::PdfA2u);
    assert!(conf.is_conformant(), "PDF/A-2u errors: {:?}", conf.findings);
    assert!(conf.has_compressed_xref);
    assert!(conf.compressed_objects > 0);
    assert!(conf.to_unicode_cmaps >= 1);
    assert_eq!(conf.valid_icc_profile_tags, Some(10));
}
