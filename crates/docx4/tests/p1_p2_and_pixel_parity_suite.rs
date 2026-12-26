// SPDX-License-Identifier: MIT OR Apache-2.0

use std::path::Path;
use std::sync::Arc;

use docx4::{
    CompatibilityMode, Docx, LayoutEngine, MarkupViewMode, MultiStoryContext, PagePixelRenderer,
    PdfExportOptions, PdfFontEmbedMode, RgbaPixmap, TrueTypeFontRegistry,
};
use docx4_layout::{DeterministicFontOracle, DrawCmd, PARA_CACHE_MAX_ENTRIES};
use docx4_model::{Block, InlineNode, Paragraph, Run, RunItem, RunProps};
use docx4_opc::build_zip_from_named_parts;
use docx4_render::rasterize_ttf_glyph;
use docx4_render::tile_pool::render_page_parallel_tiles;
use docx4_style::StyleSheet;
use docx4_units::PointTwip;
use docx4_xml::XmlLimits;

fn make_docx_package(
    extra_parts: &[(&str, &[u8])],
    doc_xml: &str,
    extra_rels: &str,
    extra_ct: &str,
) -> Vec<u8> {
    let ct = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  {}
</Types>"#,
        extra_ct
    );
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;
    let doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  {}
</Relationships>"#,
        extra_rels
    );

    let mut parts: Vec<(String, Vec<u8>, bool)> = vec![
        ("[Content_Types].xml".to_string(), ct.into_bytes(), true),
        (
            "_rels/.rels".to_string(),
            root_rels.as_bytes().to_vec(),
            true,
        ),
        (
            "word/document.xml".to_string(),
            doc_xml.as_bytes().to_vec(),
            true,
        ),
        (
            "word/_rels/document.xml.rels".to_string(),
            doc_rels.into_bytes(),
            true,
        ),
    ];
    for (name, bytes) in extra_parts {
        parts.push(((*name).to_string(), bytes.to_vec(), true));
    }
    build_zip_from_named_parts(&parts)
}

fn test_parse_hex_rgb(hex: &str) -> [u8; 3] {
    let h = hex.trim_start_matches('#');
    if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0);
        [r, g, b]
    } else {
        [0, 0, 0]
    }
}

fn load_test_fonts() -> TrueTypeFontRegistry {
    let repo_fonts = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.join("assets").join("fonts"));
    if let Some(dir) = repo_fonts {
        if dir.is_dir() {
            return TrueTypeFontRegistry::from_font_dir(&dir);
        }
    }
    TrueTypeFontRegistry::load_system_word_compatible_defaults()
}

