// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full-parity RTF 1.9 read/write tests: CP949/ANSI code pages, `\u` surrogates,
//! tables (merges/headers/borders), lists (`\listtable`/`\listoverridetable`),
//! fonts/colors, embedded `\pict` images wired into `<w:drawing>`, annotations
//! (`word/comments.xml`), cleanroom corpus round-trip, and Fail-Closed limits.

use docx4_formats::{
    docx_bytes_to_ir, export_docx_to_rtf_bytes, import_rtf_bytes_to_docx, import_rtf_with_limits,
    parse_rtf_document, IrBlock, RtfError, RtfLimits,
};
use docx4_model::{Block, InlineNode, OpcPackageModelExt, RunItem};
use docx4_opc::{OpcPackage, PackageLimits};

const MINIMAL_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

#[test]
fn rtf_cp949_ansi_unicode_surrogates_tables_lists_fonts_colors_images_annotations_roundtrip() {
    // CP949 bytes: 0xC7 0xD1 = '한', 0xB1 0xDB = '글'; CP1252: 0xE9 = 'é'.
    // UTF-16 surrogates for U+1F600 ('😀'): 0xD83D (-10179), 0xDE00 (-8704).
    let png_hex = hex_encode(MINIMAL_1X1_PNG);
    let rtf_input = format!(
        concat!(
            r"{{\rtf1\ansi\ansicpg949\uc1\deff0",
            r"{{\fonttbl{{\f0\fswiss\fcharset0 Carlito;}}{{\f1\fmodern\fcharset0 Courier New;}}{{\f2\fnil\fcharset129 Malgun Gothic;}}{{\f3\froman\fcharset0 Georgia;}}}}",
            r"{{\colortbl ;\red0\green0\blue0;\red204\green0\blue0;\red0\green102\blue204;}}",
            r"{{\*\listtable",
            r"{{\list\listtemplateid1{{\listlevel\levelnfc0\levelnfcn0}}\listid100}}",
            r"{{\list\listtemplateid2{{\listlevel\levelnfc23\levelnfcn23}}\listid200}}",
            r"}}",
            r"{{\*\listoverridetable",
            r"{{\listoverride\listid100\ls1}}",
            r"{{\listoverride\listid200\ls2}}",
            r"}}",
            r"{{\info{{\title RTF Parity Spec}}{{\author QA Reviewer}}}}",
            r"\pard\ql\fs24 {{\f2\cf2 \'c7\'d1\'b1\'db}} and {{\f3\b\cf3 Caf\u233?}} \u-10179?\u-8704?",
            r"{{\*\atnid c1}}{{\*\atnauthor Alice}}\chatn{{\*\annotation\pard\plain\fs18 Review Korean text}}\par",
            r"\pard\ls1\ilvl0\li360 Ordered item one\par",
            r"\pard\ls2\ilvl0\li360 Bullet item alpha\par",
            r"\trowd\trhdr\clmgf\cellx2400\clmrg\cellx4800",
            r"\pard\intbl Merged Header\cell\pard\intbl \cell\row",
            r"\trowd\cellx2400\cellx4800",
            r"\pard\intbl Cell A\cell\pard\intbl Cell B\cell\row",
            r"\pard{{\pict\pngblip\picwgoal1440\pichgoal1440 {png}}}\par",
            r"}}"
        ),
        png = png_hex
    );

    let parsed = parse_rtf_document(rtf_input.as_bytes(), RtfLimits::default()).expect("parse rtf");
    assert_eq!(parsed.ir.title.as_deref(), Some("RTF Parity Spec"));
    assert_eq!(parsed.ir.author.as_deref(), Some("QA Reviewer"));
    assert_eq!(parsed.annotations.len(), 1);
    assert_eq!(parsed.annotations[0].author, "Alice");
    assert_eq!(parsed.annotations[0].text, "Review Korean text");
    assert_eq!(parsed.ir.media.len(), 1);
    assert_eq!(parsed.ir.media[0].2, MINIMAL_1X1_PNG);

    // Import RTF -> DOCX
    let docx_bytes = import_rtf_bytes_to_docx(rtf_input.as_bytes()).expect("import rtf to docx");
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(&docx_bytes, &lim).expect("open imported docx");
    let wdoc = pkg
        .load_main_document(&lim.xml_limits)
        .expect("load main doc");

    // Verify CP949 Hangul + Unicode + surrogate emoji + custom font + color preserved in DOCX
    let first_para_text = match &wdoc.body.blocks[0] {
        Block::Paragraph(p) => {
            let mut s = String::new();
            let mut saw_malgun = false;
            let mut saw_red = false;
            for inl in &p.inlines {
                if let InlineNode::Run(r) = inl {
                    if r.props.fonts.as_ref().and_then(|f| f.ascii.as_deref())
                        == Some("Malgun Gothic")
                    {
                        saw_malgun = true;
                    }
                    if r.props.color_hex.as_deref() == Some("CC0000") {
                        saw_red = true;
                    }
                    for it in &r.items {
                        if let RunItem::Text(t) = it {
                            s.push_str(t);
                        }
                    }
                }
            }
            assert!(saw_malgun, "Malgun Gothic font must be preserved on run");
            assert!(saw_red, "CC0000 color must be preserved on run");
            s
        }
        other => panic!("expected paragraph 0, got {:?}", other),
    };
    assert!(
        first_para_text.contains("한글"),
        "CP949 Hangul missing: {first_para_text:?}"
    );
    assert!(
        first_para_text.contains("Café"),
        "Unicode escape missing: {first_para_text:?}"
    );
    assert!(
        first_para_text.contains('😀'),
        "UTF-16 surrogate emoji missing: {first_para_text:?}"
    );

    // Verify lists (ordered vs bullet from \listoverridetable)
    let ir1 = docx_bytes_to_ir(&docx_bytes).expect("ir1");
    let mut saw_ordered = false;
    let mut saw_bullet = false;
    let mut saw_merged_table = false;
    for blk in &ir1.blocks {
        match blk {
            IrBlock::Paragraph {
                list_ordered: Some(true),
                spans,
                ..
            } if spans.iter().any(|s| s.text.contains("Ordered item one")) => {
                saw_ordered = true;
            }
            IrBlock::Paragraph {
                list_ordered: Some(false),
                spans,
                ..
            } if spans.iter().any(|s| s.text.contains("Bullet item alpha")) => {
                saw_bullet = true;
            }
            IrBlock::Table {
                rows, header_rows, ..
            } if *header_rows == 1 && rows.len() == 2 && rows[0][0].col_span == 2 => {
                saw_merged_table = true;
            }
            _ => {}
        }
    }
    assert!(saw_ordered, "ordered list item missing");
    assert!(saw_bullet, "bullet list item missing");
    assert!(saw_merged_table, "merged header table missing");

    // Verify inline `<w:drawing>` was wired to the embedded image
    let has_drawing = wdoc.body.blocks.iter().any(|b| match b {
        Block::Paragraph(p) => p.inlines.iter().any(|i| match i {
            InlineNode::Run(r) => r
                .items
                .iter()
                .any(|it| matches!(it, RunItem::Opaque(el) if el.local_name() == "drawing")),
            _ => false,
        }),
        _ => false,
    });
    assert!(
        has_drawing,
        "embedded \\pict must produce inline <w:drawing>"
    );

    // Verify `word/comments.xml` annotation survived
    let comments = pkg
        .load_comments(&lim.xml_limits)
        .expect("load comments")
        .expect("comments story present");
    assert_eq!(comments.comments.len(), 1);
    let cm = comments.comments.values().next().expect("comment entry");
    assert_eq!(cm.author, "Alice");

    // Round-trip: DOCX -> RTF -> DOCX
    let exported_rtf = export_docx_to_rtf_bytes(&docx_bytes).expect("export docx to rtf");
    let exported_str = std::str::from_utf8(&exported_rtf).expect("utf8 rtf");
    assert!(
        exported_str.contains(r"\ansicpg949"),
        "RTF with Hangul must advertise \\ansicpg949"
    );
    assert!(
        exported_str.contains("Malgun Gothic"),
        "RTF \\fonttbl must contain Malgun Gothic"
    );
    assert!(
        exported_str.contains(r"\*\listtable"),
        "RTF with lists must emit \\listtable"
    );
    assert!(
        exported_str.contains(r"\*\annotation"),
        "RTF with comments must emit \\annotation"
    );
    assert!(
        exported_str.contains(r"\pngblip"),
        "RTF with image must emit \\pngblip"
    );

    let re_docx = import_rtf_bytes_to_docx(&exported_rtf).expect("re-import exported rtf");
    let re_pkg = OpcPackage::open(&re_docx, &lim).expect("open re-imported docx");
    let re_comments = re_pkg
        .load_comments(&lim.xml_limits)
        .expect("load re comments")
        .expect("re comments present");
    assert_eq!(re_comments.comments.len(), 1);
    let re_ir = docx_bytes_to_ir(&re_docx).expect("re_ir");
    assert_eq!(re_ir.media.len(), 1);
    assert_eq!(re_ir.media[0].2, MINIMAL_1X1_PNG);
}

