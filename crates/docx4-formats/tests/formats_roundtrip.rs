// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_formats::{
    convert_document_bytes, decode_plain_text_bytes, docx_bytes_to_ir, export_docx_to_txt_bytes,
    import_to_docx_bytes, parse_delimited_sheet, parse_markdown_with_source_lines, read_ods_sheets,
    read_xlsx_sheets, sniff_document_format, sniff_text_encoding, write_ods_single_sheet,
    write_xlsx_single_sheet, DocumentFormat, IrBlock, TabularSheet, TextEncoding,
};

const SAMPLE_MD: &str = "---\ntitle: Parity Spec\nauthor: Docx4 Engine\n---\n\n# Architecture Overview\n\nParagraph with **bold**, *italic*, `inline_code`, and a [link](https://example.org)[^1].\n\n- First bullet item\n- Second bullet item\n\n| Metric | Value |\n| --- | --- |\n| Speed | 0.20ms |\n| Parity | 100% |\n\n$$\nx^2 + y^2 = z^2\n$$\n\n[^1]: Grounded footnote text.\n";

#[test]
fn markdown_source_lines_and_docx_roundtrip() {
    let ir = parse_markdown_with_source_lines(SAMPLE_MD);
    assert_eq!(ir.title.as_deref(), Some("Parity Spec"));
    assert_eq!(ir.author.as_deref(), Some("Docx4 Engine"));
    assert!(ir.blocks.len() >= 5);
    match &ir.blocks[0] {
        IrBlock::Paragraph {
            heading_level,
            source_lines,
            ..
        } => {
            assert_eq!(*heading_level, Some(1));
            assert_eq!(*source_lines, Some((6, 6)));
        }
        other => panic!("expected heading paragraph, got {:?}", other),
    }

    let docx = import_to_docx_bytes(SAMPLE_MD.as_bytes(), Some(DocumentFormat::Markdown), None)
        .expect("md -> docx");
    let back_md = convert_document_bytes(
        &docx,
        Some(DocumentFormat::Docx),
        DocumentFormat::Markdown,
        None,
        None,
    )
    .expect("docx -> md");
    let back_str = String::from_utf8(back_md).expect("utf8 md");
    assert!(back_str.contains("# Architecture Overview"));
    assert!(back_str.contains("**bold**"));
    assert!(back_str.contains("| Metric | Value |"));
    assert!(back_str.contains("Grounded footnote text."));
}

#[test]
fn odt_fodt_and_encrypted_odt_roundtrip() {
    let docx = import_to_docx_bytes(SAMPLE_MD.as_bytes(), Some(DocumentFormat::Markdown), None)
        .expect("md -> docx");

    let odt = convert_document_bytes(
        &docx,
        Some(DocumentFormat::Docx),
        DocumentFormat::Odt,
        None,
        None,
    )
    .expect("docx -> odt");
    assert_eq!(sniff_document_format(&odt), DocumentFormat::Odt);

    let docx_from_odt = import_to_docx_bytes(&odt, None, None).expect("odt -> docx");
    let ir = docx_bytes_to_ir(&docx_from_odt).expect("ir");
    assert!(ir.blocks.iter().any(|b| matches!(b, IrBlock::Table { .. })));

    let enc_odt = convert_document_bytes(
        &docx,
        Some(DocumentFormat::Docx),
        DocumentFormat::Odt,
        None,
        Some("odf-secret-2026"),
    )
    .expect("encrypted odt");
    assert!(import_to_docx_bytes(&enc_odt, Some(DocumentFormat::Odt), Some("wrong")).is_err());
    let dec_docx =
        import_to_docx_bytes(&enc_odt, Some(DocumentFormat::Odt), Some("odf-secret-2026"))
            .expect("decrypt odt");
    let txt = String::from_utf8(export_docx_to_txt_bytes(&dec_docx, TextEncoding::Utf8).unwrap())
        .unwrap();
    assert!(txt.contains("Architecture Overview"));

    let fodt = convert_document_bytes(
        &docx,
        Some(DocumentFormat::Docx),
        DocumentFormat::Fodt,
        None,
        None,
    )
    .expect("docx -> fodt");
    assert_eq!(sniff_document_format(&fodt), DocumentFormat::Fodt);
    let docx_fodt = import_to_docx_bytes(&fodt, None, None).expect("fodt -> docx");
    let txt_fodt =
        String::from_utf8(export_docx_to_txt_bytes(&docx_fodt, TextEncoding::Utf8).unwrap())
            .unwrap();
    assert!(txt_fodt.contains("0.20ms"));
}

