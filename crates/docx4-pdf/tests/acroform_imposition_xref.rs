// SPDX-License-Identifier: MIT OR Apache-2.0
use docx4_layout::{DrawCmd, PageDisplayList, TrueTypeFontRegistry};
use docx4_pdf::form_acroform::{PdfFormField, PdfFormFieldKind};
use docx4_pdf::imposition::{
    compute_saddle_stitch_signature, format_prepress_page_boxes, impose_display_lists,
    ImpositionLayout, ImpositionSpec, PrepressBoxesPt,
};
use docx4_pdf::security_xref::{
    build_compressed_xref_stream, compute_deterministic_pdf_id, pack_object_stream,
    PdfPermissionFlags, XrefEntry,
};
use docx4_pdf::{export_pages_to_pdf_with_report, PdfExportOptions};
use docx4_units::{HalfPt, Twip};

fn numbered_page(idx: usize) -> PageDisplayList {
    PageDisplayList {
        page_index: idx,
        width_twip: Twip(11906),
        height_twip: Twip(16838),
        commands: vec![DrawCmd::DrawGlyphCluster {
            font_family: String::from("Carlito"),
            size_hps: HalfPt(24),
            bold: false,
            italic: false,
            color_hex: String::from("000000"),
            x: Twip(1440),
            baseline_y: Twip(2000),
            text: format!("Page {}", idx + 1),
        }],
        placed_lines: Vec::new(),
        placed_shapes: Vec::new(),
        placed_charts: Vec::new(),
        placed_math_boxes: Vec::new(),
    }
}

#[test]
fn computes_saddle_stitch_booklet_signatures_and_imposes_multi_up_sheets_with_prepress_marks() {
    let sig8 = compute_saddle_stitch_signature(8, 0.5);
    assert_eq!(sig8.len(), 4);
    assert_eq!((sig8[0].left_page, sig8[0].right_page), (Some(7), Some(0)));
    assert_eq!((sig8[1].left_page, sig8[1].right_page), (Some(1), Some(6)));
    assert_eq!((sig8[2].left_page, sig8[2].right_page), (Some(5), Some(2)));
    assert_eq!((sig8[3].left_page, sig8[3].right_page), (Some(3), Some(4)));
    assert!((sig8[2].inward_creep_pt - 0.5).abs() < 1e-6);

    let sig5 = compute_saddle_stitch_signature(5, 0.25);
    assert_eq!(sig5.len(), 4);
    assert_eq!((sig5[0].left_page, sig5[0].right_page), (None, Some(0)));
    assert_eq!((sig5[1].left_page, sig5[1].right_page), (Some(1), None));
    assert_eq!((sig5[3].left_page, sig5[3].right_page), (Some(3), Some(4)));

    let pages: Vec<PageDisplayList> = (0..8).map(numbered_page).collect();
    let refs: Vec<&PageDisplayList> = pages.iter().collect();

    let spec_4up = ImpositionSpec {
        layout: ImpositionLayout::FourUpGrid,
        gutter_pt: 12.0,
        booklet_creep_per_sheet_pt: 0.0,
        prepress: PrepressBoxesPt {
            bleed_pt: 9.0,
            slug_pt: 18.0,
            draw_crop_marks: true,
            draw_registration_marks: true,
            draw_color_bars: true,
        },
    };
    let sheets_4up = impose_display_lists(&refs, &spec_4up);
    assert_eq!(sheets_4up.len(), 2);
    assert!(sheets_4up[0].commands.len() > 20);

    let boxes_str = format_prepress_page_boxes(1200.0, 1700.0, &spec_4up.prepress);
    assert!(boxes_str.contains("/BleedBox"));
    assert!(boxes_str.contains("/TrimBox"));

    let sheets_8up = impose_display_lists(
        &refs,
        &ImpositionSpec {
            layout: ImpositionLayout::EightUpGrid,
            ..ImpositionSpec::default()
        },
    );
    assert_eq!(sheets_8up.len(), 1);
}

