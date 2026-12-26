// SPDX-License-Identifier: MIT OR Apache-2.0
//! Direct bridge from `[MS-DOC]` `DocBinDocument` to `docx4_opc::OpcPackage` (`.docx` ZIP bytes)
//! and `docx4_model::WordDocument` AST, plus `[MS-CFB]`/`.doc` binary synthesizer.

use crate::bookmarks_fields_shapes::{
    parse_word_field_instruction, DocBookmark, DocFieldKind, DocShapeMetadata,
};
use crate::cfb::build_cfb_v3_container;
use crate::crypto_rc4::{
    apply_office97_rc4_stream, apply_word_xor_stream, build_office97_rc4_verifier,
    derive_office97_rc4_base_key, derive_word_xor_obfuscation_array,
};
use crate::fkp_styles_lists::{nfc_to_wml_num_fmt, DocListOverride, DocStyleEntry};
use crate::office_art_summary::{build_summary_information_stream, ExtractedBlipMedia};
use crate::piece_table::build_single_utf16_clx;
use crate::sprm::{DocChpProps, DocSepProps};
use crate::sprm_extended::DocBorderBox;
use crate::tables_notes_fields::{DocBlock, DocInline, DocNoteItem, DocParagraph, DocTable};
use crate::DocBinDocument;
use docx4_opc::{build_zip_from_named_parts, OpcPackage};

struct ZipOutEntry {
    name: String,
    data: Vec<u8>,
    compress: bool,
}

struct BridgeEmitCtx<'a> {
    fonts: &'a [String],
    styles: &'a [DocStyleEntry],
    bookmarks: &'a [DocBookmark],
    shapes: &'a [DocShapeMetadata],
    blips: &'a [ExtractedBlipMedia],
    hyper_links: Vec<String>,
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\u{FFFE}' | '\u{FFFF}' => {}
            c if (c as u32) >= 0x20 || matches!(c, '\t' | '\n' | '\r') => out.push(c),
            _ => {}
        }
    }
    out
}

/// Converts a parsed `DocBinDocument` into a validated OOXML `.docx` ZIP byte buffer.
pub(crate) fn build_docx_bytes_from_docbin(
    doc: &DocBinDocument,
) -> Result<Vec<u8>, crate::DocBinError> {
    build_docx_bytes_from_docbin_inner(doc).map_err(crate::DocBinError::Bridge)
}

fn build_docx_bytes_from_docbin_inner(doc: &DocBinDocument) -> Result<Vec<u8>, String> {
    let mut entries: Vec<ZipOutEntry> = Vec::new();
    let mut doc_rels = vec![
        (
            "rIdStyles".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles"
                .to_string(),
            "styles.xml".to_string(),
            false,
        ),
        (
            "rIdSettings".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings"
                .to_string(),
            "settings.xml".to_string(),
            false,
        ),
    ];
    let mut ct_overrides = vec![
        (
            "/word/document.xml".to_string(),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
                .to_string(),
        ),
        (
            "/word/styles.xml".to_string(),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml".to_string(),
        ),
        (
            "/word/settings.xml".to_string(),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"
                .to_string(),
        ),
        (
            "/docProps/core.xml".to_string(),
            "application/vnd.openxmlformats-package.core-properties+xml".to_string(),
        ),
    ];

    append_optional_parts(doc, &mut entries, &mut doc_rels, &mut ct_overrides);
    let hdr_ftr_flags =
        append_header_footer_parts(doc, &mut entries, &mut doc_rels, &mut ct_overrides);
    append_blip_media_parts(&doc.blips, &mut entries, &mut doc_rels);

    let mut ctx = BridgeEmitCtx {
        fonts: &doc.fonts,
        styles: &doc.styles,
        bookmarks: &doc.bookmarks,
        shapes: &doc.shapes,
        blips: &doc.blips,
        hyper_links: Vec::new(),
    };
    let body_xml = emit_main_document_xml(doc, hdr_ftr_flags, &mut ctx);

    for (idx, url) in ctx.hyper_links.iter().enumerate() {
        doc_rels.push((
            format!("rIdLink{}", idx + 1),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"
                .to_string(),
            url.clone(),
            true,
        ));
    }

    append_core_package_parts(doc, body_xml, &ct_overrides, &doc_rels, &mut entries);
    let tuple_parts: Vec<(String, Vec<u8>, bool)> = entries
        .into_iter()
        .map(|e| (e.name, e.data, e.compress))
        .collect();
    let zip_bytes = build_zip_from_named_parts(&tuple_parts);
    let _verified = OpcPackage::open(&zip_bytes, &docx4_opc::PackageLimits::default())
        .map_err(|e| format!("bridge OPC validation failed: {:?}", e))?;
    Ok(zip_bytes)
}

#[derive(Clone, Copy, Default)]
struct HeaderFooterFlags {
    has_default_hdr: bool,
    has_default_ftr: bool,
    has_first_hdr: bool,
    has_first_ftr: bool,
    has_even_hdr: bool,
    has_even_ftr: bool,
}

fn append_optional_parts(
    doc: &DocBinDocument,
    entries: &mut Vec<ZipOutEntry>,
    doc_rels: &mut Vec<(String, String, String, bool)>,
    ct_overrides: &mut Vec<(String, String)>,
) {
    if !doc.lists.is_empty() {
        ct_overrides.push((
            "/word/numbering.xml".to_string(),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"
                .to_string(),
        ));
        doc_rels.push((
            "rIdNumbering".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering"
                .to_string(),
            "numbering.xml".to_string(),
            false,
        ));
        entries.push(ZipOutEntry {
            name: "word/numbering.xml".to_string(),
            data: emit_numbering_xml(&doc.lists).into_bytes(),
            compress: true,
        });
    }
    if !doc.stories.footnotes.is_empty() {
        ct_overrides.push((
            "/word/footnotes.xml".to_string(),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"
                .to_string(),
        ));
        doc_rels.push((
            "rIdFootnotes".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes"
                .to_string(),
            "footnotes.xml".to_string(),
            false,
        ));
        entries.push(ZipOutEntry {
            name: "word/footnotes.xml".to_string(),
            data: emit_notes_xml("footnotes", "footnote", &doc.stories.footnotes, &doc.fonts)
                .into_bytes(),
            compress: true,
        });
    }
    if !doc.stories.endnotes.is_empty() {
        ct_overrides.push((
            "/word/endnotes.xml".to_string(),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml"
                .to_string(),
        ));
        doc_rels.push((
            "rIdEndnotes".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes"
                .to_string(),
            "endnotes.xml".to_string(),
            false,
        ));
        entries.push(ZipOutEntry {
            name: "word/endnotes.xml".to_string(),
            data: emit_notes_xml("endnotes", "endnote", &doc.stories.endnotes, &doc.fonts)
                .into_bytes(),
            compress: true,
        });
    }
    if !doc.stories.comments.is_empty() {
        ct_overrides.push((
            "/word/comments.xml".to_string(),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"
                .to_string(),
        ));
        doc_rels.push((
            "rIdComments".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments"
                .to_string(),
            "comments.xml".to_string(),
            false,
        ));
        entries.push(ZipOutEntry {
            name: "word/comments.xml".to_string(),
            data: emit_comments_xml(&doc.stories.comments, &doc.fonts).into_bytes(),
            compress: true,
        });
    }
}

