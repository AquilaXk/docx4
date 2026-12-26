// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase C verification:
//! 1. `docx4-validate` runs directly on saved `.docx` outputs and returns structured
//!    `ValidationReport` / `ValidationFinding` diagnostics on both clean and broken saves.
//! 2. `docx4` PDF 1.7 output embeds subset TrueType/OpenType fonts (`/FontFile2` or `/FontFile3`)
//!    with `/ToUnicode` CMaps preserving Hangul Unicode extraction when host fonts are injected
//!    into an isolated `TrueTypeFontRegistry` via `SharedFontDb` (zero filesystem probing).

use std::sync::Arc;

use docx4::{
    validate_docx_bytes, Docx, DocxBuilder, MarkupViewMode, PdfExportOptions, PdfFontEmbedMode,
    SharedFontDb, SharedFontFace, TrueTypeFontRegistry, WordConformanceTier,
};
use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_pdf::conformance::validate_pdf_conformance;
use docx4_pdf::export_pages_to_pdf_with_report;
use docx4_pdf::metadata::PdfConformanceProfile;
use docx4_pdf::pdf_inspector::inspect_pdf_bytes;

/// Synthesizes a valid minimal TrueType SFNT font containing real square-contour glyphs
/// for `.notdef` plus every codepoint in `chars` (sorted, BMP).
fn build_minimal_hangul_ttf(chars: &[char], adv_width: u16) -> Arc<[u8]> {
    let mut sorted: Vec<u16> = chars.iter().map(|&c| c as u16).collect();
    sorted.sort_unstable();
    sorted.dedup();

    let num_glyphs = (1 + sorted.len()) as u16;
    let upem: u16 = 1000;

    // 1. glyf + loca (format 1: u32 offsets)
    // Simple 1-contour 4-point square glyph (xMin=100, yMin=0, xMax=700, yMax=700):
    // Flags: 0x01 (on-curve) x 4; dx/dy deltas fit in i16.
    let mut simple_glyph = Vec::new();
    simple_glyph.extend_from_slice(&1i16.to_be_bytes()); // numberOfContours = 1
    simple_glyph.extend_from_slice(&100i16.to_be_bytes()); // xMin
    simple_glyph.extend_from_slice(&0i16.to_be_bytes()); // yMin
    simple_glyph.extend_from_slice(&700i16.to_be_bytes()); // xMax
    simple_glyph.extend_from_slice(&700i16.to_be_bytes()); // yMax
    simple_glyph.extend_from_slice(&3u16.to_be_bytes()); // endPtsOfContours[0] = 3
    simple_glyph.extend_from_slice(&0u16.to_be_bytes()); // instructionLength = 0
    simple_glyph.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]); // 4 on-curve flags (16-bit signed coords)
                                                               // x deltas: +100, +600, 0, -600
    for dx in [100i16, 600, 0, -600] {
        simple_glyph.extend_from_slice(&dx.to_be_bytes());
    }
    // y deltas: 0, 0, +700, 0
    for dy in [0i16, 0, 700, 0] {
        simple_glyph.extend_from_slice(&dy.to_be_bytes());
    }
    while !simple_glyph.len().is_multiple_of(4) {
        simple_glyph.push(0);
    }

    let mut glyf = Vec::new();
    let mut loca = Vec::new();
    for _ in 0..num_glyphs {
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        glyf.extend_from_slice(&simple_glyph);
    }
    loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());

    // 2. hmtx: (advanceWidth, lsb) * num_glyphs
    let mut hmtx = Vec::with_capacity((num_glyphs as usize) * 4);
    for _ in 0..num_glyphs {
        hmtx.extend_from_slice(&adv_width.to_be_bytes());
        hmtx.extend_from_slice(&50i16.to_be_bytes());
    }

    // 3. cmap format 4 (one segment per codepoint + sentinel 0xFFFF)
    let seg_count = (sorted.len() + 1) as u16;
    let seg_count_x2 = seg_count * 2;
    let mut search_range = 2u16;
    let mut entry_selector = 0u16;
    while search_range * 2 <= seg_count_x2 {
        search_range *= 2;
        entry_selector += 1;
    }
    let range_shift = seg_count_x2 - search_range;

    let mut sub4 = Vec::new();
    sub4.extend_from_slice(&4u16.to_be_bytes()); // format = 4
    let sub4_len_pos = sub4.len();
    sub4.extend_from_slice(&0u16.to_be_bytes()); // length placeholder
    sub4.extend_from_slice(&0u16.to_be_bytes()); // language
    sub4.extend_from_slice(&seg_count_x2.to_be_bytes());
    sub4.extend_from_slice(&search_range.to_be_bytes());
    sub4.extend_from_slice(&entry_selector.to_be_bytes());
    sub4.extend_from_slice(&range_shift.to_be_bytes());
    for &cp in &sorted {
        sub4.extend_from_slice(&cp.to_be_bytes()); // endCode
    }
    sub4.extend_from_slice(&0xFFFFu16.to_be_bytes());
    sub4.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
    for &cp in &sorted {
        sub4.extend_from_slice(&cp.to_be_bytes()); // startCode
    }
    sub4.extend_from_slice(&0xFFFFu16.to_be_bytes());
    for (idx, &cp) in sorted.iter().enumerate() {
        let gid = (idx + 1) as u16;
        let delta = gid.wrapping_sub(cp) as i16;
        sub4.extend_from_slice(&delta.to_be_bytes()); // idDelta
    }
    sub4.extend_from_slice(&1i16.to_be_bytes()); // sentinel delta -> 0
    for _ in 0..seg_count {
        sub4.extend_from_slice(&0u16.to_be_bytes()); // idRangeOffset = 0
    }
    let sub4_len = sub4.len() as u16;
    sub4[sub4_len_pos..sub4_len_pos + 2].copy_from_slice(&sub4_len.to_be_bytes());

    let mut cmap = Vec::new();
    cmap.extend_from_slice(&0u16.to_be_bytes()); // version
    cmap.extend_from_slice(&1u16.to_be_bytes()); // numTables
    cmap.extend_from_slice(&3u16.to_be_bytes()); // platformID = Windows
    cmap.extend_from_slice(&1u16.to_be_bytes()); // encodingID = Unicode BMP
    cmap.extend_from_slice(&12u32.to_be_bytes()); // offset to subtable
    cmap.extend_from_slice(&sub4);

    // 4. head (54 bytes, indexToLocFormat = 1)
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes()); // magicNumber
    head[18..20].copy_from_slice(&upem.to_be_bytes());
    head[36..38].copy_from_slice(&100i16.to_be_bytes()); // xMin
    head[38..40].copy_from_slice(&0i16.to_be_bytes()); // yMin
    head[40..42].copy_from_slice(&700i16.to_be_bytes()); // xMax
    head[42..44].copy_from_slice(&700i16.to_be_bytes()); // yMax
    head[50..52].copy_from_slice(&1i16.to_be_bytes()); // indexToLocFormat = 1 (long)

    // 5. hhea (36 bytes)
    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&880i16.to_be_bytes()); // ascender
    hhea[6..8].copy_from_slice(&(-120i16).to_be_bytes()); // descender
    hhea[8..10].copy_from_slice(&0i16.to_be_bytes()); // lineGap
    hhea[10..12].copy_from_slice(&adv_width.to_be_bytes()); // advanceWidthMax
    hhea[34..36].copy_from_slice(&num_glyphs.to_be_bytes()); // numberOfHMetrics

    // 6. maxp (32 bytes, v1.0)
    let mut maxp = vec![0u8; 32];
    maxp[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp[4..6].copy_from_slice(&num_glyphs.to_be_bytes());
    maxp[6..8].copy_from_slice(&4u16.to_be_bytes()); // maxPoints
    maxp[8..10].copy_from_slice(&1u16.to_be_bytes()); // maxContours

    // 7. OS/2 (96 bytes, v4)
    let mut os2 = vec![0u8; 96];
    os2[0..2].copy_from_slice(&4u16.to_be_bytes()); // version
    os2[2..4].copy_from_slice(&adv_width.to_be_bytes()); // xAvgCharWidth
    os2[4..6].copy_from_slice(&400u16.to_be_bytes()); // usWeightClass
    os2[6..8].copy_from_slice(&5u16.to_be_bytes()); // usWidthClass
    os2[62..64].copy_from_slice(&0x00C0u16.to_be_bytes()); // fsSelection (REGULAR | USE_TYPO_METRICS)
    os2[68..70].copy_from_slice(&880i16.to_be_bytes()); // sTypoAscender
    os2[70..72].copy_from_slice(&(-120i16).to_be_bytes()); // sTypoDescender
    os2[74..76].copy_from_slice(&880u16.to_be_bytes()); // usWinAscent
    os2[76..78].copy_from_slice(&120u16.to_be_bytes()); // usWinDescent
    os2[88..90].copy_from_slice(&700i16.to_be_bytes()); // sCapHeight

    // 8. post (32 bytes, format 3.0)
    let mut post = vec![0u8; 32];
    post[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());

    // Assemble SFNT tables sorted by tag
    let tables: [(&[u8; 4], Vec<u8>); 8] = [
        (b"OS/2", os2),
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    let num_tables = tables.len() as u16;
    let mut sfnt = Vec::new();
    sfnt.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    sfnt.extend_from_slice(&num_tables.to_be_bytes());
    sfnt.extend_from_slice(&128u16.to_be_bytes()); // searchRange
    sfnt.extend_from_slice(&3u16.to_be_bytes()); // entrySelector
    sfnt.extend_from_slice(&0u16.to_be_bytes()); // rangeShift

    let mut offset = 12 + (tables.len() * 16);
    for (tag, data) in &tables {
        sfnt.extend_from_slice(*tag);
        sfnt.extend_from_slice(&0u32.to_be_bytes()); // checksum
        sfnt.extend_from_slice(&(offset as u32).to_be_bytes());
        sfnt.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let padded = (data.len() + 3) & !3;
        offset += padded;
    }
    for (_, data) in tables {
        sfnt.extend_from_slice(&data);
        while !sfnt.len().is_multiple_of(4) {
            sfnt.push(0);
        }
    }
    let _ = post;
    Arc::from(sfnt)
}

struct InMemoryHangulFontDb {
    regular: Arc<[u8]>,
    bold: Arc<[u8]>,
    regular_index: usize,
    bold_index: usize,
}

impl SharedFontDb for InMemoryHangulFontDb {
    fn query_font(&self, family: &str, bold: bool, _italic: bool) -> Option<SharedFontFace> {
        let low = family.to_ascii_lowercase();
        if low.contains("hosthangul") || low.contains("applesdgothic") || low.contains("carlito") {
            if bold {
                Some((Arc::clone(&self.bold), self.bold_index))
            } else {
                Some((Arc::clone(&self.regular), self.regular_index))
            }
        } else {
            None
        }
    }

    fn query_fallback(&self, ch: char, bold: bool) -> Option<SharedFontFace> {
        let u = ch as u32;
        if (0xAC00..=0xD7A3).contains(&u) || u < 0x0080 {
            if bold {
                Some((Arc::clone(&self.bold), self.bold_index))
            } else {
                Some((Arc::clone(&self.regular), self.regular_index))
            }
        } else {
            None
        }
    }
}

#[test]
fn validate_docx_bytes_accepts_clean_saves_and_emits_structured_findings_on_corrupt_saves() {
    let mut doc = DocxBuilder::new()
        .heading1("문서 검증 테스트")
        .paragraph("Clean save output must pass ECMA-376 validation with zero blocking findings.")
        .table(&[4500, 4500], &["항목", "상태"], &[vec!["검증", "통과"]])
        .build()
        .expect("build docx");

    let saved = doc.save_bytes().expect("save docx");

    // 1. Clean save via both facade and direct `docx4_validate` entry points
    let via_facade = Docx::validate_bytes(&saved);
    let via_direct = validate_docx_bytes(&saved);
    assert_eq!(via_facade, via_direct);
    assert_eq!(
        via_facade.worst_tier,
        WordConformanceTier::Clean,
        "unexpected validation findings on clean save: {:?}",
        via_facade.findings
    );
    assert!(via_facade.findings.is_empty());

    // 2. Completely corrupt non-ZIP save output returns structured OpenRefusedFatal finding
    let fatal_report = validate_docx_bytes(b"not a valid zip package");
    assert_eq!(
        fatal_report.worst_tier,
        WordConformanceTier::OpenRefusedFatal
    );
    assert!(!fatal_report.findings.is_empty());
    let f0 = &fatal_report.findings[0];
    assert!(!f0.code.is_empty());
    assert!(!f0.detail.is_empty());
    assert_eq!(f0.tier, WordConformanceTier::OpenRefusedFatal);

    // 3. Tampered save output (dangling footnote reference in word/document.xml) produces
    //    structured finding with exact code, tier, part, and detail.
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(&saved, &lim).expect("open saved pkg");
    let mut parts: Vec<(String, Vec<u8>, bool)> = Vec::new();
    for (name, payload) in &pkg.entries {
        if name == "word/document.xml" {
            let mut xml = String::from_utf8_lossy(payload.bytes()).into_owned();
            if let Some(pos) = xml.rfind("</w:body>") {
                xml.insert_str(
                    pos,
                    "<w:p><w:r><w:footnoteReference w:id=\"999\"/></w:r></w:p>",
                );
            }
            parts.push((name.clone(), xml.into_bytes(), true));
        } else {
            parts.push((name.clone(), payload.bytes().to_vec(), true));
        }
    }
    let tampered = build_zip_from_named_parts(&parts);
    let tampered_report = validate_docx_bytes(&tampered);
    assert!(
        tampered_report.worst_tier >= WordConformanceTier::ContentLoss,
        "tampered save must report at least ContentLoss, got {:?}",
        tampered_report
    );
    assert!(
        tampered_report.findings.iter().any(|f| {
            !f.code.is_empty()
                && !f.detail.is_empty()
                && f.part.as_deref() == Some("word/document.xml")
        }),
        "expected structured finding referencing word/document.xml, got {:?}",
        tampered_report.findings
    );
}

#[test]
fn pdf_embeds_subset_font_with_tounicode_for_hangul_via_isolated_shared_font_db() {
    let hangul_text = "한글문서테스트";
    let latin_text = "PDF2026";
    let mut charset: Vec<char> = hangul_text.chars().chain(latin_text.chars()).collect();
    charset.push(' ');
    charset.push('\u{AC00}');

    let reg_ttf = build_minimal_hangul_ttf(&charset, 900);
    let bold_ttf = build_minimal_hangul_ttf(&charset, 950);
    let db = InMemoryHangulFontDb {
        regular: reg_ttf,
        bold: bold_ttf,
        regular_index: 0,
        bold_index: 0,
    };

    let doc = DocxBuilder::new()
        .paragraph(&format!("{hangul_text} {latin_text}"))
        .build()
        .expect("build hangul docx");

    // Host injects fonts into an isolated registry (never probes disk)
    let fonts = doc.fonts_from_shared_db(&db);
    assert!(fonts.east_asia_regular.is_some());

    let laid_out = doc
        .layout(&fonts, MarkupViewMode::AllMarkup)
        .expect("layout hangul docx");
    let opts = PdfExportOptions {
        compress_streams: true,
        font_embed_mode: PdfFontEmbedMode::HybridSubsetWithVectorFallback,
        ..PdfExportOptions::default()
    };
    let pdf_report =
        export_pages_to_pdf_with_report(&laid_out.pages, &fonts, &opts).expect("export pdf");
    assert!(
        pdf_report.embedded_subset_fonts >= 1,
        "must embed at least one subset font stream, got {}",
        pdf_report.embedded_subset_fonts
    );

    let pdf_bytes = &pdf_report.pdf_bytes;
    let pdf_lossy = String::from_utf8_lossy(pdf_bytes);
    assert!(
        pdf_lossy.contains("/FontFile2"),
        "subset /FontFile2 missing"
    );
    assert!(pdf_lossy.contains("/ToUnicode"), "/ToUnicode CMap missing");
    assert!(
        pdf_lossy.contains("/Encoding /Identity-H"),
        "Identity-H Type0 encoding missing"
    );

    let summary = inspect_pdf_bytes(pdf_bytes).expect("inspect pdf");
    assert!(
        !summary.subset_font_tags.is_empty(),
        "expected 6-letter subset font tag (e.g. ABCDEF+...)"
    );
    for ch in hangul_text.chars() {
        assert!(
            summary.extracted_unicode_text.contains(ch),
            "Hangul char {:?} missing from /ToUnicode extracted text: {:?}",
            ch,
            summary.extracted_unicode_text
        );
    }
    for ch in latin_text.chars() {
        assert!(
            summary.extracted_unicode_text.contains(ch),
            "Latin char {:?} missing from /ToUnicode extracted text: {:?}",
            ch,
            summary.extracted_unicode_text
        );
    }

    let conf = validate_pdf_conformance(pdf_bytes, PdfConformanceProfile::Standard17);
    assert!(
        conf.is_conformant(),
        "exported PDF failed conformance checks: {:?}",
        conf.findings
    );
    assert!(conf.embedded_font_descriptors >= 1);
    assert!(conf.to_unicode_cmaps >= 1);
}

#[test]
fn pdf_embeds_distinct_regular_and_bold_hangul_subsets_from_ttc_when_present() {
    let ttc_path = std::path::Path::new("/System/Library/Fonts/AppleSDGothicNeo.ttc");
    let Ok(raw) = std::fs::read(ttc_path) else {
        // Non-macOS CI environment: deterministic synthetic TTF test above already covers subsetting + /ToUnicode.
        return;
    };
    let shared: Arc<[u8]> = Arc::from(raw);
    let db = InMemoryHangulFontDb {
        regular: Arc::clone(&shared),
        bold: Arc::clone(&shared),
        regular_index: 0,
        bold_index: 6,
    };

    let doc = DocxBuilder::new()
        .heading1("한글제목")
        .paragraph("한글본문내용")
        .build()
        .expect("build ttc hangul docx");

    let fonts = TrueTypeFontRegistry::from_shared_font_db(&db, ["AppleSDGothicNeo"]);
    let laid_out = doc
        .layout(&fonts, MarkupViewMode::AllMarkup)
        .expect("layout ttc docx");
    let opts = PdfExportOptions {
        compress_streams: true,
        font_embed_mode: PdfFontEmbedMode::HybridSubsetWithVectorFallback,
        ..PdfExportOptions::default()
    };
    let pdf_report =
        export_pages_to_pdf_with_report(&laid_out.pages, &fonts, &opts).expect("export ttc pdf");
    assert!(
        pdf_report.embedded_subset_fonts >= 2,
        "TTC Regular + Bold Hangul faces must embed as 2 distinct subset fonts, got {}",
        pdf_report.embedded_subset_fonts
    );

    let summary = inspect_pdf_bytes(&pdf_report.pdf_bytes).expect("inspect ttc pdf");
    assert!(
        summary.subset_font_tags.len() >= 2,
        "expected >=2 distinct subset font tags for TTC Regular + Bold, got {:?}",
        summary.subset_font_tags
    );
    for ch in "한글제목본문내용".chars() {
        assert!(
            summary.extracted_unicode_text.contains(ch),
            "Hangul char {:?} missing from TTC PDF /ToUnicode text: {:?}",
            ch,
            summary.extracted_unicode_text
        );
    }
}
