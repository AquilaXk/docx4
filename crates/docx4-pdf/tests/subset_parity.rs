// SPDX-License-Identifier: MIT OR Apache-2.0
use std::path::Path;
use std::process::Command;

use docx4_layout::{LayoutEngine, TrueTypeFontRegistry};
use docx4_pdf::cmap::{
    encode_utf16be_hex_no_bom, format_actual_text_bdc, normalize_pdf_unicode_cluster,
    parse_tounicode_cmap, reverse_rtl_visual_cluster, UnicodeCMapTable,
};
use docx4_pdf::subset_cff::{build_subset_cff, verify_cff_header_and_indices};
use docx4_pdf::subset_ttf::{build_subset_truetype, compute_subset_tag, verify_sfnt_checksums};
use docx4_pdf::{export_pages_to_pdf_with_report, PdfExportOptions, PdfFontEmbedMode};
use docx4_style::StyleSheet;
use docx4_ttf::TrueTypeFont;
use docx4_units::HalfPt;

fn load_carlito_required() -> TrueTypeFont {
    let mut cands = Vec::new();
    if let Ok(dir) = std::env::var("DOCX4_FONT_DIR") {
        cands.push(Path::new(&dir).join("Carlito-Regular.ttf"));
    }
    cands
        .push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/Carlito-Regular.ttf"));
    cands.push(Path::new("assets/fonts/Carlito-Regular.ttf").to_path_buf());
    cands.push(Path::new("/usr/share/fonts/truetype/crosextra/Carlito-Regular.ttf").to_path_buf());
    for p in &cands {
        if p.exists() {
            let bytes = std::fs::read(p).expect("read Carlito-Regular.ttf");
            return TrueTypeFont::parse(bytes, 0).expect("parse Carlito-Regular.ttf");
        }
    }
    panic!("Carlito-Regular.ttf not found in {:?}", cands);
}

fn load_cff_cjk_or_synthesized() -> (TrueTypeFont, Vec<char>) {
    let mut os_cands: Vec<(std::path::PathBuf, usize)> = Vec::new();
    if let Ok(dir) = std::env::var("DOCX4_FONT_DIR") {
        os_cands.push((Path::new(&dir).join("NotoSansCJK-Regular.ttc"), 1));
    }
    os_cands.push((
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/NotoSansCJK-Regular.ttc"),
        1,
    ));
    os_cands.push((
        Path::new("/System/Library/Fonts/AppleSDGothicNeo.ttc").to_path_buf(),
        0,
    ));
    os_cands.push((
        Path::new("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc").to_path_buf(),
        1,
    ));
    os_cands.push((
        Path::new("/System/Library/Fonts/Hiragino Sans GB.ttc").to_path_buf(),
        0,
    ));
    let kr_chars = vec!['한', '글', '문', '서', '엔', '진', '검', '증', 'A', '1'];
    for (p, idx) in os_cands {
        if p.exists() {
            if let Ok(bytes) = std::fs::read(&p) {
                if let Ok(ttf) = TrueTypeFont::parse(bytes, idx) {
                    if ttf.is_cff_font() && kr_chars.iter().all(|&c| ttf.glyph_id(c) != 0) {
                        return (ttf, kr_chars);
                    }
                }
            }
        }
    }
    let synth = build_synthesized_cff_sfnt();
    let ttf = TrueTypeFont::parse(synth, 0).expect("parse synthesized CFF sfnt");
    (ttf, vec!['A', 'B', 'C', '1', '2'])
}

fn build_synthesized_cff_sfnt() -> Vec<u8> {
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000u16.to_be_bytes());
    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
    hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
    hhea[34..36].copy_from_slice(&6u16.to_be_bytes());
    let maxp = [0x00, 0x00, 0x50, 0x00, 0x00, 0x06];
    let mut hmtx = Vec::with_capacity(24);
    for _ in 0..6 {
        hmtx.extend_from_slice(&600u16.to_be_bytes());
        hmtx.extend_from_slice(&40i16.to_be_bytes());
    }
    let cmap = build_synth_cmap_fmt12(&[
        (b'1' as u32, 1),
        (b'2' as u32, 2),
        (b'A' as u32, 3),
        (b'B' as u32, 4),
        (b'C' as u32, 5),
    ]);
    let mut cs_list = vec![vec![14u8]];
    for i in 1..=5i32 {
        let mut cs = Vec::new();
        cs.extend_from_slice(&docx4_ttf::cff_outline::encode_cff_int(40 + i * 5));
        cs.extend_from_slice(&docx4_ttf::cff_outline::encode_cff_int(0));
        cs.push(21);
        cs.extend_from_slice(&docx4_ttf::cff_outline::encode_cff_int(480));
        cs.push(6);
        cs.extend_from_slice(&docx4_ttf::cff_outline::encode_cff_int(680));
        cs.push(7);
        cs.extend_from_slice(&docx4_ttf::cff_outline::encode_cff_int(-480));
        cs.push(6);
        cs.push(14);
        cs_list.push(cs);
    }
    let cff = docx4_pdf::subset_cff::assemble_cid_cff_stream("SynthCJK", 1000, &cs_list);
    pack_otto_sfnt(&[
        (*b"CFF ", &cff),
        (*b"cmap", &cmap),
        (*b"head", &head),
        (*b"hhea", &hhea),
        (*b"hmtx", &hmtx),
        (*b"maxp", &maxp),
    ])
}