fn append_header_footer_parts(
    doc: &DocBinDocument,
    entries: &mut Vec<ZipOutEntry>,
    doc_rels: &mut Vec<(String, String, String, bool)>,
    ct_overrides: &mut Vec<(String, String)>,
) -> HeaderFooterFlags {
    let mut flags = HeaderFooterFlags::default();
    type HeaderFooterSpec<'a> = (&'a [DocBlock], &'a str, &'a str, &'a str, &'a str, &'a str);
    let specs: [HeaderFooterSpec<'_>; 6] = [
        (
            &doc.stories.header_blocks,
            "hdr",
            "header1.xml",
            "rIdHeader1",
            "header",
            "default",
        ),
        (
            &doc.stories.footer_blocks,
            "ftr",
            "footer1.xml",
            "rIdFooter1",
            "footer",
            "default",
        ),
        (
            &doc.stories.first_header_blocks,
            "hdr",
            "header2.xml",
            "rIdHeaderFirst",
            "header",
            "first",
        ),
        (
            &doc.stories.first_footer_blocks,
            "ftr",
            "footer2.xml",
            "rIdFooterFirst",
            "footer",
            "first",
        ),
        (
            &doc.stories.even_header_blocks,
            "hdr",
            "header3.xml",
            "rIdHeaderEven",
            "header",
            "even",
        ),
        (
            &doc.stories.even_footer_blocks,
            "ftr",
            "footer3.xml",
            "rIdFooterEven",
            "footer",
            "even",
        ),
    ];
    for (idx, &(blks, tag, fname, rid, kind, _slot)) in specs.iter().enumerate() {
        if blks.is_empty() {
            continue;
        }
        match idx {
            0 => flags.has_default_hdr = true,
            1 => flags.has_default_ftr = true,
            2 => flags.has_first_hdr = true,
            3 => flags.has_first_ftr = true,
            4 => flags.has_even_hdr = true,
            _ => flags.has_even_ftr = true,
        }
        ct_overrides.push((
            format!("/word/{}", fname),
            format!(
                "application/vnd.openxmlformats-officedocument.wordprocessingml.{}+xml",
                kind
            ),
        ));
        doc_rels.push((
            rid.to_string(),
            format!(
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/{}",
                kind
            ),
            fname.to_string(),
            false,
        ));
        entries.push(ZipOutEntry {
            name: format!("word/{}", fname),
            data: emit_hdr_ftr_xml(tag, blks, &doc.fonts).into_bytes(),
            compress: true,
        });
    }
    flags
}

fn append_blip_media_parts(
    blips: &[ExtractedBlipMedia],
    entries: &mut Vec<ZipOutEntry>,
    doc_rels: &mut Vec<(String, String, String, bool)>,
) {
    for blip in blips {
        let rel_id = format!("rIdImg{}", blip.index);
        let target = format!("media/image{}.{}", blip.index, blip.extension);
        doc_rels.push((
            rel_id,
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image".to_string(),
            target.clone(),
            false,
        ));
        entries.push(ZipOutEntry {
            name: format!("word/{}", target),
            data: blip.bytes.clone(),
            compress: false,
        });
    }
}

fn append_core_package_parts(
    doc: &DocBinDocument,
    body_xml: String,
    ct_overrides: &[(String, String)],
    doc_rels: &[(String, String, String, bool)],
    entries: &mut Vec<ZipOutEntry>,
) {
    entries.push(ZipOutEntry {
        name: "[Content_Types].xml".to_string(),
        data: emit_content_types(ct_overrides, &doc.blips).into_bytes(),
        compress: true,
    });
    entries.push(ZipOutEntry {
        name: "_rels/.rels".to_string(),
        data: br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
</Relationships>"#
            .to_vec(),
        compress: true,
    });
    entries.push(ZipOutEntry {
        name: "word/_rels/document.xml.rels".to_string(),
        data: emit_rels_xml(doc_rels).into_bytes(),
        compress: true,
    });
    entries.push(ZipOutEntry {
        name: "word/document.xml".to_string(),
        data: body_xml.into_bytes(),
        compress: true,
    });
    entries.push(ZipOutEntry {
        name: "word/styles.xml".to_string(),
        data: emit_styles_xml(&doc.styles, &doc.fonts, doc.default_ftc_ascii).into_bytes(),
        compress: true,
    });
    entries.push(ZipOutEntry {
        name: "word/settings.xml".to_string(),
        data: emit_settings_xml(doc).into_bytes(),
        compress: true,
    });
    entries.push(ZipOutEntry {
        name: "docProps/core.xml".to_string(),
        data: emit_core_props_xml(doc).into_bytes(),
        compress: true,
    });
}

fn emit_settings_xml(doc: &DocBinDocument) -> String {
    // Emit children in exact ECMA-376 Part 1 §17.15.1.78 CT_Settings xsd:sequence order:
    // zoom -> trackRevisions -> defaultTabStop -> evenAndOddHeaders -> compat.
    let tab_w = doc.dop.default_tab_width_twip.max(20);
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\n",
    );
    if doc.dop.zoom_percent != 100 && (10..=500).contains(&doc.dop.zoom_percent) {
        s.push_str(&format!(
            "  <w:zoom w:percent=\"{}\"/>\n",
            doc.dop.zoom_percent
        ));
    }
    if doc.dop.track_revisions {
        s.push_str("  <w:trackRevisions/>\n");
    }
    s.push_str(&format!("  <w:defaultTabStop w:val=\"{}\"/>\n", tab_w));
    if doc.dop.facing_pages
        || !doc.stories.even_header_blocks.is_empty()
        || !doc.stories.even_footer_blocks.is_empty()
    {
        s.push_str("  <w:evenAndOddHeaders/>\n");
    }
    s.push_str("  <w:compat>\n    <w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"11\"/>\n  </w:compat>\n</w:settings>");
    s
}

fn emit_content_types(overrides: &[(String, String)], blips: &[ExtractedBlipMedia]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n  <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n  <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n  <Default Extension=\"png\" ContentType=\"image/png\"/>\n  <Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\n  <Default Extension=\"bmp\" ContentType=\"image/bmp\"/>\n  <Default Extension=\"emf\" ContentType=\"image/x-emf\"/>\n  <Default Extension=\"wmf\" ContentType=\"image/x-wmf\"/>\n",
    );
    if blips.iter().any(|b| b.extension == "pict") {
        s.push_str("  <Default Extension=\"pict\" ContentType=\"image/pict\"/>\n");
    }
    for (part, mime) in overrides {
        s.push_str(&format!(
            "  <Override PartName=\"{}\" ContentType=\"{}\"/>\n",
            xml_escape(part),
            xml_escape(mime)
        ));
    }
    s.push_str("</Types>");
    s
}

fn emit_rels_xml(rels: &[(String, String, String, bool)]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n",
    );
    for (id, ty, target, ext) in rels {
        let mode = if *ext { " TargetMode=\"External\"" } else { "" };
        s.push_str(&format!(
            "  <Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{}/>\n",
            xml_escape(id),
            xml_escape(ty),
            xml_escape(target),
            mode
        ));
    }
    s.push_str("</Relationships>");
    s
}