#[test]
fn rtf_roundtrips_cleanroom_docx_corpus() {
    let corpus_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/docx4_cleanroom");
    assert!(corpus_dir.is_dir(), "cleanroom corpus dir missing");
    let mut tested = 0usize;
    for entry in std::fs::read_dir(&corpus_dir).expect("read corpus dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|s| s.to_str()) != Some("docx") {
            continue;
        }
        let orig = std::fs::read(&path).expect("read corpus docx");
        let rtf = export_docx_to_rtf_bytes(&orig).expect("export corpus docx to rtf");
        assert!(rtf.starts_with(b"{\\rtf1"));
        let back = import_rtf_bytes_to_docx(&rtf).expect("import corpus rtf to docx");
        let lim = PackageLimits::word_reader_compatible();
        let pkg = OpcPackage::open(&back, &lim).expect("open round-trip corpus docx");
        let _wdoc = pkg
            .load_main_document(&lim.xml_limits)
            .expect("load round-trip corpus main doc");
        tested += 1;
    }
    assert!(tested > 0, "must test at least one cleanroom corpus .docx");
}

#[test]
fn rtf_parser_fails_closed_on_adversarial_inputs() {
    // 1. Invalid header
    assert_eq!(
        parse_rtf_document(b"not an rtf file", RtfLimits::default()).unwrap_err(),
        RtfError::InvalidHeader
    );

    // 2. Oversized input
    let tiny = RtfLimits {
        max_input_bytes: 16,
        ..RtfLimits::default()
    };
    assert!(matches!(
        import_rtf_with_limits(b"{\\rtf1\\ansi hello world from rtf}", tiny),
        Err(e) if e.contains("exceeds limit")
    ));

    // 3. Excessive group nesting depth
    let mut deep = String::from("{\\rtf1");
    for _ in 0..40 {
        deep.push('{');
    }
    deep.push('a');
    for _ in 0..40 {
        deep.push('}');
    }
    deep.push('}');
    let shallow = RtfLimits {
        max_group_depth: 16,
        ..RtfLimits::default()
    };
    assert!(matches!(
        parse_rtf_document(deep.as_bytes(), shallow),
        Err(RtfError::MaxGroupDepthExceeded { .. })
    ));

    // 4. Unbalanced braces
    assert_eq!(
        parse_rtf_document(b"{\\rtf1\\ansi {unclosed}", RtfLimits::default()).unwrap_err(),
        RtfError::UnbalancedGroups
    );

    // 5. \bin payload exceeding limit and truncated \bin payload
    let bin_lim = RtfLimits {
        max_bin_bytes: 8,
        ..RtfLimits::default()
    };
    assert!(matches!(
        parse_rtf_document(b"{\\rtf1\\bin100 AAAA}", bin_lim),
        Err(RtfError::BinaryPayloadExceedsLimit { .. })
    ));
    assert!(matches!(
        parse_rtf_document(b"{\\rtf1\\bin6 AB}", bin_lim),
        Err(RtfError::BinaryPayloadTruncated { .. })
    ));

    // 6. Excessive blocks
    let mut many_pars = String::from("{\\rtf1\\ansi ");
    for _ in 0..30 {
        many_pars.push_str("x\\par ");
    }
    many_pars.push('}');
    let blk_lim = RtfLimits {
        max_blocks: 10,
        ..RtfLimits::default()
    };
    assert!(matches!(
        parse_rtf_document(many_pars.as_bytes(), blk_lim),
        Err(RtfError::MaxBlocksExceeded { .. })
    ));
}