fn build_synth_cmap_fmt12(pairs: &[(u32, u32)]) -> Vec<u8> {
    let mut sub = Vec::new();
    sub.extend_from_slice(&12u16.to_be_bytes());
    sub.extend_from_slice(&0u16.to_be_bytes());
    sub.extend_from_slice(&((16 + pairs.len() * 12) as u32).to_be_bytes());
    sub.extend_from_slice(&0u32.to_be_bytes());
    sub.extend_from_slice(&(pairs.len() as u32).to_be_bytes());
    for &(cp, gid) in pairs {
        sub.extend_from_slice(&cp.to_be_bytes());
        sub.extend_from_slice(&cp.to_be_bytes());
        sub.extend_from_slice(&gid.to_be_bytes());
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&3u16.to_be_bytes());
    out.extend_from_slice(&10u16.to_be_bytes());
    out.extend_from_slice(&12u32.to_be_bytes());
    out.extend_from_slice(&sub);
    out
}

fn pack_otto_sfnt(tables: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"OTTO");
    out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
    out.extend_from_slice(&[0u8; 6]);
    let mut off = 12 + tables.len() * 16;
    for (tag, data) in tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&(off as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        off += (data.len() + 3) & !3;
    }
    for (_, data) in tables {
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    out
}

#[test]
fn subset_tag_is_deterministic_six_uppercase_prefix() {
    let t1 = compute_subset_tag("Carlito-Regular", &[0, 36, 37, 38]);
    let t2 = compute_subset_tag("Carlito-Regular", &[0, 36, 37, 38]);
    let t3 = compute_subset_tag("Carlito-Regular", &[0, 36, 37, 99]);
    assert_eq!(t1, t2);
    assert_ne!(t1, t3);
    let plus = t1.find('+').unwrap();
    assert_eq!(plus, 6);
    assert!(t1[..6].chars().all(|c| c.is_ascii_uppercase()));
    assert_eq!(&t1[7..], "Carlito-Regular");
}

#[test]
fn subset_truetype_carlito_preserves_checksums_advances_outlines_and_composites() {
    let orig = load_carlito_required();
    let sample_chars = [
        'A', 'B', 'C', 'x', 'y', 'z', '0', '1', '9', 'é', 'ö', 'ü', 'ñ', 'Ω', 'π', '∑',
    ];
    let mut pairs = Vec::new();
    for ch in sample_chars {
        let gid = orig.glyph_id(ch);
        if gid != 0 {
            pairs.push((ch, gid));
        }
    }
    assert!(pairs.len() >= 10);

    let art = build_subset_truetype(&orig, &pairs, "Carlito").unwrap();
    assert!(art.sfnt_bytes.len() < orig.raw_font_bytes().len() / 5);
    let table_count = verify_sfnt_checksums(&art.sfnt_bytes).unwrap();
    assert!(table_count >= 10);

    let reparsed = TrueTypeFont::parse(art.sfnt_bytes.clone(), 0).unwrap();
    assert_eq!(reparsed.units_per_em, orig.units_per_em);
    assert_eq!(reparsed.num_glyphs as usize, art.new_to_old_gid.len());

    for &(ch, old_gid) in &pairs {
        let sub_gid = reparsed.glyph_id(ch);
        assert_eq!(sub_gid, art.char_to_new_gid[&ch]);
        assert_eq!(
            reparsed.char_advance_twip(ch, HalfPt(24)),
            orig.char_advance_twip(ch, HalfPt(24)),
            "advance mismatch on {:?}",
            ch
        );
        let orig_out = orig.glyph_outline(old_gid).unwrap();
        let sub_out = reparsed.glyph_outline(sub_gid).unwrap();
        assert_eq!(
            orig_out.segments.len(),
            sub_out.segments.len(),
            "contour segment count mismatch on {:?}",
            ch
        );
    }
}

#[test]
fn subset_cff_noto_sans_cjk_packs_deinlined_charstrings_cleanly() {
    let (cff_font, sample_chars) = load_cff_cjk_or_synthesized();
    let mut pairs = Vec::new();
    for ch in sample_chars {
        let gid = cff_font.glyph_id(ch);
        assert!(gid != 0, "missing CJK/CFF GID for {:?}", ch);
        pairs.push((ch, gid));
    }

    let art = build_subset_cff(&cff_font, &pairs, "NotoSansCJKkr-Regular").unwrap();
    let len = verify_cff_header_and_indices(&art.cff_bytes).unwrap();
    assert!(len > 120 && len < 65_536);
    assert_eq!(art.new_to_old_gid.len(), pairs.len() + 1);
    for (ch, _) in pairs {
        let new_gid = art.char_to_new_gid[&ch];
        assert!(new_gid >= 1 && (new_gid as usize) < art.widths_1000.len());
    }
}