fn emit_core_props_xml(doc: &DocBinDocument) -> String {
    let title = doc.summary.title.as_deref().unwrap_or("");
    let author = doc.summary.author.as_deref().unwrap_or("");
    let subject = doc.summary.subject.as_deref().unwrap_or("");
    let keywords = doc.summary.keywords.as_deref().unwrap_or("");
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n  <dc:title>{}</dc:title>\n  <dc:subject>{}</dc:subject>\n  <dc:creator>{}</dc:creator>\n  <cp:keywords>{}</cp:keywords>\n",
        xml_escape(title),
        xml_escape(subject),
        xml_escape(author),
        xml_escape(keywords)
    );
    if let Some(created) = &doc.summary.created_iso {
        s.push_str(&format!(
            "  <dcterms:created xsi:type=\"dcterms:W3CDTF\">{}</dcterms:created>\n",
            xml_escape(created)
        ));
    }
    if let Some(modified) = &doc.summary.modified_iso {
        s.push_str(&format!(
            "  <dcterms:modified xsi:type=\"dcterms:W3CDTF\">{}</dcterms:modified>\n",
            xml_escape(modified)
        ));
    }
    s.push_str("</cp:coreProperties>");
    s
}

fn emit_styles_xml(
    styles: &[DocStyleEntry],
    fonts: &[String],
    default_ftc_ascii: Option<u16>,
) -> String {
    let normal_entry = styles.iter().find(|st| st.wml_style_id == "Normal");
    let mut normal_chp = DocChpProps::default();
    let mut normal_pap = crate::sprm::DocPapProps::default();
    if let Some(n) = normal_entry {
        normal_chp.apply_grpprl(&n.chp_grpprl);
        normal_pap.apply_grpprl(&n.pap_grpprl);
    }
    let default_font = normal_chp
        .ftc_ascii
        .and_then(|i| fonts.get(i as usize))
        .or_else(|| default_ftc_ascii.and_then(|i| fonts.get(i as usize)))
        .or_else(|| fonts.first())
        .map(|f| f.as_str())
        .unwrap_or("Times New Roman");
    let default_sz = if normal_chp.font_size_half_pt > 0 {
        normal_chp.font_size_half_pt
    } else {
        20
    };
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\n  <w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{0}\" w:hAnsi=\"{0}\" w:cs=\"{0}\"/><w:sz w:val=\"{1}\"/><w:szCs w:val=\"{1}\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr/></w:pPrDefault></w:docDefaults>\n",
        xml_escape(default_font),
        default_sz
    );
    s.push_str("  <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/>");
    let normal_ppr = build_style_ppr_xml(&normal_pap);
    if !normal_ppr.is_empty() {
        s.push_str(&format!("<w:pPr>{}</w:pPr>", normal_ppr));
    }
    s.push_str(&emit_rpr_xml(&normal_chp, fonts));
    s.push_str("</w:style>\n");
    for st in styles {
        if st.wml_style_id == "Normal" {
            continue;
        }
        let stype = if st.is_paragraph_style {
            "paragraph"
        } else {
            "character"
        };
        s.push_str(&format!(
            "  <w:style w:type=\"{}\" w:styleId=\"{}\"><w:name w:val=\"{}\"/>",
            stype,
            xml_escape(&st.wml_style_id),
            xml_escape(&st.name)
        ));
        if let Some(base_id) = st
            .base_istd
            .and_then(|bi| styles.iter().find(|x| x.istd == bi))
            .map(|x| x.wml_style_id.as_str())
        {
            if base_id != st.wml_style_id {
                s.push_str(&format!("<w:basedOn w:val=\"{}\"/>", xml_escape(base_id)));
            }
        }
        if st.is_paragraph_style && !st.pap_grpprl.is_empty() {
            let mut pap = crate::sprm::DocPapProps::default();
            pap.apply_grpprl(&st.pap_grpprl);
            let ppr = build_style_ppr_xml(&pap);
            if !ppr.is_empty() {
                s.push_str(&format!("<w:pPr>{}</w:pPr>", ppr));
            }
        }
        let mut chp = DocChpProps::default();
        chp.apply_grpprl(&st.chp_grpprl);
        s.push_str(&emit_rpr_xml(&chp, fonts));
        s.push_str("</w:style>\n");
    }
    s.push_str("</w:styles>");
    s
}

fn build_style_ppr_xml(pap: &crate::sprm::DocPapProps) -> String {
    let mut ppr = String::new();
    if pap.keep_next {
        ppr.push_str("<w:keepNext/>");
    }
    if pap.keep_lines {
        ppr.push_str("<w:keepLines/>");
    }
    if pap.contextual_spacing {
        ppr.push_str("<w:contextualSpacing/>");
    }
    if pap.dya_before > 0
        || pap.dya_after > 0
        || pap.dya_before_set
        || pap.dya_after_set
        || pap.dya_line.is_some()
    {
        ppr.push_str("<w:spacing");
        if pap.dya_before > 0 || pap.dya_before_set {
            ppr.push_str(&format!(" w:before=\"{}\"", pap.dya_before));
        }
        if pap.dya_after > 0 || pap.dya_after_set {
            ppr.push_str(&format!(" w:after=\"{}\"", pap.dya_after));
        }
        if let Some((line, mult)) = pap.dya_line {
            let rule = if mult {
                "auto"
            } else if line < 0 {
                "exact"
            } else {
                "atLeast"
            };
            ppr.push_str(&format!(
                " w:line=\"{}\" w:lineRule=\"{}\"",
                line.unsigned_abs(),
                rule
            ));
        }
        ppr.push_str("/>");
    }
    if pap.dxa_left != 0 || pap.dxa_right != 0 || pap.dxa_first_line != 0 {
        ppr.push_str("<w:ind");
        if pap.dxa_left != 0 {
            ppr.push_str(&format!(" w:left=\"{}\"", pap.dxa_left));
        }
        if pap.dxa_right != 0 {
            ppr.push_str(&format!(" w:right=\"{}\"", pap.dxa_right));
        }
        if pap.dxa_first_line > 0 {
            ppr.push_str(&format!(" w:firstLine=\"{}\"", pap.dxa_first_line));
        } else if pap.dxa_first_line < 0 {
            ppr.push_str(&format!(" w:hanging=\"{}\"", -pap.dxa_first_line));
        }
        ppr.push_str("/>");
    }
    if pap.jc != 0 {
        let jc = match pap.jc {
            1 => "center",
            2 => "right",
            3 | 4 => "both",
            _ => "left",
        };
        ppr.push_str(&format!("<w:jc w:val=\"{}\"/>", jc));
    }
    ppr
}

fn emit_numbering_xml(lists: &[DocListOverride]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\n",
    );
    for (idx, lfo) in lists.iter().enumerate() {
        s.push_str(&format!("  <w:abstractNum w:abstractNumId=\"{}\">\n", idx));
        for (lv_i, lvl) in lfo.levels.iter().enumerate().take(9) {
            let fmt = nfc_to_wml_num_fmt(lvl.nfc);
            let suff = if lvl.suffix != "tab" {
                format!("<w:suff w:val=\"{}\"/>", lvl.suffix)
            } else {
                String::new()
            };
            s.push_str(&format!(
                "    <w:lvl w:ilvl=\"{}\"><w:start w:val=\"{}\"/><w:numFmt w:val=\"{}\"/>{}<w:lvlText w:val=\"{}\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"{}\"/></w:pPr></w:lvl>\n",
                lv_i,
                lvl.start_at.max(1),
                fmt,
                suff,
                xml_escape(&lvl.text_pattern),
                lvl.dxa_left.max(0),
                lvl.dxa_hanging.max(0)
            ));
        }
        s.push_str("  </w:abstractNum>\n");
    }
    for (idx, lfo) in lists.iter().enumerate() {
        s.push_str(&format!(
            "  <w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{}\"/></w:num>\n",
            lfo.ilfo, idx
        ));
    }
    s.push_str("</w:numbering>");
    s
}