#[test]
fn rtf_cjk_html_mht_and_latex_roundtrip() {
    let kr_md = "# 한글 문서 변환 검증\n\n**순수 Rust** 코어 엔진과 *수식* 변환 테스트입니다.\n\n| 항목 | 결과 |\n| --- | --- |\n| 속도 | 정상 |\n";
    let docx =
        import_to_docx_bytes(kr_md.as_bytes(), Some(DocumentFormat::Markdown), None).unwrap();

    for fmt in [
        DocumentFormat::Rtf,
        DocumentFormat::Html,
        DocumentFormat::Mht,
        DocumentFormat::Latex,
    ] {
        let exported = convert_document_bytes(&docx, Some(DocumentFormat::Docx), fmt, None, None)
            .unwrap_or_else(|e| panic!("export {:?} failed: {}", fmt, e));
        assert_eq!(sniff_document_format(&exported), fmt);
        let reimported = import_to_docx_bytes(&exported, Some(fmt), None)
            .unwrap_or_else(|e| panic!("import {:?} failed: {}", fmt, e));
        let txt =
            String::from_utf8(export_docx_to_txt_bytes(&reimported, TextEncoding::Utf8).unwrap())
                .unwrap();
        assert!(
            txt.contains("한글 문서 변환 검증"),
            "format {:?} lost Korean heading: {}",
            fmt,
            txt
        );
        assert!(
            txt.contains("속도"),
            "format {:?} lost table cell: {}",
            fmt,
            txt
        );
    }
}

#[test]
fn cp949_utf16_text_and_xlsx_ods_csv_datasources() {
    let docx = import_to_docx_bytes(
        "# 서울 리포트\n\n대한민국 한글 인코딩 검증".as_bytes(),
        Some(DocumentFormat::Markdown),
        None,
    )
    .unwrap();
    let cp949_bytes = export_docx_to_txt_bytes(&docx, TextEncoding::Cp949).unwrap();
    assert_eq!(sniff_text_encoding(&cp949_bytes), TextEncoding::Cp949);
    let (_, decoded_kr) = decode_plain_text_bytes(&cp949_bytes);
    assert!(decoded_kr.contains("대한민국 한글 인코딩 검증"));

    let utf16_bytes = export_docx_to_txt_bytes(&docx, TextEncoding::Utf16Le).unwrap();
    assert_eq!(sniff_text_encoding(&utf16_bytes), TextEncoding::Utf16Le);
    let (_, decoded_u16) = decode_plain_text_bytes(&utf16_bytes);
    assert!(decoded_u16.contains("서울 리포트"));

    let sheet = TabularSheet {
        name: "Recipients".to_string(),
        headers: vec!["Name".to_string(), "City".to_string(), "Quota".to_string()],
        rows: vec![
            vec!["김민수".to_string(), "서울".to_string(), "1200".to_string()],
            vec![
                "Alice, Jr.".to_string(),
                "Busan".to_string(),
                "950".to_string(),
            ],
        ],
    };

    let xlsx = write_xlsx_single_sheet(&sheet);
    assert_eq!(sniff_document_format(&xlsx), DocumentFormat::Xlsx);
    let parsed_xlsx = read_xlsx_sheets(&xlsx).expect("read xlsx");
    assert_eq!(parsed_xlsx[0].headers, sheet.headers);
    assert_eq!(parsed_xlsx[0].rows, sheet.rows);

    let ods = write_ods_single_sheet(&sheet);
    assert_eq!(sniff_document_format(&ods), DocumentFormat::Ods);
    let parsed_ods = read_ods_sheets(&ods).expect("read ods");
    assert_eq!(parsed_ods[0].headers, sheet.headers);
    assert_eq!(parsed_ods[0].rows, sheet.rows);

    let csv_docx = import_to_docx_bytes(&xlsx, Some(DocumentFormat::Xlsx), None).unwrap();
    let csv_out = convert_document_bytes(
        &csv_docx,
        Some(DocumentFormat::Docx),
        DocumentFormat::Csv,
        None,
        None,
    )
    .unwrap();
    let parsed_csv = parse_delimited_sheet(&csv_out, ',', "Recipients");
    assert_eq!(parsed_csv.rows[1][0], "Alice, Jr.");
    assert_eq!(
        parsed_csv.record_maps()[0].get("Name").map(String::as_str),
        Some("김민수")
    );
}