#[test]
fn exports_interactive_acroform_text_checkbox_radio_combo_and_listbox_widgets() {
    let p0 = numbered_page(0);
    let mut txt = PdfFormField::text_box(
        "applicant_name",
        0,
        [72.0, 700.0, 280.0, 722.0],
        "Hong Gildong",
    );
    txt.required = true;
    txt.tooltip = Some(String::from("Enter full legal name"));
    if let PdfFormFieldKind::TextInput {
        ref mut max_len,
        ref mut comb,
        ..
    } = txt.kind
    {
        *max_len = Some(20);
        *comb = true;
    }

    let chk = PdfFormField::check_box("agree_terms", 0, [72.0, 660.0, 86.0, 674.0], true);
    let combo = PdfFormField::combo_box(
        "department",
        0,
        [72.0, 620.0, 240.0, 640.0],
        vec![
            String::from("Core Engine"),
            String::from("Typesetting"),
            String::from("Compiler"),
        ],
        Some(String::from("Core Engine")),
    );
    let radio = PdfFormField {
        name: String::from("tier"),
        tooltip: None,
        page_index: 0,
        rect_pt: [72.0, 580.0, 200.0, 600.0],
        font_size_pt: 11.0,
        text_color_rgb: [0.1, 0.2, 0.5],
        border_color_rgb: Some([0.3, 0.3, 0.3]),
        fill_color_rgb: Some([1.0, 1.0, 1.0]),
        required: false,
        kind: PdfFormFieldKind::RadioGroup {
            selected_index: Some(1),
            options: vec![
                (String::from("Standard"), [72.0, 580.0, 86.0, 594.0]),
                (String::from("Enterprise"), [120.0, 580.0, 134.0, 594.0]),
            ],
            read_only: false,
        },
    };
    let listbox = PdfFormField {
        name: String::from("formats"),
        tooltip: None,
        page_index: 0,
        rect_pt: [72.0, 500.0, 240.0, 560.0],
        font_size_pt: 10.0,
        text_color_rgb: [0.0, 0.0, 0.0],
        border_color_rgb: Some([0.4, 0.4, 0.4]),
        fill_color_rgb: Some([1.0, 1.0, 1.0]),
        required: false,
        kind: PdfFormFieldKind::ListBox {
            options: vec![
                String::from("DOCX"),
                String::from("PDF"),
                String::from("ODT"),
            ],
            selected_indices: vec![0, 1],
            multi_select: true,
            read_only: false,
        },
    };

    let rep = export_pages_to_pdf_with_report(
        &[p0],
        &TrueTypeFontRegistry::default(),
        &PdfExportOptions {
            compress_streams: false,
            form_fields: vec![txt, chk, combo, radio, listbox],
            ..PdfExportOptions::default()
        },
    )
    .unwrap();

    assert_eq!(rep.form_field_count, 5);
    let pdf_str = String::from_utf8_lossy(&rep.pdf_bytes);
    assert!(pdf_str.contains("/AcroForm"));
    assert!(pdf_str.contains("/NeedAppearances false"));
    assert!(pdf_str.contains("/FT /Tx"));
    assert!(pdf_str.contains("/FT /Btn"));
    assert!(pdf_str.contains("/FT /Ch"));
}

#[test]
fn packs_compressed_xref_streams_object_streams_and_permission_bitmasks() {
    let ro = PdfPermissionFlags::read_only_print_allowed();
    let p_int = ro.to_pdf_p_integer();
    let decoded = PdfPermissionFlags::from_pdf_p_integer(p_int);
    assert_eq!(decoded, ro);

    let fo = PdfPermissionFlags::forms_only();
    assert_eq!(
        PdfPermissionFlags::from_pdf_p_integer(fo.to_pdf_p_integer()),
        fo
    );

    let obj_stm = pack_object_stream(
        &[
            (10, b"<< /Type /Catalog /Pages 2 0 R >>"),
            (11, b"<< /Producer (docx4) >>"),
        ],
        false,
    )
    .unwrap();
    let s = String::from_utf8_lossy(&obj_stm);
    assert!(s.contains("/Type /ObjStm /N 2"));

    let doc_id = compute_deterministic_pdf_id(Some("Spec"), 4, 8192);
    assert_eq!(doc_id, compute_deterministic_pdf_id(Some("Spec"), 4, 8192));

    let entries = vec![
        XrefEntry::Free {
            next_free_obj: 0,
            generation: 65535,
        },
        XrefEntry::InUse {
            byte_offset: 18,
            generation: 0,
        },
        XrefEntry::Compressed {
            obj_stm_id: 9,
            index_in_stm: 0,
        },
    ];
    let xref = build_compressed_xref_stream(&entries, 1, Some(2), doc_id, false).unwrap();
    let xs = String::from_utf8_lossy(&xref);
    assert!(xs.contains("/Type /XRef /Size 3 /W [1 4 2]"));
}