fn emit_notes_xml(
    root_tag: &str,
    item_tag: &str,
    notes: &[DocNoteItem],
    fonts: &[String],
) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:{} xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\n",
        root_tag
    );
    let mut ctx = BridgeEmitCtx {
        fonts,
        styles: &[],
        bookmarks: &[],
        shapes: &[],
        blips: &[],
        hyper_links: Vec::new(),
    };
    for n in notes {
        s.push_str(&format!("  <w:{} w:id=\"{}\">\n", item_tag, n.id));
        for b in &n.blocks {
            emit_block_xml(&mut s, b, &mut ctx);
        }
        s.push_str(&format!("  </w:{}>\n", item_tag));
    }
    s.push_str(&format!("</w:{}>", root_tag));
    s
}

fn emit_comments_xml(comments: &[DocNoteItem], fonts: &[String]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:comments xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\n",
    );
    let mut ctx = BridgeEmitCtx {
        fonts,
        styles: &[],
        bookmarks: &[],
        shapes: &[],
        blips: &[],
        hyper_links: Vec::new(),
    };
    for c in comments {
        let author = c.author.as_deref().unwrap_or("Reviewer");
        s.push_str(&format!(
            "  <w:comment w:id=\"{}\" w:author=\"{}\">\n",
            c.id,
            xml_escape(author)
        ));
        for b in &c.blocks {
            emit_block_xml(&mut s, b, &mut ctx);
        }
        s.push_str("  </w:comment>\n");
    }
    s.push_str("</w:comments>");
    s
}

fn emit_hdr_ftr_xml(tag: &str, blocks: &[DocBlock], fonts: &[String]) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:{} xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\n",
        tag
    );
    let mut ctx = BridgeEmitCtx {
        fonts,
        styles: &[],
        bookmarks: &[],
        shapes: &[],
        blips: &[],
        hyper_links: Vec::new(),
    };
    for b in blocks {
        emit_block_xml(&mut s, b, &mut ctx);
    }
    s.push_str(&format!("</w:{}>", tag));
    s
}

fn emit_main_document_xml(
    doc: &DocBinDocument,
    flags: HeaderFooterFlags,
    ctx: &mut BridgeEmitCtx<'_>,
) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\n  <w:body>\n",
    );
    if doc.stories.main_blocks.is_empty() && doc.stories.textbox_blocks.is_empty() {
        s.push_str("    <w:p/>\n");
    } else {
        for b in &doc.stories.main_blocks {
            emit_block_xml(&mut s, b, ctx);
        }
        for b in &doc.stories.textbox_blocks {
            emit_block_xml(&mut s, b, ctx);
        }
    }
    emit_sect_pr_xml(&mut s, &doc.section, doc, flags);
    s.push_str("  </w:body>\n</w:document>");
    s
}

fn emit_sect_pr_xml(
    s: &mut String,
    sec: &DocSepProps,
    doc: &DocBinDocument,
    flags: HeaderFooterFlags,
) {
    s.push_str("    <w:sectPr>\n");
    if flags.has_default_hdr {
        s.push_str("      <w:headerReference w:type=\"default\" r:id=\"rIdHeader1\"/>\n");
    }
    if flags.has_default_ftr {
        s.push_str("      <w:footerReference w:type=\"default\" r:id=\"rIdFooter1\"/>\n");
    }
    if flags.has_first_hdr {
        s.push_str("      <w:headerReference w:type=\"first\" r:id=\"rIdHeaderFirst\"/>\n");
    }
    if flags.has_first_ftr {
        s.push_str("      <w:footerReference w:type=\"first\" r:id=\"rIdFooterFirst\"/>\n");
    }
    if flags.has_even_hdr {
        s.push_str("      <w:headerReference w:type=\"even\" r:id=\"rIdHeaderEven\"/>\n");
    }
    if flags.has_even_ftr {
        s.push_str("      <w:footerReference w:type=\"even\" r:id=\"rIdFooterEven\"/>\n");
    }
    let ext = doc.sections.first().map(|d| &d.ext);
    let orient = if sec.landscape {
        " w:orient=\"landscape\""
    } else {
        ""
    };
    s.push_str(&format!(
        "      <w:pgSz w:w=\"{}\" w:h=\"{}\"{}/>\n",
        sec.page_width_twip, sec.page_height_twip, orient
    ));
    let hdr_top = ext.map(|e| e.header_top_twip).unwrap_or(720);
    let ftr_bot = ext.map(|e| e.footer_bottom_twip).unwrap_or(720);
    let gutter = ext.map(|e| e.gutter_twip).unwrap_or(0);
    s.push_str(&format!(
        "      <w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"{}\"/>\n",
        sec.margin_top_twip,
        sec.margin_right_twip,
        sec.margin_bottom_twip,
        sec.margin_left_twip,
        hdr_top,
        ftr_bot,
        gutter
    ));
    if sec.cols > 1 {
        s.push_str(&format!(
            "      <w:cols w:num=\"{}\" w:space=\"{}\"/>\n",
            sec.cols, sec.col_space_twip
        ));
    }
    if sec.title_page || flags.has_first_hdr || flags.has_first_ftr {
        s.push_str("      <w:titlePg/>\n");
    }
    if sec.vertical_text_flow {
        s.push_str("      <w:textDirection w:val=\"tbRl\"/>\n");
    }
    if sec.bidi {
        s.push_str("      <w:bidi/>\n");
    }
    s.push_str("    </w:sectPr>\n");
}

fn emit_block_xml(out: &mut String, block: &DocBlock, ctx: &mut BridgeEmitCtx<'_>) {
    match block {
        DocBlock::Paragraph(p) => emit_paragraph_xml(out, p, ctx),
        DocBlock::Table(t) => emit_table_xml(out, t, ctx),
    }
}