#[test]
fn p1_core_typesetting_formatting_tables_and_multistory_parity() {
    let theme_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="ParityTheme">
  <a:themeElements>
    <a:clrScheme name="ParityColors">
      <a:dk1><a:srgbClr val="101820"/></a:dk1>
      <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:accent1><a:srgbClr val="D9381E"/></a:accent1>
    </a:clrScheme>
    <a:fontScheme name="ParityFonts">
      <a:majorFont><a:latin typeface="Carlito"/><a:ea typeface="Noto Sans KR"/></a:majorFont>
      <a:minorFont><a:latin typeface="Carlito"/><a:ea typeface="Noto Sans KR"/></a:minorFont>
    </a:fontScheme>
  </a:themeElements>
</a:theme>"#;

    let endnotes_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:endnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:endnote w:id="1"><w:p><w:r><w:t>Endnote alpha reference payload</w:t></w:r></w:p></w:endnote>
</w:endnotes>"#;

    let comments_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:comment w:id="7" w:author="Reviewer"><w:p><w:r><w:t>Verify pixel border rule</w:t></w:r></w:p></w:comment>
</w:comments>"#;

    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr>
        <w:pBdr><w:bottom w:val="single" w:sz="8" w:color="114488"/></w:pBdr>
        <w:shd w:val="clear" w:fill="F1F5F9"/>
        <w:tabs><w:tab w:val="right" w:leader="dot" w:pos="6480"/></w:tabs>
        <w:framePr w:dropCap="drop" w:lines="2" w:hSpace="100"/>
      </w:pPr>
      <w:commentRangeStart w:id="7"/>
      <w:r>
        <w:rPr>
          <w:color w:themeColor="accent1"/>
          <w:u w:val="double" w:color="0055AA"/>
          <w:highlight w:val="yellow"/>
          <w:spacing w:val="12"/>
          <w:w w:val="110"/>
        </w:rPr>
        <w:t>Chapter</w:t>
      </w:r>
      <w:commentRangeEnd w:id="7"/>
      <w:r><w:commentReference w:id="7"/><w:tab/><w:t>Page 1</w:t></w:r>
      <w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:t>TM</w:t></w:r>
      <w:r><w:endnoteReference w:id="1"/></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:bidi/></w:pPr>
      <w:r><w:t>مرحبا بالعالم internationalization</w:t></w:r>
    </w:p>
    <w:tbl>
      <w:tblPr>
        <w:tblBorders>
          <w:top w:val="none"/>
          <w:bottom w:val="none"/>
          <w:left w:val="none"/>
          <w:right w:val="none"/>
          <w:insideH w:val="none"/>
          <w:insideV w:val="none"/>
        </w:tblBorders>
      </w:tblPr>
      <w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>
      <w:tr>
        <w:tc>
          <w:tcPr><w:vMerge w:val="restart"/></w:tcPr>
          <w:p><w:r><w:t>Line1</w:t><w:br/><w:t>Line2</w:t><w:br/><w:t>Line3</w:t><w:br/><w:t>Line4</w:t></w:r></w:p>
        </w:tc>
        <w:tc>
          <w:tcPr>
            <w:tcBorders><w:bottom w:val="thick" w:sz="16" w:color="AA2244"/></w:tcBorders>
            <w:tcMar><w:left w:w="240" w:type="dxa"/></w:tcMar>
          </w:tcPr>
          <w:p><w:r><w:t>Outer</w:t></w:r></w:p>
          <w:tbl>
            <w:tblGrid><w:gridCol w:w="1800"/></w:tblGrid>
            <w:tr><w:tc><w:p><w:r><w:t>NestedCell</w:t></w:r></w:p></w:tc></w:tr>
          </w:tbl>
        </w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>
        <w:tc><w:p><w:r><w:t>Row2Right</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="1440" w:right="1800" w:bottom="1440" w:left="1440"/>
      <w:lnNumType w:countBy="1" w:start="1" w:distance="300" w:restart="newPage"/>
      <w:pgBorders w:offsetFrom="page"><w:top w:val="single" w:sz="8" w:space="24" w:color="223344"/></w:pgBorders>
    </w:sectPr>
  </w:body>
</w:document>"#;

    let pkg_bytes = make_docx_package(
        &[
            ("word/theme/theme1.xml", theme_xml),
            ("word/endnotes.xml", endnotes_xml),
            ("word/comments.xml", comments_xml),
        ],
        doc_xml,
        r#"<Relationship Id="rIdTheme" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>
           <Relationship Id="rIdEn" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes" Target="endnotes.xml"/>
           <Relationship Id="rIdCm" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/>"#,
        r#"<Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
           <Override PartName="/word/endnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml"/>
           <Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>"#,
    );

    let docx = Docx::open_bytes(&pkg_bytes).expect("open rich P1 docx");
    assert!(
        docx.warnings().is_empty(),
        "unexpected warnings: {:?}",
        docx.warnings()
    );

    let fonts = load_test_fonts();
    let mut stories = docx.build_multi_story_context(MarkupViewMode::AllMarkup);
    stories.auto_hyphenation = true;
    let mut engine = LayoutEngine::new(CompatibilityMode::Word2013PlusMode15);
    let res = engine.layout_document_with_stories(&docx.document, &docx.styles, &fonts, &stories);
    assert!(!res.pages.is_empty());

    let cmds = &res.pages[0].commands;
    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, DrawCmd::StrokeRect { rgba_hex, .. } if rgba_hex == "333333")),
        "hardcoded #333333 table StrokeRect must never appear on borderless tables"
    );
    assert!(
        cmds.iter().any(
            |c| matches!(c, DrawCmd::DrawGlyphCluster { color_hex, .. } if color_hex == "D9381E")
        ),
        "theme1.xml accent1 color must resolve to D9381E"
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, DrawCmd::FillRect { rgba_hex, .. } if rgba_hex == "FFFF00")),
        "yellow run highlight must emit FFFF00 FillRect"
    );
    assert!(
        cmds.iter()
            .any(|c| matches!(c, DrawCmd::DrawLine { rgba_hex, .. } if rgba_hex == "AA2244")),
        "explicit cell bottom border AA2244 must win over table insideH none"
    );
    let all_glyph_text: String = cmds
        .iter()
        .filter_map(|c| match c {
            DrawCmd::DrawGlyphCluster { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        all_glyph_text.contains("NestedCell"),
        "nested table inside cell must render"
    );
    assert!(
        all_glyph_text.contains("Endnote"),
        "endnotes.xml must render at document end"
    );
    assert!(
        all_glyph_text.contains("Reviewer"),
        "comments.xml margin callout must render in AllMarkup"
    );
}

#[test]
fn p1_incremental_enter_backspace_block_diff_and_bounded_caches() {
    let mut xml = String::with_capacity(120_000);
    xml.push_str(r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#);
    for i in 0..900 {
        let pb = if i > 0 && i % 150 == 0 {
            "<w:pageBreakBefore/>"
        } else {
            ""
        };
        xml.push_str(&format!(
            r#"<w:p><w:pPr>{}<w:spacing w:after="140" w:line="276" w:lineRule="auto"/></w:pPr><w:r><w:t>Article {:04}: Block-diff incremental pagination test across multi-page legal document paragraphs with Korean 한글 조판.</w:t></w:r></w:p>"#,
            pb, i
        ));
    }
    xml.push_str(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr></w:body></w:document>"#);

    let mut doc = docx4_model::parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap();
    let mut styles = StyleSheet::default();
    let stories = MultiStoryContext::default();
    let mut engine = LayoutEngine::default();

    let warm =
        engine.layout_document_incremental(&doc, &styles, &DeterministicFontOracle, &stories);
    assert!(warm.pages.len() >= 40);

    let mut inserted_p = Paragraph::default();
    inserted_p.inlines.push(InlineNode::Run(Run {
        attrs: Vec::new(),
        props: RunProps::default(),
        items: vec![RunItem::Text(
            "Enter-split inserted paragraph in middle of document".to_string(),
        )],
    }));
    inserted_p.recompute_summary_mask();
    doc.body.blocks.insert(450, Block::Paragraph(inserted_p));

    let after_enter =
        engine.layout_document_incremental(&doc, &styles, &DeterministicFontOracle, &stories);
    assert!(
        after_enter.reused_prefix_pages >= 15,
        "prefix reused={}",
        after_enter.reused_prefix_pages
    );
    assert!(
        after_enter.reused_suffix_pages >= 15,
        "suffix reused={}",
        after_enter.reused_suffix_pages
    );

    let mut cold_enter = LayoutEngine::default();
    let cold_res_enter =
        cold_enter.layout_document_with_stories(&doc, &styles, &DeterministicFontOracle, &stories);
    assert_eq!(after_enter.pages.len(), cold_res_enter.pages.len());
    for (pi, (inc_p, cold_p)) in after_enter
        .pages
        .iter()
        .zip(cold_res_enter.pages.iter())
        .enumerate()
    {
        assert_eq!(
            inc_p.as_ref(),
            cold_p,
            "Enter incremental mismatch on page {}",
            pi
        );
    }

    doc.body.blocks.remove(450);
    let after_backspace =
        engine.layout_document_incremental(&doc, &styles, &DeterministicFontOracle, &stories);
    assert!(after_backspace.reused_prefix_pages >= 15);
    assert!(after_backspace.reused_suffix_pages >= 15);

    let mut cold_bs = LayoutEngine::default();
    let cold_res_bs =
        cold_bs.layout_document_with_stories(&doc, &styles, &DeterministicFontOracle, &stories);
    assert_eq!(after_backspace.pages.len(), cold_res_bs.pages.len());
    for (pi, (inc_p, cold_p)) in after_backspace
        .pages
        .iter()
        .zip(cold_res_bs.pages.iter())
        .enumerate()
    {
        assert_eq!(
            inc_p.as_ref(),
            cold_p,
            "Backspace incremental mismatch on page {}",
            pi
        );
    }

    styles.doc_default_r.color_hex = Some("112233".to_string());
    let after_style_change =
        engine.layout_document_incremental(&doc, &styles, &DeterministicFontOracle, &stories);
    assert_eq!(
        after_style_change.reused_prefix_pages, 0,
        "style fingerprint change must invalidate snapshot"
    );
    assert!(engine.para_cache_len() <= PARA_CACHE_MAX_ENTRIES);
}

#[test]
fn p1_p2_warnings_cow_fields_and_default_subset_pdf() {
    assert_eq!(
        PdfExportOptions::default().font_embed_mode,
        PdfFontEmbedMode::HybridSubsetWithVectorFallback
    );

    let broken_styles = b"<w:styles><unclosed>";
    let clean_doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Hello Warning &amp; Subset PDF</w:t></w:r></w:p>
    <w:p><w:r><w:t>Second untouched COW block</w:t></w:r></w:p>
    <w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>
  </w:body>
</w:document>"#;
    let pkg = make_docx_package(
        &[("word/styles.xml", broken_styles)],
        clean_doc,
        r#"<Relationship Id="rIdSt" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
        r#"<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>"#,
    );
    let docx = Docx::open_reader_lenient(&pkg).expect("graceful open with style warning");
    assert!(
        docx.warnings().iter().any(|w| w.part == "word/styles.xml"),
        "expected word/styles.xml warning, got {:?}",
        docx.warnings()
    );

    let cow1 = docx.cow_document();
    let mut cow2 = cow1.clone();
    assert!(Arc::ptr_eq(&cow1.blocks, &cow2.blocks));
    if let Some(Block::Paragraph(p0)) = cow2.block_mut(0) {
        p0.props.present = true;
    }
    assert!(!Arc::ptr_eq(&cow1.blocks[0], &cow2.blocks[0]));
    assert!(
        Arc::ptr_eq(&cow1.blocks[1], &cow2.blocks[1]),
        "unmodified block 1 must remain zero-copy shared via Arc"
    );

    let fonts = load_test_fonts();
    let pdf_bytes = docx
        .export_pdf_bytes(&fonts, &PdfExportOptions::default())
        .expect("default subset PDF export");
    assert!(pdf_bytes.starts_with(b"%PDF-1."));
    if fonts.latin_regular.is_some() {
        let ascii = String::from_utf8_lossy(&pdf_bytes);
        assert!(
            ascii.contains("/FontFile2"),
            "default PdfExportOptions must embed subset TrueType /FontFile2 when TTF is loaded"
        );
    }
}

/// Uncached single-threaded replay helper used strictly to verify internal glyph-cache
/// determinism against `PagePixelRenderer` (NOT an external reference visual oracle;
/// external headless reference renderer visual parity is verified via `scripts/visual_parity_writer.py`).
fn uncached_direct_raster_determinism_check(
    page: &docx4_layout::PageDisplayList,
    dpi: u32,
    fonts: &TrueTypeFontRegistry,
) -> RgbaPixmap {
    use docx4_layout::FontMetricsProvider;
    let w_px = ((page.width_twip.0.max(1) as u64) * (dpi.max(1) as u64))
        .div_ceil(1440)
        .max(1) as u32;
    let h_px = ((page.height_twip.0.max(1) as u64) * (dpi.max(1) as u64))
        .div_ceil(1440)
        .max(1) as u32;
    let mut oracle = RgbaPixmap::new_solid(w_px, h_px, [255, 255, 255, 255]);

    for cmd in &page.commands {
        match cmd {
            DrawCmd::FillRect {
                x,
                y,
                w,
                h,
                rgba_hex,
            } => {
                let rgb = test_parse_hex_rgb(rgba_hex);
                let x0 = x.to_px_i32(dpi);
                let y0 = y.to_px_i32(dpi);
                let pw = ((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0;
                let ph = ((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0;
                oracle.fill_rect(x0, y0, pw.max(1), ph.max(1), [rgb[0], rgb[1], rgb[2], 255]);
            }
            DrawCmd::StrokeRect {
                x,
                y,
                w,
                h,
                stroke_twip,
                rgba_hex,
            } => {
                let rgb = test_parse_hex_rgb(rgba_hex);
                let x0 = x.to_px_i32(dpi);
                let y0 = y.to_px_i32(dpi);
                let pw = ((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0;
                let ph = ((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0;
                let th = stroke_twip.to_px_i32(dpi).max(1);
                oracle.stroke_rect(
                    x0,
                    y0,
                    pw.max(1),
                    ph.max(1),
                    th,
                    [rgb[0], rgb[1], rgb[2], 255],
                );
            }
            DrawCmd::FillRoundedRect {
                x,
                y,
                w,
                h,
                radius_twip,
                fill_hex,
                stroke_hex,
                stroke_twip,
            } => {
                let x0 = x.to_px_i32(dpi);
                let y0 = y.to_px_i32(dpi);
                let pw = (((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0).max(1);
                let ph = (((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0).max(1);
                let rad = radius_twip.to_px_i32(dpi).max(0);
                let fill_rgba = fill_hex.as_deref().map(|hx| {
                    let c = test_parse_hex_rgb(hx);
                    [c[0], c[1], c[2], 255]
                });
                let stroke_opt = stroke_hex.as_deref().map(|hx| {
                    let c = test_parse_hex_rgb(hx);
                    ([c[0], c[1], c[2], 255], stroke_twip.to_px_i32(dpi).max(1))
                });
                oracle.draw_rounded_rect(x0, y0, pw, ph, rad, fill_rgba, stroke_opt);
            }
            DrawCmd::DrawImage { x, y, w, h, image } => {
                let x0 = x.to_px_i32(dpi);
                let y0 = y.to_px_i32(dpi);
                let pw = (((x.0 + w.0) * (dpi as i32) + 720) / 1440 - x0).max(1);
                let ph = (((y.0 + h.0) * (dpi as i32) + 720) / 1440 - y0).max(1);
                oracle.blit_decoded_image(x0, y0, pw, ph, image);
            }
            DrawCmd::DrawLine {
                x0,
                y0,
                x1,
                y1,
                stroke_twip,
                rgba_hex,
            } => {
                let rgb = test_parse_hex_rgb(rgba_hex);
                let th = stroke_twip.to_px_i32(dpi).max(1);
                oracle.draw_line(
                    x0.to_px_i32(dpi),
                    y0.to_px_i32(dpi),
                    x1.to_px_i32(dpi),
                    y1.to_px_i32(dpi),
                    th,
                    [rgb[0], rgb[1], rgb[2], 255],
                );
            }
            DrawCmd::DrawGlyphCluster {
                font_family,
                size_hps,
                bold,
                italic,
                color_hex,
                x,
                baseline_y,
                text,
            } => {
                let rgb = test_parse_hex_rgb(color_hex);
                let mut pen_x_f = x.to_px_f64(dpi as f64) as f32;
                let base_y_px = baseline_y.to_px_f64(dpi as f64).floor() as i32;
                for ch in text.chars() {
                    let (ttf_opt, synth_italic) =
                        fonts.resolve_ttf_styled(font_family, *bold, *italic, ch);
                    if let Some(ttf) = ttf_opt {
                        let gid = ttf.glyph_id(ch);
                        if gid != 0 {
                            let ix = pen_x_f.floor() as i32;
                            let sub_q = (((pen_x_f - (ix as f32)) * 4.0).floor() as u8).min(3);
                            let mask = rasterize_ttf_glyph(
                                ttf,
                                gid,
                                *size_hps,
                                dpi,
                                synth_italic,
                                (sub_q as f32) * 0.25,
                            );
                            if mask.width > 0 && mask.height > 0 {
                                oracle.blit_alpha_mask(
                                    ix + mask.offset_x,
                                    base_y_px + mask.offset_y,
                                    mask.width,
                                    mask.height,
                                    &mask.alpha,
                                    rgb,
                                );
                            }
                        }
                        let adv = fonts.char_advance_styled_twip(
                            font_family,
                            *bold,
                            *italic,
                            ch,
                            *size_hps,
                        );
                        pen_x_f += adv.to_px_f64(dpi as f64) as f32;
                    }
                }
            }
            DrawCmd::FillPolygon { points, fill_hex } => {
                let pts_px: Vec<(f32, f32)> = points
                    .iter()
                    .map(|pt: &PointTwip| {
                        (
                            pt.x.to_px_f64(dpi as f64) as f32,
                            pt.y.to_px_f64(dpi as f64) as f32,
                        )
                    })
                    .collect();
                let rgb = test_parse_hex_rgb(fill_hex);
                oracle.fill_polygon_aa(&pts_px, [rgb[0], rgb[1], rgb[2], 255]);
            }
            DrawCmd::StrokePolyline {
                points,
                closed,
                stroke_twip,
                dash,
                rgba_hex,
            } => {
                let pts_px: Vec<(f32, f32)> = points
                    .iter()
                    .map(|pt: &PointTwip| {
                        (
                            pt.x.to_px_f64(dpi as f64) as f32,
                            pt.y.to_px_f64(dpi as f64) as f32,
                        )
                    })
                    .collect();
                let rgb = test_parse_hex_rgb(rgba_hex);
                let th = (stroke_twip.to_px_f64(dpi as f64) as f32).max(1.0);
                oracle.stroke_polyline_aa(
                    &pts_px,
                    *closed,
                    th,
                    *dash,
                    [rgb[0], rgb[1], rgb[2], 255],
                );
            }
        }
    }
    oracle
}

fn assert_zero_pixel_diff(a: &RgbaPixmap, b: &RgbaPixmap, label: &str) {
    assert_eq!(a.width, b.width, "{}: width mismatch", label);
    assert_eq!(a.height, b.height, "{}: height mismatch", label);
    assert_eq!(
        a.pixels.len(),
        b.pixels.len(),
        "{}: buffer len mismatch",
        label
    );
    let mut diff_pixels = 0usize;
    let mut max_delta = 0u8;
    for (pa, pb) in a
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.pixels.as_chunks::<4>().0.iter())
    {
        if pa != pb {
            diff_pixels += 1;
            for c in 0..4 {
                let d = pa[c].abs_diff(pb[c]);
                if d > max_delta {
                    max_delta = d;
                }
            }
        }
    }
    assert_eq!(
        diff_pixels, 0,
        "{}: expected 0 differing pixels (1:1 pixel parity), got {} differing pixels (max_channel_delta={})",
        label, diff_pixels, max_delta
    );
}

#[test]
fn internal_raster_determinism_cache_multithread_dirty_and_roundtrip() {
    let fonts = load_test_fonts();
    let mut built = Docx::builder()
        .header("Internal Determinism Verification (Cache, TilePool, Dirty Band, Round-Trip)")
        .page_x_of_y_footer("Page ")
        .heading1("1. Deterministic Pure-Rust Rasterization")
        .paragraph("Carlito 11pt body paragraph verifying bit-identical output across glyph cache, 4T/8T ParallelTilePool, dirty-band updates, and .docx round-trip.")
        .table(
            &[3000, 3000, 3000],
            &["Determinism Axis", "Expected Delta", "Scope"],
            &[
                vec!["Glyph-Cache vs Uncached Replay", "0 px / 0 LSB", "Internal"],
                vec!["Parallel Tile Pool (1T/4T/8T)", "0 px / 0 LSB", "Internal"],
                vec!["Dirty-Region & Round-Trip", "0 px / 0 LSB", "Internal"],
            ],
        )
        .build()
        .expect("build determinism fixture");
    let built_bytes = built.save_bytes().expect("save initial determinism bytes");

    let mut doc1 = Docx::open_bytes(&built_bytes).expect("open built fixture");
    let layout1 = doc1
        .layout(&fonts, MarkupViewMode::AllMarkup)
        .expect("layout built fixture");
    let page0 = &layout1.pages[0];

    let mut renderer = PagePixelRenderer::new();
    let pix_1t = renderer.render_page(page0, 150, &fonts);
    let pix_uncached = uncached_direct_raster_determinism_check(page0, 150, &fonts);
    assert_zero_pixel_diff(
        &pix_1t,
        &pix_uncached,
        "Internal 1T Cached vs Uncached Determinism",
    );

    let pix_4t = render_page_parallel_tiles(page0, 150, &fonts, 4);
    let pix_8t = render_page_parallel_tiles(page0, 150, &fonts, 8);
    assert_zero_pixel_diff(
        &pix_1t,
        &pix_4t,
        "Internal 1T vs 4T ParallelTilePool Determinism",
    );
    assert_zero_pixel_diff(
        &pix_1t,
        &pix_8t,
        "Internal 1T vs 8T ParallelTilePool Determinism",
    );

    let mut stale_base = pix_1t.clone();
    let row_bytes = (stale_base.width as usize) * 4;
    stale_base.pixels[(120 * row_bytes)..(360 * row_bytes)].fill(0);
    let pix_dirty = renderer.render_page_dirty_region(page0, &stale_base, 120, 360, 150, &fonts);
    assert_zero_pixel_diff(
        &pix_1t,
        &pix_dirty,
        "Internal 1T vs Dirty-Region Partial Determinism",
    );

    let saved_bytes = doc1.save_bytes().expect("lossless round-trip save");
    let doc2 = Docx::open_bytes(&saved_bytes).expect("re-open round-tripped docx");
    let layout2 = doc2
        .layout(&fonts, MarkupViewMode::AllMarkup)
        .expect("layout round-tripped docx");
    let pix_rt = renderer.render_page(&layout2.pages[0], 150, &fonts);
    assert_zero_pixel_diff(
        &pix_1t,
        &pix_rt,
        "Internal Original vs Round-Tripped .docx Determinism",
    );
}