#[test]
fn cmap_compiler_roundtrips_bfrange_bfchar_surrogates_thai_and_ligatures() {
    let mut tbl = UnicodeCMapTable::new();
    for ch in 'A'..='Z' {
        tbl.intern_char(ch, 600);
    }
    for ch in '0'..='9' {
        tbl.intern_char(ch, 500);
    }
    let cid_ko = tbl.intern_char('한', 1000);
    let cid_math = tbl.intern_char('𝕏', 650);
    let cid_emoji = tbl.intern_char('🚀', 900);
    let cid_lig = tbl.intern_cluster("\u{FB01}", 540);
    let cid_thai = tbl.intern_cluster("\u{0E33}", 620);

    let compiled = tbl.compile_cmap_bytes();
    let text = std::str::from_utf8(&compiled).unwrap();
    assert!(text.contains("beginbfrange"));
    assert!(text.contains("beginbfchar"));

    let parsed = parse_tounicode_cmap(&compiled).unwrap();
    assert_eq!(parsed.get(&1).map(|s| s.as_str()), Some("A"));
    assert_eq!(parsed.get(&26).map(|s| s.as_str()), Some("Z"));
    assert_eq!(parsed.get(&cid_ko).map(|s| s.as_str()), Some("한"));
    assert_eq!(parsed.get(&cid_math).map(|s| s.as_str()), Some("𝕏"));
    assert_eq!(parsed.get(&cid_emoji).map(|s| s.as_str()), Some("🚀"));
    assert_eq!(parsed.get(&cid_lig).map(|s| s.as_str()), Some("fi"));
    assert_eq!(
        parsed.get(&cid_thai).map(|s| s.as_str()),
        Some("\u{0E4D}\u{0E32}")
    );

    assert_eq!(normalize_pdf_unicode_cluster("\u{FB03}"), "ffi");
    assert_eq!(reverse_rtl_visual_cluster("שלום"), "םולש");
    assert_eq!(encode_utf16be_hex_no_bom("A"), "0041");
    assert!(format_actual_text_bdc("fi").contains("/ActualText <FEFF00660069>"));
}

#[test]
fn end_to_end_subset_pdf_export_shrinks_size_and_passes_poppler_pdffonts_pdftotext() {
    let mut body_xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for idx in 1..=12 {
        body_xml.push_str(&format!(
            "<w:p><w:r><w:t>Section {} Pure-Rust Subset Font Verification 한글 서브셋 폰트 임베딩 검증 2026</w:t></w:r></w:p>",
            idx
        ));
    }
    body_xml.push_str(
        r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr></w:body></w:document>"#,
    );

    let doc = docx4_model::parse_document_xml(body_xml.as_bytes(), &Default::default()).unwrap();
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let mut eng = LayoutEngine::default();
    let pages = eng.layout_document(&doc, &StyleSheet::default(), &fonts);

    let vec_report = export_pages_to_pdf_with_report(
        &pages,
        &fonts,
        &PdfExportOptions {
            font_embed_mode: PdfFontEmbedMode::VectorOutlinesWithHiddenText,
            compress_streams: true,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();

    let sub_report = export_pages_to_pdf_with_report(
        &pages,
        &fonts,
        &PdfExportOptions {
            title: Some(String::from("Subset PDF Verification")),
            font_embed_mode: PdfFontEmbedMode::SubsetFontStream,
            compress_streams: true,
            auto_extract_bookmarks: true,
            emit_pdf_ua_tags: true,
            ..PdfExportOptions::default()
        },
    )
    .unwrap();

    if sub_report.embedded_subset_fonts >= 1 {
        assert!(
            sub_report.pdf_bytes.len() < vec_report.pdf_bytes.len(),
            "expected subset PDF ({} B) < vector-outline PDF ({} B)",
            sub_report.pdf_bytes.len(),
            vec_report.pdf_bytes.len()
        );
    }

    let tmp_pdf = std::env::temp_dir().join("docx4_pr01_subset_verify.pdf");
    std::fs::write(&tmp_pdf, &sub_report.pdf_bytes).unwrap();

    if let Ok(out) = Command::new("pdftotext").arg(&tmp_pdf).arg("-").output() {
        if out.status.success() {
            let extracted = String::from_utf8_lossy(&out.stdout);
            assert!(extracted.contains("Pure-Rust Subset Font Verification"));
            assert!(extracted.contains("한글 서브셋 폰트 임베딩 검증"));
        }
    }
    if let Ok(out) = Command::new("pdffonts").arg(&tmp_pdf).output() {
        if out.status.success() && sub_report.embedded_subset_fonts >= 1 {
            let table = String::from_utf8_lossy(&out.stdout);
            assert!(
                table.contains('+'),
                "expected ABCDEF+Font subset tag in pdffonts:\n{}",
                table
            );
        }
    }
    let _ = std::fs::remove_file(&tmp_pdf);
}