fn emit_border_box_xml(out: &mut String, tag: &str, box_b: &DocBorderBox) {
    if !box_b.has_any() {
        return;
    }
    out.push('<');
    out.push_str(tag);
    out.push('>');
    if let Some(b) = &box_b.top {
        out.push_str(&b.to_wml_xml("top"));
    }
    if let Some(b) = &box_b.left {
        out.push_str(&b.to_wml_xml("left"));
    }
    if let Some(b) = &box_b.bottom {
        out.push_str(&b.to_wml_xml("bottom"));
    }
    if let Some(b) = &box_b.right {
        out.push_str(&b.to_wml_xml("right"));
    }
    if let Some(b) = &box_b.between {
        out.push_str(&b.to_wml_xml("between"));
    }
    if let Some(b) = &box_b.inside_h {
        out.push_str(&b.to_wml_xml("insideH"));
    }
    if let Some(b) = &box_b.inside_v {
        out.push_str(&b.to_wml_xml("insideV"));
    }
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

fn emit_table_xml(out: &mut String, table: &DocTable, ctx: &mut BridgeEmitCtx<'_>) {
    out.push_str("    <w:tbl>\n      <w:tblPr>");
    if let Some(ind) = table
        .rows
        .first()
        .map(|r| r.left_indent_twip)
        .filter(|&v| v != 0)
    {
        out.push_str(&format!("<w:tblInd w:w=\"{}\" w:type=\"dxa\"/>", ind));
    }
    let first_borders = table.rows.first().map(|r| &r.table_borders);
    if let Some(tb) = first_borders.filter(|b| b.has_any()) {
        emit_border_box_xml(out, "w:tblBorders", tb);
    } else {
        out.push_str("<w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:left w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:bottom w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:right w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:insideH w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:color=\"auto\"/></w:tblBorders>");
    }
    out.push_str("</w:tblPr>\n");
    if let Some(first_row) = table.rows.first() {
        out.push_str("      <w:tblGrid>");
        for c in &first_row.cells {
            out.push_str(&format!("<w:gridCol w:w=\"{}\"/>", c.width_twip.max(120)));
        }
        out.push_str("</w:tblGrid>\n");
    }
    for r in &table.rows {
        out.push_str("      <w:tr>");
        if r.cant_split || r.is_header || r.row_height_twip > 0 {
            out.push_str("<w:trPr>");
            if r.cant_split {
                out.push_str("<w:cantSplit/>");
            }
            if r.is_header {
                out.push_str("<w:tblHeader/>");
            }
            if r.row_height_twip > 0 {
                let rule = if r.row_height_exact {
                    "exact"
                } else {
                    "atLeast"
                };
                out.push_str(&format!(
                    "<w:trHeight w:val=\"{}\" w:hRule=\"{}\"/>",
                    r.row_height_twip, rule
                ));
            }
            out.push_str("</w:trPr>");
        }
        for c in &r.cells {
            out.push_str("<w:tc><w:tcPr>");
            out.push_str(&format!(
                "<w:tcW w:w=\"{}\" w:type=\"dxa\"/>",
                c.width_twip.max(120)
            ));
            if c.grid_span > 1 {
                out.push_str(&format!("<w:gridSpan w:val=\"{}\"/>", c.grid_span));
            }
            if c.v_merge_restart {
                out.push_str("<w:vMerge w:val=\"restart\"/>");
            } else if c.v_merge_cont {
                out.push_str("<w:vMerge/>");
            }
            if c.borders.has_any() {
                emit_border_box_xml(out, "w:tcBorders", &c.borders);
            }
            if let Some(shd) = &c.shading {
                out.push_str(&shd.to_wml_xml());
            }
            if c.v_align != "top" && !c.v_align.is_empty() {
                out.push_str(&format!("<w:vAlign w:val=\"{}\"/>", c.v_align));
            }
            out.push_str("</w:tcPr>");
            if c.blocks.is_empty() {
                out.push_str("<w:p/>");
            } else {
                for b in &c.blocks {
                    emit_block_xml(out, b, ctx);
                }
            }
            out.push_str("</w:tc>");
        }
        out.push_str("</w:tr>\n");
    }
    out.push_str("    </w:tbl>\n");
}

fn emit_paragraph_xml(out: &mut String, p: &DocParagraph, ctx: &mut BridgeEmitCtx<'_>) {
    out.push_str("    <w:p>");
    let ppr = build_paragraph_ppr_xml(p, ctx.fonts, ctx.styles);
    if !ppr.is_empty() {
        out.push_str("<w:pPr>");
        out.push_str(&ppr);
        out.push_str("</w:pPr>");
    }

    let para_bms: Vec<&DocBookmark> = ctx
        .bookmarks
        .iter()
        .filter(|bm| bm.cp_start >= p.cp_start && bm.cp_start <= p.cp_end)
        .take(32)
        .collect();
    for bm in &para_bms {
        out.push_str(&format!(
            "<w:bookmarkStart w:id=\"{}\" w:name=\"{}\"/>",
            bm.id,
            xml_escape(&bm.name)
        ));
    }

    let tab_inherit_mark_sz =
        p.para_mark_chp.is_some() && p.inlines.iter().all(|inl| matches!(inl, DocInline::Tab(_)));
    for inl in &p.inlines {
        if tab_inherit_mark_sz {
            if let DocInline::Tab(chp) = inl {
                let mut stripped = chp.clone();
                stripped.font_size_half_pt = 0;
                emit_inline_xml(out, &DocInline::Tab(stripped), ctx);
                continue;
            }
        }
        emit_inline_xml(out, inl, ctx);
    }

    for bm in &para_bms {
        out.push_str(&format!("<w:bookmarkEnd w:id=\"{}\"/>", bm.id));
    }
    out.push_str("</w:p>\n");
}

fn build_paragraph_ppr_xml(p: &DocParagraph, fonts: &[String], styles: &[DocStyleEntry]) -> String {
    let mut ppr = String::new();
    if let Some(st) = &p.style_id {
        if st != "Normal" {
            ppr.push_str(&format!("<w:pStyle w:val=\"{}\"/>", xml_escape(st)));
        }
    }
    if p.pap.keep_next {
        ppr.push_str("<w:keepNext/>");
    }
    if p.pap.keep_lines {
        ppr.push_str("<w:keepLines/>");
    }
    if p.pap.page_break_before {
        ppr.push_str("<w:pageBreakBefore/>");
    }
    if p.pap.contextual_spacing {
        ppr.push_str("<w:contextualSpacing/>");
    }
    if p.pap.ilfo > 0 {
        ppr.push_str(&format!(
            "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>",
            p.pap.ilvl, p.pap.ilfo
        ));
    }
    if p.borders.has_any() {
        emit_border_box_xml(&mut ppr, "w:pBdr", &p.borders);
    }
    if !p.tabs.is_empty() {
        ppr.push_str("<w:tabs>");
        for t in &p.tabs {
            ppr.push_str(&format!(
                "<w:tab w:val=\"{}\" w:leader=\"{}\" w:pos=\"{}\"/>",
                t.align, t.leader, t.pos_twip
            ));
        }
        ppr.push_str("</w:tabs>");
    }
    if p.pap.bidi {
        ppr.push_str("<w:bidi/>");
    }
    append_spacing_and_indent_ppr(&mut ppr, p, styles);
    if p.pap.jc != 0 {
        let jc = match p.pap.jc {
            1 => "center",
            2 => "right",
            3 | 4 => "both",
            _ => "left",
        };
        ppr.push_str(&format!("<w:jc w:val=\"{}\"/>", jc));
    } else if p.style_id.as_deref().is_some_and(|s| s != "Normal") {
        ppr.push_str("<w:jc w:val=\"left\"/>");
    }
    if let Some(shd) = &p.pap.shading_fill_hex {
        ppr.push_str(&format!(
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
            shd
        ));
    }
    if let Some(mchp) = &p.para_mark_chp {
        let rpr = emit_rpr_xml(mchp, fonts);
        if !rpr.is_empty() {
            ppr.push_str(&rpr);
        }
    }
    ppr
}

fn append_spacing_and_indent_ppr(ppr: &mut String, p: &DocParagraph, styles: &[DocStyleEntry]) {
    if p.pap.dya_before > 0
        || p.pap.dya_after > 0
        || p.pap.dya_before_set
        || p.pap.dya_after_set
        || p.pap.dya_line.is_some()
    {
        ppr.push_str("<w:spacing");
        if p.pap.dya_before > 0 || p.pap.dya_before_set {
            ppr.push_str(&format!(" w:before=\"{}\"", p.pap.dya_before));
        }
        if p.pap.dya_after > 0 || p.pap.dya_after_set {
            ppr.push_str(&format!(" w:after=\"{}\"", p.pap.dya_after));
        }
        if let Some((line, mult)) = p.pap.dya_line {
            let rule = if mult {
                "auto"
            } else if line < 0 {
                "exact"
            } else {
                "atLeast"
            };
            ppr.push_str(&format!(
                " w:line=\"{}\" w:lineRule=\"{}\"",
                line.unsigned_abs(),
                rule
            ));
        }
        ppr.push_str("/>");
    }
    let style_pap = p
        .style_id
        .as_deref()
        .filter(|s| *s != "Normal")
        .and_then(|sid| styles.iter().find(|st| st.wml_style_id == sid))
        .map(|st| crate::fkp_styles_lists::resolve_style_pap_chp(styles, st.istd).1);
    let need_reset_left =
        p.pap.dxa_left == 0 && style_pap.as_ref().is_some_and(|sp| sp.dxa_left != 0);
    let need_reset_right =
        p.pap.dxa_right == 0 && style_pap.as_ref().is_some_and(|sp| sp.dxa_right != 0);
    let need_reset_first =
        p.pap.dxa_first_line == 0 && style_pap.as_ref().is_some_and(|sp| sp.dxa_first_line != 0);
    let skip_list_style_indent = p.pap.ilfo > 0
        && p.style_id.as_deref() == Some("ListParagraph")
        && p.pap.dxa_first_line == 0
        && p.pap.dxa_left == 720
        && p.pap.dxa_right == 0;
    if !skip_list_style_indent
        && (p.pap.dxa_left != 0
            || p.pap.dxa_right != 0
            || p.pap.dxa_first_line != 0
            || need_reset_left
            || need_reset_right
            || need_reset_first)
    {
        ppr.push_str("<w:ind");
        if p.pap.dxa_left != 0 || need_reset_left {
            ppr.push_str(&format!(" w:left=\"{}\"", p.pap.dxa_left));
        }
        if p.pap.dxa_right != 0 || need_reset_right {
            ppr.push_str(&format!(" w:right=\"{}\"", p.pap.dxa_right));
        }
        if p.pap.dxa_first_line > 0 {
            ppr.push_str(&format!(" w:firstLine=\"{}\"", p.pap.dxa_first_line));
        } else if p.pap.dxa_first_line < 0 {
            ppr.push_str(&format!(" w:hanging=\"{}\"", -p.pap.dxa_first_line));
        } else if need_reset_first {
            ppr.push_str(" w:firstLine=\"0\"");
        }
        ppr.push_str("/>");
    }
}

fn emit_inline_xml(out: &mut String, inl: &DocInline, ctx: &mut BridgeEmitCtx<'_>) {
    match inl {
        DocInline::Text { text, chp } => {
            out.push_str("<w:r>");
            out.push_str(&emit_rpr_xml(chp, ctx.fonts));
            out.push_str(&format!(
                "<w:t xml:space=\"preserve\">{}</w:t></w:r>",
                xml_escape(text)
            ));
        }
        DocInline::Tab(chp) => {
            out.push_str("<w:r>");
            out.push_str(&emit_rpr_xml(chp, ctx.fonts));
            out.push_str("<w:tab/></w:r>");
        }
        DocInline::LineBreak(chp) => {
            out.push_str("<w:r>");
            out.push_str(&emit_rpr_xml(chp, ctx.fonts));
            out.push_str("<w:br/></w:r>");
        }
        DocInline::PageBreak => out.push_str("<w:r><w:br w:type=\"page\"/></w:r>"),
        DocInline::FootnoteRef(id) => {
            out.push_str(&format!(
                "<w:r><w:footnoteReference w:id=\"{}\"/></w:r>",
                id
            ));
        }
        DocInline::EndnoteRef(id) => {
            out.push_str(&format!("<w:r><w:endnoteReference w:id=\"{}\"/></w:r>", id));
        }
        DocInline::CommentRef(id) => {
            out.push_str(&format!("<w:r><w:commentReference w:id=\"{}\"/></w:r>", id));
        }
        DocInline::PictureBlip(idx) => emit_picture_drawing_xml(out, *idx, ctx.shapes, ctx.blips),
        DocInline::Field {
            instruction,
            cached_result,
            chp,
        } => emit_field_xml(out, instruction, cached_result, chp, ctx),
    }
}

fn probe_image_dimensions_px(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG IHDR: 8-byte signature + 4-byte length + "IHDR" + u32 width + u32 height
    if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // JPEG SOF0/SOF1/SOF2
    if bytes.len() >= 11 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 4 < bytes.len() {
            if bytes[i] != 0xFF {
                break;
            }
            while i < bytes.len() && bytes[i] == 0xFF {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if matches!(marker, 0xD8 | 0xD9 | 0x01 | 0xD0..=0xD7) {
                continue;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if matches!(marker, 0xC0..=0xC3) && i + 7 <= bytes.len() {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            i += seg_len;
        }
    }
    // BMP / DIB
    if bytes.len() >= 26 && &bytes[0..2] == b"BM" {
        let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
        let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    None
}

fn emit_picture_drawing_xml(
    out: &mut String,
    idx: usize,
    shapes: &[DocShapeMetadata],
    blips: &[ExtractedBlipMedia],
) {
    let shape = shapes.get(idx.saturating_sub(1));
    let alt = shape.and_then(|s| s.alt_text.as_deref()).unwrap_or("");
    let descr_attr = if alt.is_empty() {
        String::new()
    } else {
        format!(" descr=\"{}\"", xml_escape(alt))
    };
    let (cx, cy) = blips
        .iter()
        .find(|b| b.index == idx)
        .and_then(|b| {
            b.picf_extents_emu.or_else(|| {
                probe_image_dimensions_px(&b.bytes).map(|(w_px, h_px)| {
                    let mut cx = (w_px as u64).saturating_mul(9525);
                    let mut cy = (h_px as u64).saturating_mul(9525);
                    let max_cx = 5_486_400u64;
                    if cx > max_cx {
                        cy = cy.saturating_mul(max_cx) / cx.max(1);
                        cx = max_cx;
                    }
                    (cx.max(9525), cy.max(9525))
                })
            })
        })
        .unwrap_or((1_828_800, 1_371_600));
    out.push_str(&format!(
        "<w:r><w:drawing><wp:inline><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{idx}\" name=\"Picture {idx}\"{descr_attr}/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{idx}\" name=\"image{idx}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"rIdImg{idx}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>",
    ));
}

fn emit_field_xml(
    out: &mut String,
    instruction: &str,
    cached_result: &str,
    chp: &DocChpProps,
    ctx: &mut BridgeEmitCtx<'_>,
) {
    let parsed = parse_word_field_instruction(instruction);
    if parsed.kind == DocFieldKind::Hyperlink {
        if let Some(url) = parsed.external_url {
            ctx.hyper_links.push(url);
            let rid = format!("rIdLink{}", ctx.hyper_links.len());
            out.push_str(&format!("<w:hyperlink r:id=\"{}\"><w:r>", rid));
            out.push_str(&emit_rpr_xml(chp, ctx.fonts));
            let label = if cached_result.is_empty() {
                instruction
            } else {
                cached_result
            };
            out.push_str(&format!(
                "<w:t xml:space=\"preserve\">{}</w:t></w:r></w:hyperlink>",
                xml_escape(label)
            ));
            return;
        }
        if let Some(anchor) = parsed.anchor_bookmark {
            out.push_str(&format!(
                "<w:hyperlink w:anchor=\"{}\"><w:r>",
                xml_escape(&anchor)
            ));
            out.push_str(&emit_rpr_xml(chp, ctx.fonts));
            let label = if cached_result.is_empty() {
                &anchor
            } else {
                cached_result
            };
            out.push_str(&format!(
                "<w:t xml:space=\"preserve\">{}</w:t></w:r></w:hyperlink>",
                xml_escape(label)
            ));
            return;
        }
    }
    out.push_str(&format!(
        "<w:fldSimple w:instr=\"{}\"><w:r>",
        xml_escape(instruction)
    ));
    out.push_str(&emit_rpr_xml(chp, ctx.fonts));
    out.push_str(&format!(
        "<w:t xml:space=\"preserve\">{}</w:t></w:r></w:fldSimple>",
        xml_escape(cached_result)
    ));
}

fn emit_rpr_xml(chp: &DocChpProps, fonts: &[String]) -> String {
    let mut rpr = String::new();
    let f_ascii = chp.ftc_ascii.and_then(|i| fonts.get(i as usize));
    let f_ea = chp.ftc_east_asia.and_then(|i| fonts.get(i as usize));
    if f_ascii.is_some() || f_ea.is_some() {
        rpr.push_str("<w:rFonts");
        if let Some(fa) = f_ascii {
            rpr.push_str(&format!(
                " w:ascii=\"{}\" w:hAnsi=\"{}\"",
                xml_escape(fa),
                xml_escape(fa)
            ));
        }
        if let Some(fe) = f_ea {
            rpr.push_str(&format!(" w:eastAsia=\"{}\"", xml_escape(fe)));
        }
        rpr.push_str("/>");
    }
    if chp.bold {
        rpr.push_str("<w:b/>");
    }
    if chp.italic {
        rpr.push_str("<w:i/>");
    }
    if chp.underline {
        rpr.push_str("<w:u w:val=\"single\"/>");
    }
    if chp.double_strike {
        rpr.push_str("<w:dstrike/>");
    } else if chp.strike {
        rpr.push_str("<w:strike/>");
    }
    if chp.small_caps {
        rpr.push_str("<w:smallCaps/>");
    }
    if chp.all_caps {
        rpr.push_str("<w:caps/>");
    }
    if let Some(hex) = &chp.color_hex {
        rpr.push_str(&format!("<w:color w:val=\"{}\"/>", hex));
    }
    if let Some(hl) = chp.highlight_name {
        rpr.push_str(&format!("<w:highlight w:val=\"{}\"/>", hl));
    }
    if chp.char_spacing_twip != 0 {
        rpr.push_str(&format!("<w:spacing w:val=\"{}\"/>", chp.char_spacing_twip));
    }
    if chp.font_size_half_pt != 20 && chp.font_size_half_pt > 0 {
        rpr.push_str(&format!(
            "<w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/>",
            chp.font_size_half_pt, chp.font_size_half_pt
        ));
    }
    if chp.superscript_sub == 1 {
        rpr.push_str("<w:vertAlign w:val=\"superscript\"/>");
    } else if chp.superscript_sub == 2 {
        rpr.push_str("<w:vertAlign w:val=\"subscript\"/>");
    }
    if rpr.is_empty() {
        String::new()
    } else {
        format!("<w:rPr>{}</w:rPr>", rpr)
    }
}

/// Encryption mode for synthetic `[MS-DOC]` binary container generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyDocEncryption<'a> {
    None,
    XorObfuscation(&'a str),
    Office97Rc4 { password: &'a str, salt: [u8; 16] },
}

/// Synthesizes a spec-compliant [MS-DOC] 97-2003 `.doc` CFB container for testing and roundtrip verification.
pub fn synthesize_legacy_doc_bytes(
    paragraphs: &[&str],
    table_rows: Option<&[Vec<&str>]>,
    title: &str,
    author: &str,
    encryption: LegacyDocEncryption<'_>,
) -> Vec<u8> {
    let (full_text, table_ranges, cp_cursor) = build_synth_text_and_ranges(paragraphs, table_rows);
    let text_fc_start = 1024u32;
    let mut utf16_bytes = Vec::with_capacity(full_text.len() * 2);
    for ch in full_text.chars() {
        let mut buf = [0u16; 2];
        for u in ch.encode_utf16(&mut buf) {
            utf16_bytes.extend_from_slice(&u.to_le_bytes());
        }
    }
    let text_fc_end = text_fc_start + (utf16_bytes.len() as u32);

    let mut word_doc = vec![0u8; text_fc_start as usize];
    word_doc.extend_from_slice(&utf16_bytes);
    while !word_doc.len().is_multiple_of(512) {
        word_doc.push(0);
    }
    let papx_pn = (word_doc.len() / 512) as u32;
    let papx_fkp = build_synth_papx_fkp(text_fc_start, text_fc_end, &table_ranges);
    word_doc.extend_from_slice(&papx_fkp);

    let (mut table_stream, enc_flags, l_key, clx_fc, clx_lcb, pap_plc_fc, pap_plc_lcb) =
        build_synth_table_plain(cp_cursor, text_fc_start, text_fc_end, papx_pn, encryption);

    write_synth_fib_header(
        &mut word_doc,
        enc_flags,
        l_key,
        text_fc_start,
        text_fc_end,
        cp_cursor,
        clx_fc,
        clx_lcb,
        pap_plc_fc,
        pap_plc_lcb,
    );

    apply_synth_encryption(&mut word_doc, &mut table_stream, encryption);

    let summary = build_summary_information_stream(title, author);
    build_cfb_v3_container(&[
        ("WordDocument", &word_doc),
        ("1Table", &table_stream),
        ("\u{0005}SummaryInformation", &summary),
    ])
}

type SynthTableRange = (u32, u32, bool, usize);

fn build_synth_text_and_ranges(
    paragraphs: &[&str],
    table_rows: Option<&[Vec<&str>]>,
) -> (String, Vec<SynthTableRange>, u32) {
    let mut full_text = String::new();
    let mut table_ranges = Vec::new();
    let mut cp_cursor = 0u32;
    for p in paragraphs {
        full_text.push_str(p);
        full_text.push('\r');
        cp_cursor += (p.encode_utf16().count() as u32) + 1;
    }
    if let Some(rows) = table_rows {
        for r in rows {
            let n_cols = r.len();
            for cell in r {
                let s_cp = cp_cursor;
                full_text.push_str(cell);
                full_text.push('\u{0007}');
                cp_cursor += (cell.encode_utf16().count() as u32) + 1;
                table_ranges.push((s_cp, cp_cursor, false, n_cols));
            }
            let s_cp = cp_cursor;
            full_text.push('\u{0007}');
            cp_cursor += 1;
            table_ranges.push((s_cp, cp_cursor, true, n_cols));
        }
    }
    (full_text, table_ranges, cp_cursor)
}

fn build_synth_papx_fkp(
    text_fc_start: u32,
    text_fc_end: u32,
    table_ranges: &[(u32, u32, bool, usize)],
) -> [u8; 512] {
    let mut papx_fkp = [0u8; 512];
    if table_ranges.is_empty() {
        papx_fkp[0..4].copy_from_slice(&text_fc_start.to_le_bytes());
        papx_fkp[4..8].copy_from_slice(&text_fc_end.to_le_bytes());
        papx_fkp[8] = 100;
        papx_fkp[200] = 2;
        papx_fkp[201..203].copy_from_slice(&0u16.to_le_bytes());
        papx_fkp[511] = 1;
        return papx_fkp;
    }
    let first_tbl_fc = text_fc_start + table_ranges[0].0 * 2;
    let mut fcs = Vec::new();
    let mut descs: Vec<(bool, bool, usize)> = Vec::new();
    if first_tbl_fc > text_fc_start {
        fcs.push(text_fc_start);
        descs.push((false, false, 0));
    }
    for &(s_cp, _e_cp, is_ttp, ncols) in table_ranges.iter().take(18) {
        let s_fc = text_fc_start + s_cp * 2;
        if fcs.last().copied() != Some(s_fc) {
            fcs.push(s_fc);
        }
        descs.push((true, is_ttp, ncols));
    }
    fcs.push(text_fc_end);
    let crun = descs.len();
    for (idx, &fc_v) in fcs.iter().enumerate() {
        papx_fkp[idx * 4..(idx + 1) * 4].copy_from_slice(&fc_v.to_le_bytes());
    }
    let bx_base = (crun + 1) * 4;
    let mut heap_pos = 510usize;
    for (r_idx, &(in_tbl, is_ttp, ncols)) in descs.iter().enumerate() {
        let grp = build_synth_papx_grpprl(in_tbl, is_ttp, ncols);
        let cw = grp.len().div_ceil(2) as u8;
        let rec_total = 1 + grp.len();
        heap_pos -= rec_total;
        if (heap_pos & 1) != 0 {
            heap_pos -= 1;
        }
        papx_fkp[heap_pos] = cw;
        papx_fkp[heap_pos + 1..heap_pos + 1 + grp.len()].copy_from_slice(&grp);
        papx_fkp[bx_base + r_idx * 13] = (heap_pos / 2) as u8;
    }
    papx_fkp[511] = crun as u8;
    papx_fkp
}

fn build_synth_papx_grpprl(in_tbl: bool, is_ttp: bool, ncols: usize) -> Vec<u8> {
    let mut grp = Vec::new();
    grp.extend_from_slice(&0u16.to_le_bytes());
    if in_tbl {
        grp.extend_from_slice(&0x2416u16.to_le_bytes());
        grp.push(1);
    }
    if is_ttp {
        grp.extend_from_slice(&0x2417u16.to_le_bytes());
        grp.push(1);
        if ncols > 0 {
            let cb = (1 + (ncols + 1) * 2 + 1) as u16;
            grp.extend_from_slice(&0xD608u16.to_le_bytes());
            grp.extend_from_slice(&cb.to_le_bytes());
            grp.push(ncols as u8);
            let step = (9000 / ncols.max(1)) as i16;
            for ci in 0..=ncols {
                grp.extend_from_slice(&((ci as i16) * step).to_le_bytes());
            }
        }
    }
    if (grp.len() & 1) == 0 {
        grp.push(0);
    }
    grp
}

fn build_synth_table_plain(
    cp_cursor: u32,
    text_fc_start: u32,
    text_fc_end: u32,
    papx_pn: u32,
    encryption: LegacyDocEncryption<'_>,
) -> (Vec<u8>, u16, u32, u32, u32, u32, u32) {
    let mut table_stream = Vec::new();
    let mut enc_flags: u16 = 0x0200;
    let mut l_key: u32 = 0;

    match encryption {
        LegacyDocEncryption::None => {}
        LegacyDocEncryption::XorObfuscation(pw) => {
            let (_, verifier) = derive_word_xor_obfuscation_array(pw);
            enc_flags |= 0x0100 | 0x8000;
            l_key = verifier as u32;
        }
        LegacyDocEncryption::Office97Rc4 { password, salt } => {
            let base_key = derive_office97_rc4_base_key(password, &salt);
            let plain_verifier = [0x42u8; 16];
            let (enc_ver, enc_hash) = build_office97_rc4_verifier(&base_key, &plain_verifier);
            enc_flags |= 0x0100;
            table_stream.extend_from_slice(&1u16.to_le_bytes());
            table_stream.extend_from_slice(&1u16.to_le_bytes());
            table_stream.extend_from_slice(&salt);
            table_stream.extend_from_slice(&enc_ver);
            table_stream.extend_from_slice(&enc_hash);
            l_key = 52;
        }
    }

    let clx_fc = table_stream.len() as u32;
    let clx_bytes = build_single_utf16_clx(cp_cursor, text_fc_start);
    let clx_lcb = clx_bytes.len() as u32;
    table_stream.extend_from_slice(&clx_bytes);

    let pap_plc_fc = table_stream.len() as u32;
    table_stream.extend_from_slice(&text_fc_start.to_le_bytes());
    table_stream.extend_from_slice(&text_fc_end.to_le_bytes());
    table_stream.extend_from_slice(&papx_pn.to_le_bytes());
    let pap_plc_lcb = 12u32;

    (
        table_stream,
        enc_flags,
        l_key,
        clx_fc,
        clx_lcb,
        pap_plc_fc,
        pap_plc_lcb,
    )
}

fn apply_synth_encryption(
    word_doc: &mut [u8],
    table_stream: &mut [u8],
    encryption: LegacyDocEncryption<'_>,
) {
    match encryption {
        LegacyDocEncryption::None => {}
        LegacyDocEncryption::XorObfuscation(pw) => {
            let (xor_arr, _) = derive_word_xor_obfuscation_array(pw);
            apply_word_xor_stream(&mut word_doc[68..], 68, &xor_arr);
            apply_word_xor_stream(table_stream, 0, &xor_arr);
        }
        LegacyDocEncryption::Office97Rc4 { password, salt } => {
            let base_key = derive_office97_rc4_base_key(password, &salt);
            apply_office97_rc4_stream(&mut word_doc[68..], 68, &base_key);
            apply_office97_rc4_stream(&mut table_stream[52..], 52, &base_key);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_synth_fib_header(
    word_doc: &mut [u8],
    enc_flags: u16,
    l_key: u32,
    text_fc_start: u32,
    text_fc_end: u32,
    cp_cursor: u32,
    clx_fc: u32,
    clx_lcb: u32,
    pap_plc_fc: u32,
    pap_plc_lcb: u32,
) {
    word_doc[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes());
    word_doc[2..4].copy_from_slice(&0x00C1u16.to_le_bytes());
    word_doc[6..8].copy_from_slice(&0x0412u16.to_le_bytes());
    word_doc[10..12].copy_from_slice(&enc_flags.to_le_bytes());
    word_doc[12..14].copy_from_slice(&0x00BFu16.to_le_bytes());
    word_doc[14..18].copy_from_slice(&l_key.to_le_bytes());
    word_doc[24..28].copy_from_slice(&text_fc_start.to_le_bytes());
    word_doc[28..32].copy_from_slice(&text_fc_end.to_le_bytes());

    word_doc[32..34].copy_from_slice(&14u16.to_le_bytes());
    let cslw_pos = 34 + 14 * 2;
    word_doc[cslw_pos..cslw_pos + 2].copy_from_slice(&22u16.to_le_bytes());
    let rglw_off = cslw_pos + 2;
    let wd_len = word_doc.len() as u32;
    word_doc[rglw_off..rglw_off + 4].copy_from_slice(&wd_len.to_le_bytes());
    word_doc[rglw_off + 12..rglw_off + 16].copy_from_slice(&cp_cursor.to_le_bytes());

    let cb_fclcb_pos = rglw_off + 22 * 4;
    word_doc[cb_fclcb_pos..cb_fclcb_pos + 2].copy_from_slice(&94u16.to_le_bytes());
    let fclcb_off = cb_fclcb_pos + 2;

    let set_pair = |buf: &mut [u8], idx: usize, fc: u32, lcb: u32| {
        let p = fclcb_off + idx * 8;
        buf[p..p + 4].copy_from_slice(&fc.to_le_bytes());
        buf[p + 4..p + 8].copy_from_slice(&lcb.to_le_bytes());
    };
    set_pair(word_doc, 13, pap_plc_fc, pap_plc_lcb);
    set_pair(word_doc, 33, clx_fc, clx_lcb);
}
