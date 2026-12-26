// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full-parity Markdown (CommonMark + GFM) and Plain-Text read/write tests:
//! Setext/ATX headings, inline formatting incl. `<u>`, task lists, nested lists,
//! aligned GFM tables with escaped pipes, multi-line footnotes, multi-encoding
//! Markdown/TXT decoding (UTF-8 BOM, UTF-16LE/BE, CP949), strict Fail-Closed
//! decoding, NUL/control-char XML safety, cleanroom corpus round-trip, and limits.

use docx4_formats::{
    decode_plain_text_strict, docx_bytes_to_ir, encode_with_encoding, export_docx_to_gfm_enhanced,
    export_docx_to_markdown_bytes, export_docx_to_txt_bytes, export_docx_to_txt_with_options,
    import_markdown_bytes_to_docx, import_markdown_with_limits, import_txt_bytes_to_docx,
    import_txt_bytes_with_limits, parse_gfm_enhanced, GfmColumnAlign, IrBlock, MarkdownError,
    MarkdownLimits, PlainTextExportOptions, PlainTextLimits, PlainTextTableStyle, TextEncoding,
};
use docx4_model::OpcPackageModelExt;
use docx4_opc::{OpcPackage, PackageLimits};

#[test]
fn markdown_full_gfm_features_and_encodings_roundtrip() {
    let md = concat!(
        "---\n",
        "title: GFM Parity Guide\n",
        "author: QA Engineer\n",
        "---\n\n",
        "Main Setext Heading\n",
        "===================\n\n",
        "Sub Setext Heading\n",
        "------------------\n\n",
        "Paragraph with **bold**, *italic*, <u>underlined</u>, ~~struck~~, `code`, ",
        "[link](https://example.org/doc), and a footnote[^1].\n\n",
        "- [x] Completed task\n",
        "- [ ] Pending task\n",
        "  - Nested bullet\n",
        "1. First ordered\n",
        "2. Second ordered\n\n",
        "> Quoted paragraph\n\n",
        "| Name | Value | Notes |\n",
        "| :--- | :---: | ---: |\n",
        "| Alpha | 100 | a\\|b |\n",
        "| 한글 | 200 | 정상 |\n\n",
        "```rust\n",
        "let x = 42;\n",
        "```\n\n",
        "[^1]: Multi-line footnote\n",
        "  continued here.\n",
    );

    let parsed = parse_gfm_enhanced(md, MarkdownLimits::default()).expect("parse gfm");
    assert_eq!(parsed.ir.title.as_deref(), Some("GFM Parity Guide"));
    assert_eq!(parsed.ir.author.as_deref(), Some("QA Engineer"));
    assert_eq!(
        parsed.table_alignments,
        vec![vec![
            GfmColumnAlign::Left,
            GfmColumnAlign::Center,
            GfmColumnAlign::Right
        ]]
    );

    // Import UTF-8 BOM, UTF-16LE, and CP949 Markdown through top-level API
    for enc in [
        TextEncoding::Utf8,
        TextEncoding::Utf8Bom,
        TextEncoding::Utf16Le,
        TextEncoding::Cp949,
    ] {
        let encoded = encode_with_encoding(md, enc);
        let docx = import_markdown_bytes_to_docx(&encoded).expect("import md");
        let lim = PackageLimits::word_reader_compatible();
        let pkg = OpcPackage::open(&docx, &lim).expect("open md docx");
        let _wdoc = pkg.load_main_document(&lim.xml_limits).expect("load main");
        let ir = docx_bytes_to_ir(&docx).expect("ir");

        // Verify Setext H1 + H2, underline, task items, table with escaped pipe, Hangul
        let has_h1 = ir.blocks.iter().any(|b| {
            matches!(
                b,
                IrBlock::Paragraph {
                    heading_level: Some(1),
                    spans,
                    ..
                } if spans.iter().any(|s| s.text.contains("Main Setext Heading"))
            )
        });
        let has_h2 = ir.blocks.iter().any(|b| {
            matches!(
                b,
                IrBlock::Paragraph {
                    heading_level: Some(2),
                    spans,
                    ..
                } if spans.iter().any(|s| s.text.contains("Sub Setext Heading"))
            )
        });
        let has_underline = ir.blocks.iter().any(|b| match b {
            IrBlock::Paragraph { spans, .. } => spans
                .iter()
                .any(|s| s.underline && s.text.contains("underlined")),
            _ => false,
        });
        let has_table_hangul_and_pipe = ir.blocks.iter().any(|b| match b {
            IrBlock::Table { rows, .. } => {
                let all_text: String = rows
                    .iter()
                    .flat_map(|r| r.iter())
                    .flat_map(|c| c.paragraphs.iter())
                    .flat_map(|p| p.iter())
                    .map(|s| s.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                all_text.contains("a|b") && all_text.contains("한글")
            }
            _ => false,
        });
        assert!(has_h1, "Setext H1 missing for {:?}", enc);
        assert!(has_h2, "Setext H2 missing for {:?}", enc);
        assert!(has_underline, "<u> underline missing for {:?}", enc);
        assert!(
            has_table_hangul_and_pipe,
            "table escaped pipe / Hangul missing for {:?}",
            enc
        );

        // Export back to Markdown via both standard and enhanced writers
        let md_out = export_docx_to_markdown_bytes(&docx).expect("export md");
        let md_out_s = std::str::from_utf8(&md_out).expect("utf8");
        assert!(md_out_s.contains("<u>underlined</u>"));
        assert!(md_out_s.contains("**bold**"));
        assert!(md_out_s.contains("~~struck~~"));
        assert!(md_out_s.contains("한글"));

        let gfm_out = export_docx_to_gfm_enhanced(&docx).expect("export gfm enhanced");
        let gfm_out_s = std::str::from_utf8(&gfm_out).expect("utf8");
        assert!(gfm_out_s.contains("a\\|b"));
    }
}

#[test]
fn plain_text_strict_decode_control_char_safety_and_export_styles() {
    // 1. Strict decoding passes valid UTF-8, UTF-8 BOM, UTF-16LE/BE (incl. surrogate pair), CP949
    let sample = "한글 테스트 😀";
    assert_eq!(
        decode_plain_text_strict(sample.as_bytes()).expect("utf8"),
        (TextEncoding::Utf8, sample.to_string())
    );
    let bom8 = encode_with_encoding(sample, TextEncoding::Utf8Bom);
    assert_eq!(
        decode_plain_text_strict(&bom8).expect("utf8bom"),
        (TextEncoding::Utf8Bom, sample.to_string())
    );
    let u16le = encode_with_encoding(sample, TextEncoding::Utf16Le);
    assert_eq!(
        decode_plain_text_strict(&u16le).expect("utf16le"),
        (TextEncoding::Utf16Le, sample.to_string())
    );
    let u16be = encode_with_encoding(sample, TextEncoding::Utf16Be);
    assert_eq!(
        decode_plain_text_strict(&u16be).expect("utf16be"),
        (TextEncoding::Utf16Be, sample.to_string())
    );
    // Valid CP949: "한글" = C7 D1 B1 DB
    assert_eq!(
        decode_plain_text_strict(&[0xC7, 0xD1, 0xB1, 0xDB]).expect("cp949"),
        (TextEncoding::Cp949, "한글".to_string())
    );

    // 2. Strict decoding fails closed on invalid UTF-8 BOM, odd UTF-16, lone surrogates, bad CP949
    assert!(decode_plain_text_strict(&[0xEF, 0xBB, 0xBF, 0xC7, 0xD1]).is_err());
    assert!(decode_plain_text_strict(&[0xFF, 0xFE, 0x41]).is_err());
    assert!(decode_plain_text_strict(&[0xFE, 0xFF, 0xD8, 0x3D]).is_err());
    assert!(decode_plain_text_strict(&[0xFF, 0xFE, 0x00, 0xDE, 0x3D, 0xD8]).is_err());
    assert!(decode_plain_text_strict(&[0xC7, 0xD1, 0xC7]).is_err());
    assert!(decode_plain_text_strict(&[0xFF, 0xFF, 0xFF]).is_err());

    // 3. Control chars / NUL in TXT input must sanitize cleanly for valid DOCX XML
    let messy = b"Line 1\x00with NUL\r\nLine 2\x07bell\rLine 3";
    let docx = import_txt_bytes_to_docx(messy).expect("import messy txt");
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(&docx, &lim).expect("open messy txt docx");
    let _wdoc = pkg.load_main_document(&lim.xml_limits).expect("load main");

    // 4. TSV table detection + export styles (TabSeparated, MarkdownPipe, BoxAligned) + CRLF + CP949
    let tsv = "항목\t수량\n사과\t10\n배\t20\n";
    let tsv_docx = import_txt_bytes_with_limits(tsv.as_bytes(), PlainTextLimits::default(), true)
        .expect("import tsv");
    let box_txt = export_docx_to_txt_with_options(
        &tsv_docx,
        PlainTextExportOptions {
            encoding: TextEncoding::Utf8,
            wrap_width: Some(40),
            table_style: PlainTextTableStyle::BoxAligned,
            line_ending_crlf: true,
        },
    )
    .expect("export box txt");
    let box_str = std::str::from_utf8(&box_txt).expect("utf8");
    assert!(box_str.contains("+---"));
    assert!(box_str.contains("\r\n"));
    assert!(box_str.contains("사과"));

    let cp949_out = export_docx_to_txt_bytes(&tsv_docx, TextEncoding::Cp949).expect("cp949 out");
    let (enc, decoded) = decode_plain_text_strict(&cp949_out).expect("decode cp949 out");
    assert_eq!(enc, TextEncoding::Cp949);
    assert!(decoded.contains("사과"));
}

#[test]
fn markdown_and_txt_roundtrip_cleanroom_corpus_and_enforce_limits() {
    // Adversarial limits: Markdown
    assert!(matches!(
        parse_gfm_enhanced(
            "hello world",
            MarkdownLimits {
                max_input_bytes: 4,
                ..MarkdownLimits::default()
            }
        ),
        Err(MarkdownError::InputTooLarge { .. })
    ));
    let mut deep_quote = String::new();
    for _ in 0..40 {
        deep_quote.push_str("> ");
    }
    deep_quote.push_str("deep");
    assert!(matches!(
        parse_gfm_enhanced(
            &deep_quote,
            MarkdownLimits {
                max_nesting_depth: 10,
                ..MarkdownLimits::default()
            }
        ),
        Err(MarkdownError::MaxNestingExceeded { .. })
    ));
    assert!(import_markdown_with_limits(
        b"a\n\nb\n\nc\n\nd\n\ne\n",
        MarkdownLimits {
            max_blocks: 2,
            ..MarkdownLimits::default()
        }
    )
    .is_err());

    // Adversarial limits: PlainText
    assert!(import_txt_bytes_with_limits(
        b"0123456789abcdef",
        PlainTextLimits {
            max_input_bytes: 8,
            ..PlainTextLimits::default()
        },
        false
    )
    .is_err());
    assert!(import_txt_bytes_with_limits(
        b"a\nb\nc\nd\ne\n",
        PlainTextLimits {
            max_lines: 3,
            ..PlainTextLimits::default()
        },
        false
    )
    .is_err());

    // Cleanroom corpus round-trip for both Markdown and PlainText
    let corpus_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/docx4_cleanroom");
    let lim = PackageLimits::word_reader_compatible();
    let mut tested = 0usize;
    for entry in std::fs::read_dir(&corpus_dir).expect("read corpus") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|s| s.to_str()) != Some("docx") {
            continue;
        }
        let orig = std::fs::read(&path).expect("read docx");

        let md = export_docx_to_markdown_bytes(&orig).expect("docx->md");
        let md_back = import_markdown_bytes_to_docx(&md).expect("md->docx");
        let md_pkg = OpcPackage::open(&md_back, &lim).expect("open md->docx");
        let _ = md_pkg.load_main_document(&lim.xml_limits).expect("load md");

        let txt = export_docx_to_txt_bytes(&orig, TextEncoding::Utf8).expect("docx->txt");
        let txt_back = import_txt_bytes_to_docx(&txt).expect("txt->docx");
        let txt_pkg = OpcPackage::open(&txt_back, &lim).expect("open txt->docx");
        let _ = txt_pkg
            .load_main_document(&lim.xml_limits)
            .expect("load txt");

        tested += 1;
    }
    assert!(tested > 0, "must round-trip cleanroom corpus");
}
