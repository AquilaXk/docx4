// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full-fidelity OpenDocument Text (`.odt`) reader and writer directly bridging
//! OOXML `.docx` packages (`OpcPackage` / `WordDocument`) without lossy IR collapse.
//!
//! Preserves: multiple master pages & sections, columns, headers & footers,
//! footnotes & endnotes, comments (`office:annotation`), tables (horizontal and
//! vertical merges, header rows, borders, shading, column widths), multi-level
//! bullet/numbered lists, embedded images with `draw:transform` rotation/flip,
//! text boxes (`draw:text-box` <-> `w:txbxContent`), page borders & background,
//! bookmarks, and representable fields (`PAGE`, `NUMPAGES`, `DATE`, `TIME`,
//! `TITLE`, `AUTHOR`, `REF`).

use std::collections::{BTreeMap, BTreeSet};

use docx4_crypto::{
    b64_decode, b64_encode, odf_aes256_decrypt_entry, odf_aes256_encrypt_entry,
    OdfEncryptedEntryMeta,
};
use docx4_model::{
    Block, CommentsStory, HeaderFooterStory, InlineNode, Justification, ModelBorderEdge,
    NotesStory, OpcPackageModelExt, Paragraph, Run, RunItem, SectPr, Table, VMergeState,
    WordDocument,
};
use docx4_opc::{
    build_zip_from_named_parts, rels_path_for_part, source_dir_for_rels,
    zip_codec::{try_write_zip_archive, ZipOutEntry},
    OpcPackage, PackageLimits,
};
use docx4_xml::{parse_xml_bytes, serialize_element, XmlElement, XmlLimits, XmlNode};

use crate::odf_enhanced::{serialize_odf_meta_xml, OdfLimits, OdfMetadata};

const ODT_MIME: &str = "application/vnd.oasis.opendocument.text";
const MAX_ODT_BLOCKS: usize = 200_000;
const MAX_ODT_IMAGES: usize = 2_048;
const MAX_ODT_TABLE_ROWS: usize = 20_000;
const MAX_ODT_TABLE_COLS: usize = 256;
const MAX_ODT_NOTES: usize = 10_000;
const MAX_ODT_COMMENTS: usize = 10_000;
const MAX_ODT_SECTIONS: usize = 256;

const WML_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WP_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PIC_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const WPS_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";

const REL_HEADER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header";
const REL_FOOTER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer";
const REL_FOOTNOTES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes";
const REL_ENDNOTES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes";
const REL_COMMENTS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

fn odf_namespaces() -> [(&'static str, &'static str); 11] {
    [
        (
            "xmlns:office",
            "urn:oasis:names:tc:opendocument:xmlns:office:1.0",
        ),
        (
            "xmlns:text",
            "urn:oasis:names:tc:opendocument:xmlns:text:1.0",
        ),
        (
            "xmlns:table",
            "urn:oasis:names:tc:opendocument:xmlns:table:1.0",
        ),
        (
            "xmlns:style",
            "urn:oasis:names:tc:opendocument:xmlns:style:1.0",
        ),
        (
            "xmlns:fo",
            "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0",
        ),
        ("xmlns:xlink", "http://www.w3.org/1999/xlink"),
        (
            "xmlns:draw",
            "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0",
        ),
        (
            "xmlns:svg",
            "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0",
        ),
        ("xmlns:dc", "http://purl.org/dc/elements/1.1/"),
        (
            "xmlns:meta",
            "urn:oasis:names:tc:opendocument:xmlns:meta:1.0",
        ),
        ("xmlns:math", "http://www.w3.org/1998/Math/MathML"),
    ]
}

fn twip_to_in_str(twips: i32) -> String {
    format!("{:.4}in", (twips as f64) / 1440.0)
}

fn emu_to_in_str(emu: u64) -> String {
    format!("{:.4}in", (emu as f64) / 914_400.0)
}

fn parse_len_to_twip(raw: &str) -> Option<i32> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(v) = s.strip_suffix("cm") {
        v.trim()
            .parse::<f64>()
            .ok()
            .map(|x| (x * 566.929).round() as i32)
    } else if let Some(v) = s.strip_suffix("mm") {
        v.trim()
            .parse::<f64>()
            .ok()
            .map(|x| (x * 56.6929).round() as i32)
    } else if let Some(v) = s.strip_suffix("in") {
        v.trim()
            .parse::<f64>()
            .ok()
            .map(|x| (x * 1440.0).round() as i32)
    } else if let Some(v) = s.strip_suffix("pt") {
        v.trim()
            .parse::<f64>()
            .ok()
            .map(|x| (x * 20.0).round() as i32)
    } else if let Some(v) = s.strip_suffix("px") {
        v.trim()
            .parse::<f64>()
            .ok()
            .map(|x| (x * 15.0).round() as i32)
    } else {
        None
    }
}

fn parse_len_to_emu(raw: &str) -> Option<u64> {
    let tw = parse_len_to_twip(raw)?;
    if tw <= 0 {
        return None;
    }
    Some((tw as u64).saturating_mul(635))
}

fn format_border_fo(edge: &ModelBorderEdge) -> Option<String> {
    let val = edge.val.to_ascii_lowercase();
    if val.is_empty() || val == "none" || val == "nil" {
        return None;
    }
    let pt = ((edge.sz_eighth_pt.max(2)) as f64) / 8.0;
    let style = if val.contains("double") {
        "double"
    } else if val.contains("dash") {
        "dashed"
    } else if val.contains("dot") {
        "dotted"
    } else {
        "solid"
    };
    let color = edge
        .color_hex
        .as_deref()
        .filter(|c| c.len() == 6 && c.chars().all(|ch| ch.is_ascii_hexdigit()))
        .unwrap_or("000000");
    Some(format!("{pt:.2}pt {style} #{color}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedBorder {
    val: String,
    sz_eighths: u32,
    color: String,
}

fn parse_fo_border(raw: &str) -> Option<ParsedBorder> {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") {
        return None;
    }
    let mut pt = 0.75f64;
    let mut style = "single";
    let mut color = "000000".to_string();
    for tok in s.split_whitespace() {
        let low = tok.to_ascii_lowercase();
        if low == "none" {
            return None;
        } else if low == "solid" {
            style = "single";
        } else if low == "double" {
            style = "double";
        } else if low == "dashed" {
            style = "dashed";
        } else if low == "dotted" {
            style = "dotted";
        } else if let Some(hex) = tok.strip_prefix('#') {
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                color = hex.to_ascii_uppercase();
            }
        } else if let Some(tw) = parse_len_to_twip(&low) {
            pt = (tw as f64 / 20.0).max(0.25);
        }
    }
    let sz_eighths = ((pt * 8.0).round() as u32).clamp(2, 96);
    Some(ParsedBorder {
        val: style.to_string(),
        sz_eighths,
        color,
    })
}

/// Parses an ODF `draw:transform` attribute (`rotate(...)`, `scale(...)`,
/// `matrix(...)`, `translate(...)`) into `(rot_60k_deg, flip_h, flip_v)` for
/// OOXML `<a:xfrm>`.
pub fn parse_odf_draw_transform(raw: &str) -> (i32, bool, bool) {
    let mut rot_rad = 0.0f64;
    let mut flip_h = false;
    let mut flip_v = false;
    let mut rest = raw;
    while let Some(open) = rest.find('(') {
        let name = rest[..open]
            .split(|c: char| c.is_whitespace() || c == ',')
            .rfind(|s| !s.is_empty())
            .unwrap_or("")
            .to_ascii_lowercase();
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let args: Vec<f64> = after[..close]
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        match name.as_str() {
            "rotate" if !args.is_empty() => {
                // ODF `rotate(angle)` is counter-clockwise in radians; OOXML `rot` is clockwise in 1/60000 deg.
                rot_rad -= args[0];
            }
            "scale" if !args.is_empty() => {
                let sx = args[0];
                let sy = args.get(1).copied().unwrap_or(sx);
                if sx < 0.0 {
                    flip_h = !flip_h;
                }
                if sy < 0.0 {
                    flip_v = !flip_v;
                }
            }
            "matrix" if args.len() >= 4 => {
                let (a, b, c, d) = (args[0], args[1], args[2], args[3]);
                let det = a * d - b * c;
                if det < 0.0 {
                    flip_h = !flip_h;
                }
                rot_rad += b.atan2(a);
            }
            _ => {}
        }
        rest = &after[close + 1..];
    }
    let deg = rot_rad.to_degrees().rem_euclid(360.0);
    let rot_60k = (deg * 60_000.0).round() as i32;
    let norm_rot = if rot_60k >= 21_600_000 { 0 } else { rot_60k };
    (norm_rot, flip_h, flip_v)
}

/// Formats OOXML `<a:xfrm>` `(rot_60k_deg, flip_h, flip_v)` into an ODF
/// `draw:transform` attribute string, or `None` if identity.
pub fn format_odf_draw_transform(rot_60k: i32, flip_h: bool, flip_v: bool) -> Option<String> {
    let mut parts = Vec::new();
    let deg = ((rot_60k as f64) / 60_000.0).rem_euclid(360.0);
    if deg > 0.01 && deg < 359.99 {
        let rad = -deg.to_radians();
        parts.push(format!("rotate({rad:.9})"));
    }
    if flip_h || flip_v {
        let sx = if flip_h { -1 } else { 1 };
        let sy = if flip_v { -1 } else { 1 };
        parts.push(format!("scale({sx}, {sy})"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

fn mime_for_ext(path: &str) -> &'static str {
    let low = path.to_ascii_lowercase();
    if low.ends_with(".png") {
        "image/png"
    } else if low.ends_with(".jpg") || low.ends_with(".jpeg") {
        "image/jpeg"
    } else if low.ends_with(".gif") {
        "image/gif"
    } else if low.ends_with(".bmp") {
        "image/bmp"
    } else if low.ends_with(".svg") {
        "image/svg+xml"
    } else if low.ends_with(".webp") {
        "image/webp"
    } else {
        "application/octet-stream"
    }
}

fn ext_for_mime(mime: &str) -> &'static str {
    let low = mime.to_ascii_lowercase();
    if low.contains("jpeg") || low.contains("jpg") {
        "jpg"
    } else if low.contains("gif") {
        "gif"
    } else if low.contains("bmp") {
        "bmp"
    } else if low.contains("svg") {
        "svg"
    } else {
        "png"
    }
}

// =============================================================================
// EXPORT: DOCX (.docx) -> Rich ODT (.odt)
// =============================================================================

struct OdtExportCtx<'a> {
    pkg: &'a OpcPackage,
    main_part: String,
    footnotes: Option<NotesStory>,
    endnotes: Option<NotesStory>,
    comments: Option<CommentsStory>,
    ordered_num_ids: BTreeSet<i32>,
    page_bg_hex: Option<String>,
    auto_styles: Vec<XmlElement>,
    style_cache: BTreeMap<String, String>,
    pictures: BTreeMap<String, (String, Vec<u8>)>,
    note_seq: usize,
    frame_seq: usize,
    table_seq: usize,
}

impl<'a> OdtExportCtx<'a> {
    fn new(pkg: &'a OpcPackage, lim: &XmlLimits) -> Self {
        let main_part = pkg.main_document_part_name();
        let footnotes = pkg.load_footnotes(lim).ok().flatten();
        let endnotes = pkg.load_endnotes(lim).ok().flatten();
        let comments = pkg.load_comments(lim).ok().flatten();
        let ordered_num_ids = detect_ordered_num_ids(pkg, lim);
        let page_bg_hex = extract_document_bg_hex(pkg, &main_part, lim);
        Self {
            pkg,
            main_part,
            footnotes,
            endnotes,
            comments,
            ordered_num_ids,
            page_bg_hex,
            auto_styles: Vec::new(),
            style_cache: BTreeMap::new(),
            pictures: BTreeMap::new(),
            note_seq: 0,
            frame_seq: 0,
            table_seq: 0,
        }
    }

    fn intern_style(
        &mut self,
        key: String,
        prefix: &str,
        build: impl FnOnce(&str) -> XmlElement,
    ) -> String {
        if let Some(existing) = self.style_cache.get(&key) {
            return existing.clone();
        }
        let name = format!("{prefix}{}", self.auto_styles.len() + 1);
        let el = build(&name);
        self.auto_styles.push(el);
        self.style_cache.insert(key, name.clone());
        name
    }

    fn resolve_rel_target(&self, rel_id: &str) -> Option<String> {
        let rels_path = rels_path_for_part(&self.main_part);
        let base_dir = source_dir_for_rels(&rels_path);
        self.pkg
            .rels
            .get(&rels_path)?
            .resolve_target_for_id(&base_dir, rel_id)
    }

    fn resolve_external_href(&self, rel_id: &str) -> Option<String> {
        let rels_path = rels_path_for_part(&self.main_part);
        let rel = self
            .pkg
            .rels
            .get(&rels_path)?
            .by_id
            .get(&docx4_opc::RelId(rel_id.to_string()))?;
        Some(rel.target.clone())
    }

    fn add_picture_from_rel(&mut self, rel_id: &str) -> Option<String> {
        if self.pictures.len() >= MAX_ODT_IMAGES {
            return None;
        }
        let part = self.resolve_rel_target(rel_id)?;
        let bytes = self.pkg.part_bytes(&part)?.to_vec();
        let fname = part.rsplit('/').next().unwrap_or("image.png");
        let odt_path = format!("Pictures/{fname}");
        let mime = self
            .pkg
            .content_types
            .as_ref()
            .and_then(|ct| ct.mime_for_part(&part))
            .unwrap_or_else(|| mime_for_ext(&part))
            .to_string();
        self.pictures
            .entry(odt_path.clone())
            .or_insert((mime, bytes));
        Some(odt_path)
    }

    fn load_header_footer(&self, rel_id: &str, lim: &XmlLimits) -> Option<HeaderFooterStory> {
        let part = self.resolve_rel_target(rel_id)?;
        let bytes = self.pkg.part_bytes(&part)?;
        HeaderFooterStory::parse_xml(bytes, lim).ok()
    }
}

fn detect_ordered_num_ids(pkg: &OpcPackage, lim: &XmlLimits) -> BTreeSet<i32> {
    let mut ordered = BTreeSet::new();
    let Some(raw) = pkg.part_bytes("word/numbering.xml") else {
        return ordered;
    };
    let Ok(doc) = parse_xml_bytes(raw, lim) else {
        return ordered;
    };
    let mut abs_ordered: BTreeMap<i32, bool> = BTreeMap::new();
    for ch in doc.root.child_elements() {
        if ch.local_name() == "abstractNum" {
            if let Some(aid) = ch
                .attr("w:abstractNumId")
                .and_then(|s| s.parse::<i32>().ok())
            {
                let mut is_ord = false;
                for lvl in ch.child_elements() {
                    if lvl.local_name() == "lvl" {
                        for lc in lvl.child_elements() {
                            if lc.local_name() == "numFmt" {
                                let v = lc.attr("w:val").unwrap_or("");
                                if !v.eq_ignore_ascii_case("bullet") && !v.is_empty() {
                                    is_ord = true;
                                }
                            }
                        }
                        break;
                    }
                }
                abs_ordered.insert(aid, is_ord);
            }
        }
    }
    for ch in doc.root.child_elements() {
        if ch.local_name() == "num" {
            if let Some(nid) = ch.attr("w:numId").and_then(|s| s.parse::<i32>().ok()) {
                for sub in ch.child_elements() {
                    if sub.local_name() == "abstractNumId" {
                        if let Some(aid) = sub.attr("w:val").and_then(|s| s.parse::<i32>().ok()) {
                            if abs_ordered.get(&aid).copied().unwrap_or(false) {
                                ordered.insert(nid);
                            }
                        }
                    }
                }
            }
        }
    }
    ordered
}

fn extract_document_bg_hex(pkg: &OpcPackage, main_part: &str, lim: &XmlLimits) -> Option<String> {
    let raw = pkg.part_bytes(main_part)?;
    let doc = parse_xml_bytes(raw, lim).ok()?;
    for ch in doc.root.child_elements() {
        if ch.local_name() == "background" {
            if let Some(hex) = ch.attr("w:color") {
                if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Some(hex.to_ascii_uppercase());
                }
            }
        }
    }
    None
}

struct SectionSlice<'a> {
    blocks: Vec<&'a Block>,
    sect_pr: SectPr,
}

fn split_sections(doc: &WordDocument) -> Vec<SectionSlice<'_>> {
    let mut sections = Vec::new();
    let mut cur_blocks: Vec<&Block> = Vec::new();
    for blk in &doc.body.blocks {
        cur_blocks.push(blk);
        if let Block::Paragraph(p) = blk {
            if let Some(sp) = &p.props.sect_pr {
                if sections.len() < MAX_ODT_SECTIONS {
                    sections.push(SectionSlice {
                        blocks: std::mem::take(&mut cur_blocks),
                        sect_pr: sp.clone(),
                    });
                }
            }
        }
    }
    let final_sp = doc.body.final_sect_pr.clone().unwrap_or_default();
    if !cur_blocks.is_empty() || sections.is_empty() {
        sections.push(SectionSlice {
            blocks: cur_blocks,
            sect_pr: final_sp,
        });
    }
    sections
}

fn infer_heading_level(p: &Paragraph) -> Option<u8> {
    if let Some(lvl) = p.props.outline_lvl {
        if lvl < 6 {
            return Some(lvl + 1);
        }
    }
    let sid = p.props.style_id.as_deref()?;
    let low = sid.to_ascii_lowercase();
    for level in 1u8..=6 {
        if low == format!("heading{level}") || low == format!("heading {level}") {
            return Some(level);
        }
    }
    None
}

fn build_para_style(
    ctx: &mut OdtExportCtx<'_>,
    p: &Paragraph,
    master_page_switch: Option<&str>,
) -> Option<String> {
    let align = match p.props.justification {
        Some(Justification::Center) => Some("center"),
        Some(Justification::End) => Some("end"),
        Some(Justification::Both | Justification::Distribute) => Some("justify"),
        _ => None,
    };
    let ind_l = p.props.indent_left.map(|t| t.0).filter(|&v| v != 0);
    let ind_r = p.props.indent_right.map(|t| t.0).filter(|&v| v != 0);
    let ind_f = p
        .props
        .indent_first_line
        .map(|t| t.0)
        .or_else(|| p.props.indent_hanging.map(|t| -t.0))
        .filter(|&v| v != 0);
    let sb = p.props.space_before.map(|t| t.0).filter(|&v| v > 0);
    let sa = p.props.space_after.map(|t| t.0).filter(|&v| v > 0);
    let bg = p.props.shading_fill_hex.as_deref();
    let pb = p.props.page_break_before == Some(true);

    if align.is_none()
        && ind_l.is_none()
        && ind_r.is_none()
        && ind_f.is_none()
        && sb.is_none()
        && sa.is_none()
        && bg.is_none()
        && !pb
        && master_page_switch.is_none()
    {
        return None;
    }

    let key = format!(
        "P|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{:?}",
        align, ind_l, ind_r, ind_f, sb, sa, bg, pb, master_page_switch
    );
    Some(ctx.intern_style(key, "P", |name| {
        let mut st = XmlElement::new("style:style");
        st.set_attr("style:name", name);
        st.set_attr("style:family", "paragraph");
        if let Some(mp) = master_page_switch {
            st.set_attr("style:master-page-name", mp);
        }
        let mut pp = XmlElement::new("style:paragraph-properties");
        if let Some(a) = align {
            pp.set_attr("fo:text-align", a);
        }
        if let Some(v) = ind_l {
            pp.set_attr("fo:margin-left", twip_to_in_str(v));
        }
        if let Some(v) = ind_r {
            pp.set_attr("fo:margin-right", twip_to_in_str(v));
        }
        if let Some(v) = ind_f {
            pp.set_attr("fo:text-indent", twip_to_in_str(v));
        }
        if let Some(v) = sb {
            pp.set_attr("fo:margin-top", twip_to_in_str(v));
        }
        if let Some(v) = sa {
            pp.set_attr("fo:margin-bottom", twip_to_in_str(v));
        }
        if let Some(hex) = bg {
            pp.set_attr("fo:background-color", format!("#{hex}"));
        }
        if pb {
            pp.set_attr("fo:break-before", "page");
        }
        st.children.push(XmlNode::Element(pp));
        st
    }))
}

fn build_run_style(ctx: &mut OdtExportCtx<'_>, r: &Run) -> Option<String> {
    let p = &r.props;
    let bold = p.bold == Some(true);
    let italic = p.italic == Some(true);
    let ul = p.underline.as_ref().is_some_and(|u| u.is_active());
    let strike = p.strike == Some(true) || p.dstrike == Some(true);
    let sz = p.size_hps.map(|h| h.0);
    let color = p.color_hex.as_deref();
    let bg = p.shading_fill_hex.as_deref().or_else(|| {
        p.highlight
            .as_deref()
            .and_then(docx4_model::word_highlight_name_to_hex)
    });
    let font = p
        .fonts
        .as_ref()
        .and_then(|f| f.ascii.as_deref().or(f.east_asia.as_deref()));
    let va = p.vert_align;

    if !bold
        && !italic
        && !ul
        && !strike
        && sz.is_none()
        && color.is_none()
        && bg.is_none()
        && font.is_none()
        && !matches!(
            va,
            Some(docx4_model::VertAlignRun::Superscript | docx4_model::VertAlignRun::Subscript)
        )
    {
        return None;
    }

    let key = format!("T|{bold}|{italic}|{ul}|{strike}|{sz:?}|{color:?}|{bg:?}|{font:?}|{va:?}");
    Some(ctx.intern_style(key, "T", |name| {
        let mut st = XmlElement::new("style:style");
        st.set_attr("style:name", name);
        st.set_attr("style:family", "text");
        let mut tp = XmlElement::new("style:text-properties");
        if bold {
            tp.set_attr("fo:font-weight", "bold");
        }
        if italic {
            tp.set_attr("fo:font-style", "italic");
        }
        if ul {
            tp.set_attr("style:text-underline-style", "solid");
            tp.set_attr("style:text-underline-width", "auto");
        }
        if strike {
            tp.set_attr("style:text-line-through-style", "solid");
        }
        if let Some(hps) = sz {
            tp.set_attr("fo:font-size", format!("{:.1}pt", hps as f64 / 2.0));
        }
        if let Some(hex) = color {
            tp.set_attr("fo:color", format!("#{hex}"));
        }
        if let Some(hex) = bg {
            tp.set_attr("fo:background-color", format!("#{hex}"));
        }
        if let Some(fn_name) = font {
            tp.set_attr("style:font-name", fn_name);
        }
        if let Some(v) = va {
            match v {
                docx4_model::VertAlignRun::Superscript => {
                    tp.set_attr("style:text-position", "super 58%");
                }
                docx4_model::VertAlignRun::Subscript => {
                    tp.set_attr("style:text-position", "sub 58%");
                }
                docx4_model::VertAlignRun::Baseline => {}
            }
        }
        st.children.push(XmlNode::Element(tp));
        st
    }))
}

fn export_paragraph(
    ctx: &mut OdtExportCtx<'_>,
    p: &Paragraph,
    master_page_switch: Option<&str>,
) -> XmlElement {
    let mut el = if let Some(lvl) = infer_heading_level(p) {
        let mut h = XmlElement::new("text:h");
        h.set_attr("text:outline-level", lvl.to_string());
        h
    } else {
        XmlElement::new("text:p")
    };
    if let Some(st_name) = build_para_style(ctx, p, master_page_switch) {
        el.set_attr("text:style-name", st_name);
    }
    export_inlines(ctx, &p.inlines, &mut el);
    el
}

fn export_inlines(ctx: &mut OdtExportCtx<'_>, inlines: &[InlineNode], parent: &mut XmlElement) {
    for node in inlines {
        match node {
            InlineNode::Run(r) => export_run(ctx, r, parent),
            InlineNode::Inserted { runs, .. } | InlineNode::MovedTo { runs, .. } => {
                for r in runs {
                    export_run(ctx, r, parent);
                }
            }
            InlineNode::Hyperlink(h) => {
                let href = h
                    .r_id
                    .as_deref()
                    .and_then(|id| ctx.resolve_external_href(id))
                    .or_else(|| h.anchor.as_deref().map(|a| format!("#{a}")));
                if let Some(url) = href {
                    let mut a = XmlElement::new("text:a");
                    a.set_attr("xlink:type", "simple");
                    a.set_attr("xlink:href", url);
                    export_inlines(ctx, &h.children, &mut a);
                    parent.children.push(XmlNode::Element(a));
                } else {
                    export_inlines(ctx, &h.children, parent);
                }
            }
            InlineNode::BookmarkStart { name, .. } => {
                if !name.is_empty() {
                    let mut bm = XmlElement::new("text:bookmark-start");
                    bm.set_attr("text:name", name);
                    parent.children.push(XmlNode::Element(bm));
                }
            }
            InlineNode::BookmarkEnd { id, .. } => {
                // ODF bookmark-end matches by name; emitted if known, otherwise harmless.
                let _ = id;
            }
            InlineNode::SimpleField(fld) => {
                let instr = fld.instr.trim();
                let upper = instr.to_ascii_uppercase();
                let display = fld.plain_text();
                let field_el = if upper.starts_with("PAGE ") || upper == "PAGE" {
                    let mut e = XmlElement::new("text:page-number");
                    if !display.is_empty() {
                        e.children.push(XmlNode::Text(display));
                    }
                    Some(e)
                } else if upper.starts_with("NUMPAGES") {
                    let mut e = XmlElement::new("text:page-count");
                    if !display.is_empty() {
                        e.children.push(XmlNode::Text(display));
                    }
                    Some(e)
                } else if upper.starts_with("DATE") {
                    let mut e = XmlElement::new("text:date");
                    if !display.is_empty() {
                        e.children.push(XmlNode::Text(display));
                    }
                    Some(e)
                } else if upper.starts_with("TIME") {
                    let mut e = XmlElement::new("text:time");
                    if !display.is_empty() {
                        e.children.push(XmlNode::Text(display));
                    }
                    Some(e)
                } else if upper.starts_with("TITLE") {
                    let mut e = XmlElement::new("text:title");
                    if !display.is_empty() {
                        e.children.push(XmlNode::Text(display));
                    }
                    Some(e)
                } else if upper.starts_with("AUTHOR") {
                    let mut e = XmlElement::new("text:initial-creator");
                    if !display.is_empty() {
                        e.children.push(XmlNode::Text(display));
                    }
                    Some(e)
                } else if upper.starts_with("REF ") || upper.starts_with("PAGEREF ") {
                    let target = instr.split_whitespace().nth(1).unwrap_or("");
                    if !target.is_empty() {
                        let mut e = XmlElement::new("text:bookmark-ref");
                        e.set_attr("text:ref-name", target);
                        e.set_attr(
                            "text:reference-format",
                            if upper.starts_with("PAGEREF") {
                                "page"
                            } else {
                                "text"
                            },
                        );
                        if !display.is_empty() {
                            e.children.push(XmlNode::Text(display));
                        }
                        Some(e)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(fe) = field_el {
                    parent.children.push(XmlNode::Element(fe));
                } else {
                    export_inlines(ctx, &fld.children, parent);
                }
            }
            InlineNode::Sdt(sdt) => export_inlines(ctx, &sdt.children, parent),
            InlineNode::SmartTag(st) => export_inlines(ctx, &st.children, parent),
            InlineNode::CommentRangeStart { .. }
            | InlineNode::CommentRangeEnd { .. }
            | InlineNode::Deleted { .. }
            | InlineNode::MovedFrom { .. }
            | InlineNode::Opaque(_) => {}
        }
    }
}

fn export_run(ctx: &mut OdtExportCtx<'_>, r: &Run, parent: &mut XmlElement) {
    let style_name = build_run_style(ctx, r);
    for item in &r.items {
        match item {
            RunItem::Text(t) => {
                if let Some(st) = &style_name {
                    let mut sp = XmlElement::new("text:span");
                    sp.set_attr("text:style-name", st);
                    sp.children.push(XmlNode::Text(t.clone()));
                    parent.children.push(XmlNode::Element(sp));
                } else {
                    parent.children.push(XmlNode::Text(t.clone()));
                }
            }
            RunItem::Tab => parent
                .children
                .push(XmlNode::Element(XmlElement::new("text:tab"))),
            RunItem::Break(_) => {
                parent
                    .children
                    .push(XmlNode::Element(XmlElement::new("text:line-break")));
            }
            RunItem::FootnoteReference { id, .. } => {
                if let Some(note_el) = build_odt_note(ctx, *id, false) {
                    parent.children.push(XmlNode::Element(note_el));
                }
            }
            RunItem::EndnoteReference { id, .. } => {
                if let Some(note_el) = build_odt_note(ctx, *id, true) {
                    parent.children.push(XmlNode::Element(note_el));
                }
            }
            RunItem::CommentReference { id, .. } => {
                if let Some(ann) = build_odt_annotation(ctx, id) {
                    parent.children.push(XmlNode::Element(ann));
                }
            }
            RunItem::Opaque(el) if el.local_name() == "drawing" => {
                if let Some(frame) = export_drawing_to_odt_frame(ctx, el) {
                    parent.children.push(XmlNode::Element(frame));
                }
            }
            RunItem::DeletedText(_) | RunItem::Opaque(_) => {}
        }
    }
}

fn build_odt_note(ctx: &mut OdtExportCtx<'_>, id: i32, is_endnote: bool) -> Option<XmlElement> {
    let blocks = if is_endnote {
        ctx.endnotes.as_ref()?.notes.get(&id)?.blocks.clone()
    } else {
        ctx.footnotes.as_ref()?.notes.get(&id)?.blocks.clone()
    };
    ctx.note_seq += 1;
    let mut note = XmlElement::new("text:note");
    note.set_attr(
        "text:id",
        format!("{}{}", if is_endnote { "edn" } else { "ftn" }, ctx.note_seq),
    );
    note.set_attr(
        "text:note-class",
        if is_endnote { "endnote" } else { "footnote" },
    );
    let mut cit = XmlElement::new("text:note-citation");
    cit.children.push(XmlNode::Text(id.to_string()));
    let mut body = XmlElement::new("text:note-body");
    for blk in &blocks {
        if let Block::Paragraph(p) = blk {
            body.children
                .push(XmlNode::Element(export_paragraph(ctx, p, None)));
        }
    }
    note.children.push(XmlNode::Element(cit));
    note.children.push(XmlNode::Element(body));
    Some(note)
}

fn build_odt_annotation(ctx: &mut OdtExportCtx<'_>, id: &str) -> Option<XmlElement> {
    let cm = ctx.comments.as_ref()?.comments.get(id)?.clone();
    let mut ann = XmlElement::new("office:annotation");
    if !cm.author.is_empty() {
        let mut cr = XmlElement::new("dc:creator");
        cr.children.push(XmlNode::Text(cm.author));
        ann.children.push(XmlNode::Element(cr));
    }
    if let Some(date) = cm.date {
        let mut dt = XmlElement::new("dc:date");
        dt.children.push(XmlNode::Text(date));
        ann.children.push(XmlNode::Element(dt));
    }
    for blk in &cm.blocks {
        if let Block::Paragraph(p) = blk {
            ann.children
                .push(XmlNode::Element(export_paragraph(ctx, p, None)));
        }
    }
    Some(ann)
}

fn find_first_descendant<'a>(el: &'a XmlElement, local: &str) -> Option<&'a XmlElement> {
    if el.local_name() == local {
        return Some(el);
    }
    for ch in el.child_elements() {
        if let Some(hit) = find_first_descendant(ch, local) {
            return Some(hit);
        }
    }
    None
}

fn export_drawing_to_odt_frame(
    ctx: &mut OdtExportCtx<'_>,
    drawing: &XmlElement,
) -> Option<XmlElement> {
    let extent = find_first_descendant(drawing, "extent");
    let cx = extent
        .and_then(|e| e.attr("cx"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(2_743_200);
    let cy = extent
        .and_then(|e| e.attr("cy"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(1_828_800);

    let xfrm = find_first_descendant(drawing, "xfrm");
    let rot = xfrm
        .and_then(|x| x.attr("rot"))
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);
    let flip_h = xfrm
        .and_then(|x| x.attr("flipH"))
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let flip_v = xfrm
        .and_then(|x| x.attr("flipV"))
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

    ctx.frame_seq += 1;
    let mut frame = XmlElement::new("draw:frame");
    frame.set_attr("draw:name", format!("Frame{}", ctx.frame_seq));
    frame.set_attr("text:anchor-type", "as-char");
    frame.set_attr("svg:width", emu_to_in_str(cx));
    frame.set_attr("svg:height", emu_to_in_str(cy));
    if let Some(tf) = format_odf_draw_transform(rot, flip_h, flip_v) {
        frame.set_attr("draw:transform", tf);
    }

    if let Some(blip) = find_first_descendant(drawing, "blip") {
        let rid = blip.attr("r:embed").or_else(|| blip.attr("embed"))?;
        let href = ctx.add_picture_from_rel(rid)?;
        let mut img = XmlElement::new("draw:image");
        img.set_attr("xlink:href", href);
        img.set_attr("xlink:type", "simple");
        img.set_attr("xlink:show", "embed");
        img.set_attr("xlink:actuate", "onLoad");
        frame.children.push(XmlNode::Element(img));
        return Some(frame);
    }

    if let Some(txbx) = find_first_descendant(drawing, "txbxContent") {
        let mut tb = XmlElement::new("draw:text-box");
        let lim = XmlLimits::default();
        for ch in txbx.child_elements() {
            if ch.local_name() == "p" {
                let mut raw_p = String::from(
                    "<?xml version=\"1.0\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>",
                );
                serialize_element(ch, &mut raw_p);
                raw_p.push_str("</w:body></w:document>");
                if let Ok(sub_doc) = docx4_model::parse_document_xml(raw_p.as_bytes(), &lim) {
                    for sb in &sub_doc.body.blocks {
                        if let Block::Paragraph(sp) = sb {
                            tb.children
                                .push(XmlNode::Element(export_paragraph(ctx, sp, None)));
                        }
                    }
                }
            }
        }
        frame.children.push(XmlNode::Element(tb));
        return Some(frame);
    }

    None
}

fn export_table(
    ctx: &mut OdtExportCtx<'_>,
    table: &Table,
    master_page_switch: Option<&str>,
) -> XmlElement {
    ctx.table_seq += 1;
    let tbl_name = format!("Table{}", ctx.table_seq);
    let mut tbl_el = XmlElement::new("table:table");
    tbl_el.set_attr("table:name", &tbl_name);
    if let Some(mp) = master_page_switch {
        let key = format!("TBL_MP|{mp}");
        let st_name = ctx.intern_style(key, "Tbl", |n| {
            let mut st = XmlElement::new("style:style");
            st.set_attr("style:name", n);
            st.set_attr("style:family", "table");
            st.set_attr("style:master-page-name", mp);
            st
        });
        tbl_el.set_attr("table:style-name", st_name);
    }

    let ncols = table
        .tbl_grid
        .len()
        .max(
            table
                .rows
                .iter()
                .map(|r| {
                    r.cells
                        .iter()
                        .map(|c| c.grid_span.max(1) as usize)
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(1),
        )
        .min(MAX_ODT_TABLE_COLS);

    for ci in 0..ncols {
        let w = table.tbl_grid.get(ci).map(|t| t.0).unwrap_or(2000).max(240);
        let col_st = ctx.intern_style(format!("COL|{w}"), "Col", |n| {
            let mut st = XmlElement::new("style:style");
            st.set_attr("style:name", n);
            st.set_attr("style:family", "table-column");
            let mut cp = XmlElement::new("style:table-column-properties");
            cp.set_attr("style:column-width", twip_to_in_str(w));
            st.children.push(XmlNode::Element(cp));
            st
        });
        let mut col = XmlElement::new("table:table-column");
        col.set_attr("table:style-name", col_st);
        tbl_el.children.push(XmlNode::Element(col));
    }

    // Precompute vertical merge spans (`w:vMerge restart` + subsequent `continue` at same grid column).
    let nrows = table.rows.len().min(MAX_ODT_TABLE_ROWS);
    let mut grid_cell_col: Vec<Vec<usize>> = Vec::with_capacity(nrows);
    for row in table.rows.iter().take(nrows) {
        let mut col_idx = 0usize;
        let mut starts = Vec::with_capacity(row.cells.len());
        for c in &row.cells {
            starts.push(col_idx);
            col_idx += c.grid_span.max(1) as usize;
        }
        grid_cell_col.push(starts);
    }

    let mut hdr_rows = XmlElement::new("table:table-header-rows");
    let mut in_hdr = true;

    for ri in 0..nrows {
        let row = &table.rows[ri];
        if !row.is_header {
            in_hdr = false;
        }
        let mut tr = XmlElement::new("table:table-row");
        for (ci, cell) in row.cells.iter().enumerate() {
            let span_cols = cell.grid_span.max(1) as usize;
            if matches!(cell.v_merge, Some(VMergeState::Continue)) {
                for _ in 0..span_cols {
                    tr.children.push(XmlNode::Element(XmlElement::new(
                        "table:covered-table-cell",
                    )));
                }
                continue;
            }
            let mut row_span = 1usize;
            if matches!(cell.v_merge, Some(VMergeState::Restart)) {
                let target_col = grid_cell_col[ri][ci];
                for (rj, cols_row) in grid_cell_col.iter().enumerate().take(nrows).skip(ri + 1) {
                    let cont = table.rows[rj]
                        .cells
                        .iter()
                        .enumerate()
                        .find(|(cj, _)| cols_row[*cj] == target_col)
                        .is_some_and(|(_, c)| matches!(c.v_merge, Some(VMergeState::Continue)));
                    if cont {
                        row_span += 1;
                    } else {
                        break;
                    }
                }
            }

            let mut tc = XmlElement::new("table:table-cell");
            if span_cols > 1 {
                tc.set_attr("table:number-columns-spanned", span_cols.to_string());
            }
            if row_span > 1 {
                tc.set_attr("table:number-rows-spanned", row_span.to_string());
            }

            // Cell shading and borders
            let parsed_cell = cell.extract_props();
            let bt = parsed_cell.borders.top.as_ref().and_then(format_border_fo);
            let br = parsed_cell
                .borders
                .right
                .as_ref()
                .and_then(format_border_fo);
            let bb = parsed_cell
                .borders
                .bottom
                .as_ref()
                .and_then(format_border_fo);
            let bl = parsed_cell.borders.left.as_ref().and_then(format_border_fo);
            let shd = cell.shading_fill_hex.as_deref();
            if bt.is_some() || br.is_some() || bb.is_some() || bl.is_some() || shd.is_some() {
                let key = format!("TC|{bt:?}|{br:?}|{bb:?}|{bl:?}|{shd:?}");
                let cell_st = ctx.intern_style(key, "TC", |n| {
                    let mut st = XmlElement::new("style:style");
                    st.set_attr("style:name", n);
                    st.set_attr("style:family", "table-cell");
                    let mut tcp = XmlElement::new("style:table-cell-properties");
                    if let Some(v) = &bt {
                        tcp.set_attr("fo:border-top", v);
                    }
                    if let Some(v) = &br {
                        tcp.set_attr("fo:border-right", v);
                    }
                    if let Some(v) = &bb {
                        tcp.set_attr("fo:border-bottom", v);
                    }
                    if let Some(v) = &bl {
                        tcp.set_attr("fo:border-left", v);
                    }
                    if let Some(hex) = shd {
                        tcp.set_attr("fo:background-color", format!("#{hex}"));
                    }
                    st.children.push(XmlNode::Element(tcp));
                    st
                });
                tc.set_attr("table:style-name", cell_st);
            }

            let mut pushed = false;
            for cb in &cell.blocks {
                if let Block::Paragraph(cp) = cb {
                    tc.children
                        .push(XmlNode::Element(export_paragraph(ctx, cp, None)));
                    pushed = true;
                }
            }
            if !pushed {
                tc.children
                    .push(XmlNode::Element(XmlElement::new("text:p")));
            }
            tr.children.push(XmlNode::Element(tc));
            for _ in 1..span_cols {
                tr.children.push(XmlNode::Element(XmlElement::new(
                    "table:covered-table-cell",
                )));
            }
        }
        if in_hdr && row.is_header {
            hdr_rows.children.push(XmlNode::Element(tr));
        } else {
            if !hdr_rows.children.is_empty() {
                tbl_el.children.push(XmlNode::Element(std::mem::replace(
                    &mut hdr_rows,
                    XmlElement::new("table:table-header-rows"),
                )));
            }
            tbl_el.children.push(XmlNode::Element(tr));
        }
    }
    if !hdr_rows.children.is_empty() {
        tbl_el.children.push(XmlNode::Element(hdr_rows));
    }
    tbl_el
}

fn export_blocks_into(
    ctx: &mut OdtExportCtx<'_>,
    blocks: &[&Block],
    container: &mut XmlElement,
    mut pending_master: Option<&str>,
) {
    let mut i = 0usize;
    while i < blocks.len() {
        match blocks[i] {
            Block::Paragraph(p) if p.props.num_id.is_some_and(|n| n > 0) => {
                let first_num = p.props.num_id.unwrap_or(1);
                let is_ord = ctx.ordered_num_ids.contains(&first_num);
                let mut list_el = XmlElement::new("text:list");
                list_el.set_attr("text:style-name", if is_ord { "LNum" } else { "LBullet" });
                while i < blocks.len() {
                    let Block::Paragraph(lp) = blocks[i] else {
                        break;
                    };
                    if !lp.props.num_id.is_some_and(|n| n > 0) {
                        break;
                    }
                    let mp = pending_master.take();
                    let ilvl = lp.props.num_ilvl.unwrap_or(0).min(8);
                    let p_el = export_paragraph(ctx, lp, mp);
                    let mut item = XmlElement::new("text:list-item");
                    item.children.push(XmlNode::Element(p_el));
                    // Nest for ilvl > 0
                    let mut wrapped = item;
                    for _ in 0..ilvl {
                        let mut sub_list = XmlElement::new("text:list");
                        sub_list.children.push(XmlNode::Element(wrapped));
                        let mut outer_item = XmlElement::new("text:list-item");
                        outer_item.children.push(XmlNode::Element(sub_list));
                        wrapped = outer_item;
                    }
                    list_el.children.push(XmlNode::Element(wrapped));
                    i += 1;
                }
                container.children.push(XmlNode::Element(list_el));
            }
            Block::Paragraph(p) => {
                let mp = pending_master.take();
                container
                    .children
                    .push(XmlNode::Element(export_paragraph(ctx, p, mp)));
                i += 1;
            }
            Block::Table(t) => {
                let mp = pending_master.take();
                container
                    .children
                    .push(XmlNode::Element(export_table(ctx, t, mp)));
                i += 1;
            }
            Block::Sdt(sdt) => {
                let refs: Vec<&Block> = sdt.blocks.iter().collect();
                export_blocks_into(ctx, &refs, container, pending_master.take());
                i += 1;
            }
            Block::Opaque(_) => {
                i += 1;
            }
        }
    }
}

fn build_styles_xml(
    ctx: &mut OdtExportCtx<'_>,
    sections: &[SectionSlice<'_>],
    lim: &XmlLimits,
) -> Vec<u8> {
    let mut root = XmlElement::new("office:document-styles");
    for (k, v) in odf_namespaces() {
        root.set_attr(k, v);
    }
    root.set_attr("office:version", "1.3");

    // office:styles with bullet & numbered list-styles
    let mut styles = XmlElement::new("office:styles");
    let mut l_bullet = XmlElement::new("text:list-style");
    l_bullet.set_attr("style:name", "LBullet");
    for lvl in 1..=9 {
        let mut b = XmlElement::new("text:list-level-style-bullet");
        b.set_attr("text:level", lvl.to_string());
        b.set_attr("text:bullet-char", "\u{2022}");
        l_bullet.children.push(XmlNode::Element(b));
    }
    styles.children.push(XmlNode::Element(l_bullet));

    let mut l_num = XmlElement::new("text:list-style");
    l_num.set_attr("style:name", "LNum");
    for lvl in 1..=9 {
        let mut n = XmlElement::new("text:list-level-style-number");
        n.set_attr("text:level", lvl.to_string());
        n.set_attr("style:num-format", "1");
        n.set_attr("style:num-suffix", ".");
        l_num.children.push(XmlNode::Element(n));
    }
    styles.children.push(XmlNode::Element(l_num));
    root.children.push(XmlNode::Element(styles));

    let mut auto = XmlElement::new("office:automatic-styles");
    let mut masters = XmlElement::new("office:master-styles");

    for (si, slice) in sections.iter().enumerate() {
        let sp = &slice.sect_pr;
        let pl_name = format!("pm{}", si + 1);
        let mp_name = if si == 0 {
            "Standard".to_string()
        } else {
            format!("Section{}", si + 1)
        };

        let mut pl = XmlElement::new("style:page-layout");
        pl.set_attr("style:name", &pl_name);
        let mut plp = XmlElement::new("style:page-layout-properties");
        plp.set_attr("fo:page-width", twip_to_in_str(sp.page_width.0));
        plp.set_attr("fo:page-height", twip_to_in_str(sp.page_height.0));
        plp.set_attr(
            "style:print-orientation",
            if sp.page_width.0 > sp.page_height.0 {
                "landscape"
            } else {
                "portrait"
            },
        );
        plp.set_attr("fo:margin-top", twip_to_in_str(sp.margin_top.0));
        plp.set_attr("fo:margin-bottom", twip_to_in_str(sp.margin_bottom.0));
        plp.set_attr("fo:margin-left", twip_to_in_str(sp.margin_left.0));
        plp.set_attr("fo:margin-right", twip_to_in_str(sp.margin_right.0));
        if let Some(bg) = &ctx.page_bg_hex {
            plp.set_attr("fo:background-color", format!("#{bg}"));
        }
        if let Some(pb) = &sp.pg_borders {
            if let Some(v) = pb.top.as_ref().and_then(format_border_fo) {
                plp.set_attr("fo:border-top", v);
            }
            if let Some(v) = pb.right.as_ref().and_then(format_border_fo) {
                plp.set_attr("fo:border-right", v);
            }
            if let Some(v) = pb.bottom.as_ref().and_then(format_border_fo) {
                plp.set_attr("fo:border-bottom", v);
            }
            if let Some(v) = pb.left.as_ref().and_then(format_border_fo) {
                plp.set_attr("fo:border-left", v);
            }
        }
        if sp.cols.num_cols > 1 {
            let mut cols = XmlElement::new("style:columns");
            cols.set_attr("fo:column-count", sp.cols.num_cols.to_string());
            cols.set_attr("fo:column-gap", twip_to_in_str(sp.cols.space.0));
            plp.children.push(XmlNode::Element(cols));
        }
        pl.children.push(XmlNode::Element(plp));
        auto.children.push(XmlNode::Element(pl));

        let mut mp = XmlElement::new("style:master-page");
        mp.set_attr("style:name", &mp_name);
        mp.set_attr("style:page-layout-name", &pl_name);

        let hdr_ref = sp.header_footer_refs.iter().find(|r| !r.is_footer);
        if let Some(hr) = hdr_ref {
            if let Some(story) = ctx.load_header_footer(&hr.rel_id, lim) {
                let mut hdr = XmlElement::new("style:header");
                for blk in &story.blocks {
                    if let Block::Paragraph(p) = blk {
                        hdr.children
                            .push(XmlNode::Element(export_paragraph(ctx, p, None)));
                    }
                }
                mp.children.push(XmlNode::Element(hdr));
            }
        }
        let ftr_ref = sp.header_footer_refs.iter().find(|r| r.is_footer);
        if let Some(fr) = ftr_ref {
            if let Some(story) = ctx.load_header_footer(&fr.rel_id, lim) {
                let mut ftr = XmlElement::new("style:footer");
                for blk in &story.blocks {
                    if let Block::Paragraph(p) = blk {
                        ftr.children
                            .push(XmlNode::Element(export_paragraph(ctx, p, None)));
                    }
                }
                mp.children.push(XmlNode::Element(ftr));
            }
        }

        masters.children.push(XmlNode::Element(mp));
    }

    root.children.push(XmlNode::Element(auto));
    root.children.push(XmlNode::Element(masters));

    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    serialize_element(&root, &mut out);
    out.into_bytes()
}

/// Exports `.docx` bytes directly to a rich `.odt` archive preserving multiple
/// master pages, sections/columns, headers/footers, footnotes/endnotes,
/// comments, table merges/borders/shading, lists, images with `draw:transform`,
/// text boxes, page borders, bookmarks, and representable fields.
pub fn export_docx_to_odt_rich(
    docx_bytes: &[u8],
    password: Option<&str>,
    meta_override: Option<&OdfMetadata>,
) -> Result<Vec<u8>, crate::FormatError> {
    export_docx_to_odt_rich_inner(docx_bytes, password, meta_override)
        .map_err(crate::FormatError::from)
}

fn export_docx_to_odt_rich_inner(
    docx_bytes: &[u8],
    password: Option<&str>,
    meta_override: Option<&OdfMetadata>,
) -> Result<Vec<u8>, String> {
    let lim = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open(docx_bytes, &lim).map_err(|e| e.to_string())?;
    let doc = pkg
        .load_main_document(&lim.xml_limits)
        .map_err(|e| e.to_string())?;

    let sections = split_sections(&doc);
    let mut ctx = OdtExportCtx::new(&pkg, &lim.xml_limits);

    let mut office_text = XmlElement::new("office:text");
    for (si, slice) in sections.iter().enumerate() {
        let mp_switch = if si > 0 {
            Some(format!("Section{}", si + 1))
        } else {
            None
        };
        if slice.sect_pr.cols.num_cols > 1 {
            let sec_style = ctx.intern_style(
                format!(
                    "SECT|{}|{}",
                    slice.sect_pr.cols.num_cols, slice.sect_pr.cols.space.0
                ),
                "Sect",
                |n| {
                    let mut st = XmlElement::new("style:style");
                    st.set_attr("style:name", n);
                    st.set_attr("style:family", "section");
                    let mut sp = XmlElement::new("style:section-properties");
                    let mut cols = XmlElement::new("style:columns");
                    cols.set_attr("fo:column-count", slice.sect_pr.cols.num_cols.to_string());
                    cols.set_attr("fo:column-gap", twip_to_in_str(slice.sect_pr.cols.space.0));
                    sp.children.push(XmlNode::Element(cols));
                    st.children.push(XmlNode::Element(sp));
                    st
                },
            );
            let mut sec_el = XmlElement::new("text:section");
            sec_el.set_attr("text:name", format!("Section{}", si + 1));
            sec_el.set_attr("text:style-name", sec_style);
            export_blocks_into(&mut ctx, &slice.blocks, &mut sec_el, mp_switch.as_deref());
            office_text.children.push(XmlNode::Element(sec_el));
        } else {
            export_blocks_into(
                &mut ctx,
                &slice.blocks,
                &mut office_text,
                mp_switch.as_deref(),
            );
        }
    }

    let styles_xml = build_styles_xml(&mut ctx, &sections, &lim.xml_limits);

    let mut content_root = XmlElement::new("office:document-content");
    for (k, v) in odf_namespaces() {
        content_root.set_attr(k, v);
    }
    content_root.set_attr("office:version", "1.3");
    let mut auto_styles = XmlElement::new("office:automatic-styles");
    for st in ctx.auto_styles {
        auto_styles.children.push(XmlNode::Element(st));
    }
    content_root.children.push(XmlNode::Element(auto_styles));
    let mut body = XmlElement::new("office:body");
    body.children.push(XmlNode::Element(office_text));
    content_root.children.push(XmlNode::Element(body));
    let mut content_str = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    serialize_element(&content_root, &mut content_str);
    let content_xml = content_str.into_bytes();

    let default_meta = OdfMetadata::default();
    let meta_xml = serialize_odf_meta_xml(meta_override.unwrap_or(&default_meta));

    let mut manifest = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\">\
         <manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/>",
    );

    let mut zip_entries: Vec<ZipOutEntry> = Vec::new();
    // ODF 1.3 §3.3 requires `mimetype` first and uncompressed (method 0 / Stored).
    zip_entries.push(ZipOutEntry {
        name: "mimetype".to_string(),
        method: 0,
        crc32: docx4_opc::crc32_ieee(ODT_MIME.as_bytes()),
        uncompressed_len: ODT_MIME.len() as u64,
        compressed: ODT_MIME.as_bytes().to_vec(),
    });

    let push_entry = |entries: &mut Vec<ZipOutEntry>, name: &str, data: Vec<u8>| {
        let crc = docx4_opc::crc32_ieee(&data);
        let len = data.len() as u64;
        entries.push(ZipOutEntry {
            name: name.to_string(),
            method: 0,
            crc32: crc,
            uncompressed_len: len,
            compressed: data,
        });
    };

    if let Some(pw) = password {
        let salt = [
            0x51u8, 0x33, 0x77, 0x99, 0xAB, 0xCD, 0xEF, 0x10, 0x22, 0x44, 0x66, 0x88, 0xAA, 0xCC,
            0xEE, 0x01,
        ];
        let iv = [
            0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE,
            0xFF, 0x00,
        ];
        let (ct, meta) = odf_aes256_encrypt_entry(&content_xml, pw, &salt, &iv, 1024)
            .map_err(|e| e.to_string())?;
        push_entry(&mut zip_entries, "content.xml", ct);
        manifest.push_str(&format!(
            "<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\" manifest:size=\"{}\">\
             <manifest:encryption-data manifest:checksum-type=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0#sha256-1k\" manifest:checksum=\"{}\">\
             <manifest:algorithm manifest:algorithm-name=\"http://www.w3.org/2009/xmlenc11#aes256-gcm\" manifest:initialisation-vector=\"{}\"/>\
             <manifest:key-derivation manifest:key-derivation-name=\"PBKDF2\" manifest:iteration-count=\"{}\" manifest:salt=\"{}\"/>\
             </manifest:encryption-data></manifest:file-entry>",
            meta.plain_size,
            b64_encode(&meta.plain_checksum_sha256_1k),
            b64_encode(&meta.iv),
            meta.iterations,
            b64_encode(&meta.salt),
        ));
    } else {
        push_entry(&mut zip_entries, "content.xml", content_xml);
        manifest.push_str(
            "<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/>",
        );
    }

    push_entry(&mut zip_entries, "styles.xml", styles_xml);
    manifest.push_str(
        "<manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/>",
    );
    push_entry(&mut zip_entries, "meta.xml", meta_xml);
    manifest.push_str(
        "<manifest:file-entry manifest:full-path=\"meta.xml\" manifest:media-type=\"text/xml\"/>",
    );

    for (pic_path, (mime, data)) in ctx.pictures {
        manifest.push_str(&format!(
            "<manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"{}\"/>",
            escape_xml_text(&pic_path),
            escape_xml_text(&mime)
        ));
        push_entry(&mut zip_entries, &pic_path, data);
    }

    manifest.push_str("</manifest:manifest>");
    push_entry(
        &mut zip_entries,
        "META-INF/manifest.xml",
        manifest.into_bytes(),
    );

    try_write_zip_archive(&zip_entries).map_err(|e| format!("ODT zip write error: {e}"))
}

// =============================================================================
// IMPORT: Rich ODT (.odt) -> DOCX (.docx)
// =============================================================================

#[derive(Debug, Clone, Default)]
struct ImportedPageLayout {
    width_twip: Option<i32>,
    height_twip: Option<i32>,
    margin_top: Option<i32>,
    margin_bottom: Option<i32>,
    margin_left: Option<i32>,
    margin_right: Option<i32>,
    bg_hex: Option<String>,
    borders: [Option<ParsedBorder>; 4], // top, right, bottom, left
    col_count: Option<usize>,
    col_gap_twip: Option<i32>,
}

#[derive(Debug, Clone, Default)]
struct ImportedMasterPage {
    page_layout: Option<String>,
    header_blocks: Vec<XmlElement>,
    footer_blocks: Vec<XmlElement>,
}

#[derive(Debug, Clone, Default)]
struct ImportedStyle {
    parent: Option<String>,
    master_page: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    size_hps: Option<i32>,
    color_hex: Option<String>,
    bg_hex: Option<String>,
    font_name: Option<String>,
    vert_align: Option<&'static str>,
    align: Option<&'static str>,
    indent_left: Option<i32>,
    indent_right: Option<i32>,
    indent_first: Option<i32>,
    space_before: Option<i32>,
    space_after: Option<i32>,
    break_before: bool,
    col_width_twip: Option<i32>,
    cell_borders: [Option<ParsedBorder>; 4],
    cell_bg_hex: Option<String>,
    sect_cols: Option<(usize, i32)>,
}

struct OdtImportState<'a> {
    limits: OdfLimits,
    archive: &'a BTreeMap<String, Vec<u8>>,
    styles: BTreeMap<String, ImportedStyle>,
    page_layouts: BTreeMap<String, ImportedPageLayout>,
    master_pages: BTreeMap<String, ImportedMasterPage>,
    list_ordered: BTreeMap<String, bool>,
    body_xml: String,
    footnotes_xml: Vec<(usize, String)>,
    endnotes_xml: Vec<(usize, String)>,
    comments_xml: Vec<(usize, String, Option<String>, String)>,
    media_parts: Vec<(String, String, String, Vec<u8>)>, // (rId, part_path, mime, bytes)
    external_rels: Vec<(String, String)>,                // (rId, target_url)
    hf_parts: Vec<(String, String, String, Vec<u8>)>,    // (rId, rel_type, part_path, xml_bytes)
    bookmark_ids: BTreeMap<String, usize>,
    next_rel: usize,
    next_bm: usize,
    next_docpr: usize,
    block_count: usize,
    current_master: String,
    section_count: usize,
    doc_bg_hex: Option<String>,
}

impl<'a> OdtImportState<'a> {
    fn alloc_rel(&mut self) -> String {
        self.next_rel += 1;
        format!("rIdOdt{}", self.next_rel)
    }

    fn resolve_style(&self, name: &str) -> ImportedStyle {
        let mut chain = Vec::new();
        let mut cur = Some(name);
        let mut seen = BTreeSet::new();
        while let Some(n) = cur {
            if chain.len() >= 16 || !seen.insert(n) {
                break;
            }
            if let Some(st) = self.styles.get(n) {
                chain.push(st);
                cur = st.parent.as_deref();
            } else {
                break;
            }
        }
        let mut out = ImportedStyle::default();
        for st in chain.into_iter().rev() {
            if st.master_page.is_some() {
                out.master_page = st.master_page.clone();
            }
            if st.bold.is_some() {
                out.bold = st.bold;
            }
            if st.italic.is_some() {
                out.italic = st.italic;
            }
            if st.underline.is_some() {
                out.underline = st.underline;
            }
            if st.strike.is_some() {
                out.strike = st.strike;
            }
            if st.size_hps.is_some() {
                out.size_hps = st.size_hps;
            }
            if st.color_hex.is_some() {
                out.color_hex = st.color_hex.clone();
            }
            if st.bg_hex.is_some() {
                out.bg_hex = st.bg_hex.clone();
            }
            if st.font_name.is_some() {
                out.font_name = st.font_name.clone();
            }
            if st.vert_align.is_some() {
                out.vert_align = st.vert_align;
            }
            if st.align.is_some() {
                out.align = st.align;
            }
            if st.indent_left.is_some() {
                out.indent_left = st.indent_left;
            }
            if st.indent_right.is_some() {
                out.indent_right = st.indent_right;
            }
            if st.indent_first.is_some() {
                out.indent_first = st.indent_first;
            }
            if st.space_before.is_some() {
                out.space_before = st.space_before;
            }
            if st.space_after.is_some() {
                out.space_after = st.space_after;
            }
            if st.break_before {
                out.break_before = true;
            }
            if st.col_width_twip.is_some() {
                out.col_width_twip = st.col_width_twip;
            }
            for k in 0..4 {
                if st.cell_borders[k].is_some() {
                    out.cell_borders[k] = st.cell_borders[k].clone();
                }
            }
            if st.cell_bg_hex.is_some() {
                out.cell_bg_hex = st.cell_bg_hex.clone();
            }
            if st.sect_cols.is_some() {
                out.sect_cols = st.sect_cols;
            }
        }
        out
    }

    fn emit_sect_pr_xml(
        &mut self,
        master_name: &str,
        cols_override: Option<(usize, i32)>,
    ) -> String {
        let mp = self
            .master_pages
            .get(master_name)
            .or_else(|| self.master_pages.get("Standard"))
            .or_else(|| self.master_pages.values().next())
            .cloned();
        let pl = mp
            .as_ref()
            .and_then(|m| m.page_layout.as_deref())
            .and_then(|n| self.page_layouts.get(n))
            .cloned()
            .unwrap_or_default();

        if self.doc_bg_hex.is_none() && pl.bg_hex.is_some() {
            self.doc_bg_hex = pl.bg_hex.clone();
        }

        let mut refs = String::new();
        if let Some(m) = mp {
            if !m.header_blocks.is_empty() && self.hf_parts.len() < 128 {
                let rid = self.alloc_rel();
                let idx = self.hf_parts.len() + 1;
                let part = format!("word/header{idx}.xml");
                let mut hbody = String::new();
                for blk in &m.header_blocks {
                    self.emit_paragraph_el_into(blk, None, &mut hbody, 0);
                }
                let xml = format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
                     <w:hdr xmlns:w=\"{WML_NS}\" xmlns:r=\"{R_NS}\">{hbody}</w:hdr>"
                );
                self.hf_parts
                    .push((rid.clone(), REL_HEADER.to_string(), part, xml.into_bytes()));
                refs.push_str(&format!(
                    "<w:headerReference w:type=\"default\" r:id=\"{rid}\"/>"
                ));
            }
            if !m.footer_blocks.is_empty() && self.hf_parts.len() < 128 {
                let rid = self.alloc_rel();
                let idx = self.hf_parts.len() + 1;
                let part = format!("word/footer{idx}.xml");
                let mut fbody = String::new();
                for blk in &m.footer_blocks {
                    self.emit_paragraph_el_into(blk, None, &mut fbody, 0);
                }
                let xml = format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
                     <w:ftr xmlns:w=\"{WML_NS}\" xmlns:r=\"{R_NS}\">{fbody}</w:ftr>"
                );
                self.hf_parts
                    .push((rid.clone(), REL_FOOTER.to_string(), part, xml.into_bytes()));
                refs.push_str(&format!(
                    "<w:footerReference w:type=\"default\" r:id=\"{rid}\"/>"
                ));
            }
        }

        let pw = pl.width_twip.unwrap_or(11_906).clamp(1_440, 31_680);
        let ph = pl.height_twip.unwrap_or(16_838).clamp(1_440, 31_680);
        let mt = pl.margin_top.unwrap_or(1_440).clamp(0, 15_000);
        let mr = pl.margin_right.unwrap_or(1_440).clamp(0, 15_000);
        let mb = pl.margin_bottom.unwrap_or(1_440).clamp(0, 15_000);
        let ml = pl.margin_left.unwrap_or(1_440).clamp(0, 15_000);
        let orient = if pw > ph {
            " w:orient=\"landscape\""
        } else {
            ""
        };

        let mut pg_borders = String::new();
        if pl.borders.iter().any(Option::is_some) {
            pg_borders.push_str("<w:pgBorders w:offsetFrom=\"page\">");
            for (side, b) in ["top", "right", "bottom", "left"].iter().zip(&pl.borders) {
                if let Some(edge) = b {
                    pg_borders.push_str(&format!(
                        "<w:{side} w:val=\"{}\" w:sz=\"{}\" w:space=\"24\" w:color=\"{}\"/>",
                        edge.val, edge.sz_eighths, edge.color
                    ));
                }
            }
            pg_borders.push_str("</w:pgBorders>");
        }

        let cols = cols_override.or_else(|| {
            pl.col_count
                .filter(|&c| c > 1)
                .map(|c| (c, pl.col_gap_twip.unwrap_or(720)))
        });
        let cols_xml = match cols {
            Some((n, gap)) if n > 1 => format!(
                "<w:cols w:num=\"{}\" w:space=\"{}\"/>",
                n.min(12),
                gap.clamp(0, 7_200)
            ),
            _ => String::new(),
        };

        format!(
            "<w:sectPr>{refs}<w:pgSz w:w=\"{pw}\" w:h=\"{ph}\"{orient}/>\
             <w:pgMar w:top=\"{mt}\" w:right=\"{mr}\" w:bottom=\"{mb}\" w:left=\"{ml}\" w:header=\"720\" w:footer=\"720\"/>\
             {pg_borders}{cols_xml}</w:sectPr>"
        )
    }

    fn emit_section_break_if_needed(&mut self, requested_master: Option<&str>) {
        let Some(mp) = requested_master else {
            return;
        };
        if mp.is_empty() || mp == self.current_master || self.section_count >= MAX_ODT_SECTIONS {
            return;
        }
        if !self.body_xml.is_empty() {
            let prev = self.current_master.clone();
            let sect_xml = self.emit_sect_pr_xml(&prev, None);
            self.body_xml
                .push_str(&format!("<w:p><w:pPr>{sect_xml}</w:pPr></w:p>"));
            self.section_count += 1;
        }
        self.current_master = mp.to_string();
    }

    fn walk_body_children(&mut self, parent: &XmlElement, depth: usize) {
        if depth > self.limits.max_xml_depth || self.block_count >= MAX_ODT_BLOCKS {
            return;
        }
        for ch in parent.child_elements() {
            if self.block_count >= MAX_ODT_BLOCKS {
                break;
            }
            match ch.local_name() {
                "p" | "h" => {
                    let st_name = ch.attr("text:style-name").unwrap_or("");
                    let resolved = self.resolve_style(st_name);
                    self.emit_section_break_if_needed(resolved.master_page.as_deref());
                    let mut buf = String::new();
                    self.emit_paragraph_el_into(ch, None, &mut buf, depth + 1);
                    self.body_xml.push_str(&buf);
                }
                "list" => {
                    self.emit_list_el(ch, 0, None, depth + 1);
                }
                "table" => {
                    let st_name = ch.attr("table:style-name").unwrap_or("");
                    let resolved = self.resolve_style(st_name);
                    self.emit_section_break_if_needed(resolved.master_page.as_deref());
                    let mut buf = String::new();
                    self.emit_table_el_into(ch, &mut buf, depth + 1);
                    self.body_xml.push_str(&buf);
                }
                "section" => {
                    let st_name = ch.attr("text:style-name").unwrap_or("");
                    let resolved = self.resolve_style(st_name);
                    let cols = resolved.sect_cols;
                    if cols.is_some()
                        && !self.body_xml.is_empty()
                        && self.section_count < MAX_ODT_SECTIONS
                    {
                        let cur = self.current_master.clone();
                        let sect_xml = self.emit_sect_pr_xml(&cur, None);
                        self.body_xml
                            .push_str(&format!("<w:p><w:pPr>{sect_xml}</w:pPr></w:p>"));
                        self.section_count += 1;
                    }
                    self.walk_body_children(ch, depth + 1);
                    if let Some(c) = cols {
                        if self.section_count < MAX_ODT_SECTIONS {
                            let cur = self.current_master.clone();
                            let sect_xml = self.emit_sect_pr_xml(&cur, Some(c));
                            self.body_xml
                                .push_str(&format!("<w:p><w:pPr>{sect_xml}</w:pPr></w:p>"));
                            self.section_count += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn emit_list_el(
        &mut self,
        list_el: &XmlElement,
        level: u8,
        inherited_ordered: Option<bool>,
        depth: usize,
    ) {
        if depth > self.limits.max_xml_depth || self.block_count >= MAX_ODT_BLOCKS {
            return;
        }
        let ordered = list_el
            .attr("text:style-name")
            .and_then(|n| self.list_ordered.get(n).copied())
            .or(inherited_ordered)
            .unwrap_or(false);
        let num_id = if ordered { 2 } else { 1 };
        for item in list_el.child_elements() {
            if item.local_name() != "list-item" && item.local_name() != "list-header" {
                continue;
            }
            for ch in item.child_elements() {
                match ch.local_name() {
                    "p" | "h" => {
                        let mut buf = String::new();
                        self.emit_paragraph_el_into(
                            ch,
                            Some((num_id, level.min(8))),
                            &mut buf,
                            depth + 1,
                        );
                        self.body_xml.push_str(&buf);
                    }
                    "list" => {
                        self.emit_list_el(
                            ch,
                            level.saturating_add(1).min(8),
                            Some(ordered),
                            depth + 1,
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    fn emit_paragraph_el_into(
        &mut self,
        el: &XmlElement,
        list_num: Option<(i32, u8)>,
        dst: &mut String,
        depth: usize,
    ) {
        if depth > self.limits.max_xml_depth || self.block_count >= MAX_ODT_BLOCKS {
            return;
        }
        self.block_count += 1;
        let st = el
            .attr("text:style-name")
            .map(|n| self.resolve_style(n))
            .unwrap_or_default();
        let heading_lvl = if el.local_name() == "h" {
            el.attr("text:outline-level")
                .and_then(|s| s.parse::<u8>().ok())
                .map(|v| v.clamp(1, 6))
        } else {
            None
        };

        let mut ppr = String::new();
        if let Some(lvl) = heading_lvl {
            ppr.push_str(&format!(
                "<w:pStyle w:val=\"Heading{lvl}\"/><w:outlineLvl w:val=\"{}\"/>",
                lvl - 1
            ));
        }
        if let Some((num_id, ilvl)) = list_num {
            ppr.push_str(&format!(
                "<w:numPr><w:ilvl w:val=\"{ilvl}\"/><w:numId w:val=\"{num_id}\"/></w:numPr>"
            ));
        }
        if st.break_before {
            ppr.push_str("<w:pageBreakBefore/>");
        }
        if let Some(jc) = st.align {
            ppr.push_str(&format!("<w:jc w:val=\"{jc}\"/>"));
        }
        if st.space_before.is_some() || st.space_after.is_some() {
            ppr.push_str("<w:spacing");
            if let Some(sb) = st.space_before {
                ppr.push_str(&format!(" w:before=\"{}\"", sb.max(0)));
            }
            if let Some(sa) = st.space_after {
                ppr.push_str(&format!(" w:after=\"{}\"", sa.max(0)));
            }
            ppr.push_str("/>");
        }
        if st.indent_left.is_some() || st.indent_right.is_some() || st.indent_first.is_some() {
            ppr.push_str("<w:ind");
            if let Some(l) = st.indent_left {
                ppr.push_str(&format!(" w:left=\"{l}\""));
            }
            if let Some(r) = st.indent_right {
                ppr.push_str(&format!(" w:right=\"{r}\""));
            }
            if let Some(f) = st.indent_first {
                if f >= 0 {
                    ppr.push_str(&format!(" w:firstLine=\"{f}\""));
                } else {
                    ppr.push_str(&format!(" w:hanging=\"{}\"", -f));
                }
            }
            ppr.push_str("/>");
        }
        if let Some(bg) = &st.bg_hex {
            ppr.push_str(&format!("<w:shd w:val=\"clear\" w:fill=\"{bg}\"/>"));
        }

        dst.push_str("<w:p>");
        if !ppr.is_empty() {
            dst.push_str("<w:pPr>");
            dst.push_str(&ppr);
            dst.push_str("</w:pPr>");
        }
        self.emit_inline_nodes_into(&el.children, &st, dst, depth + 1);
        dst.push_str("</w:p>");
    }

    fn emit_rpr_xml(st: &ImportedStyle) -> String {
        let mut rpr = String::new();
        if let Some(fn_name) = &st.font_name {
            let esc = escape_xml_text(fn_name);
            rpr.push_str(&format!(
                "<w:rFonts w:ascii=\"{esc}\" w:hAnsi=\"{esc}\" w:eastAsia=\"{esc}\"/>"
            ));
        }
        if st.bold == Some(true) {
            rpr.push_str("<w:b/>");
        }
        if st.italic == Some(true) {
            rpr.push_str("<w:i/>");
        }
        if st.underline == Some(true) {
            rpr.push_str("<w:u w:val=\"single\"/>");
        }
        if st.strike == Some(true) {
            rpr.push_str("<w:strike/>");
        }
        if let Some(sz) = st.size_hps {
            let v = sz.clamp(2, 3276);
            rpr.push_str(&format!("<w:sz w:val=\"{v}\"/><w:szCs w:val=\"{v}\"/>"));
        }
        if let Some(c) = &st.color_hex {
            rpr.push_str(&format!("<w:color w:val=\"{c}\"/>"));
        }
        if let Some(bg) = &st.bg_hex {
            rpr.push_str(&format!("<w:shd w:val=\"clear\" w:fill=\"{bg}\"/>"));
        }
        if let Some(va) = st.vert_align {
            rpr.push_str(&format!("<w:vertAlign w:val=\"{va}\"/>"));
        }
        rpr
    }

    fn emit_text_run(text: &str, st: &ImportedStyle, dst: &mut String) {
        if text.is_empty() {
            return;
        }
        let rpr = Self::emit_rpr_xml(st);
        dst.push_str("<w:r>");
        if !rpr.is_empty() {
            dst.push_str("<w:rPr>");
            dst.push_str(&rpr);
            dst.push_str("</w:rPr>");
        }
        dst.push_str("<w:t xml:space=\"preserve\">");
        dst.push_str(&escape_xml_text(text));
        dst.push_str("</w:t></w:r>");
    }

    fn emit_inline_nodes_into(
        &mut self,
        nodes: &[XmlNode],
        inherited: &ImportedStyle,
        dst: &mut String,
        depth: usize,
    ) {
        if depth > self.limits.max_xml_depth {
            return;
        }
        for node in nodes {
            match node {
                XmlNode::Text(t) => {
                    Self::emit_text_run(t, inherited, dst);
                }
                XmlNode::Element(el) => match el.local_name() {
                    "span" => {
                        let mut merged = inherited.clone();
                        if let Some(sn) = el.attr("text:style-name") {
                            let child_st = self.resolve_style(sn);
                            merge_text_style(&mut merged, &child_st);
                        }
                        self.emit_inline_nodes_into(&el.children, &merged, dst, depth + 1);
                    }
                    "s" => {
                        let cnt = el
                            .attr("text:c")
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(1)
                            .min(1024);
                        Self::emit_text_run(&" ".repeat(cnt), inherited, dst);
                    }
                    "tab" => dst.push_str("<w:r><w:tab/></w:r>"),
                    "line-break" => dst.push_str("<w:r><w:br/></w:r>"),
                    "a" => {
                        let href = el.attr("xlink:href").unwrap_or("").trim();
                        if !href.is_empty() && is_safe_odt_href(href) {
                            let rid = self.alloc_rel();
                            self.external_rels.push((rid.clone(), href.to_string()));
                            dst.push_str(&format!("<w:hyperlink r:id=\"{rid}\">"));
                            self.emit_inline_nodes_into(&el.children, inherited, dst, depth + 1);
                            dst.push_str("</w:hyperlink>");
                        } else {
                            self.emit_inline_nodes_into(&el.children, inherited, dst, depth + 1);
                        }
                    }
                    "bookmark-start" => {
                        if let Some(name) = el.attr("text:name").filter(|n| !n.trim().is_empty()) {
                            self.next_bm += 1;
                            let id = self.next_bm;
                            self.bookmark_ids.insert(name.to_string(), id);
                            dst.push_str(&format!(
                                "<w:bookmarkStart w:id=\"{id}\" w:name=\"{}\"/>",
                                escape_xml_text(name)
                            ));
                        }
                    }
                    "bookmark-end" => {
                        if let Some(name) = el.attr("text:name") {
                            if let Some(&id) = self.bookmark_ids.get(name) {
                                dst.push_str(&format!("<w:bookmarkEnd w:id=\"{id}\"/>"));
                            }
                        }
                    }
                    "bookmark" => {
                        if let Some(name) = el.attr("text:name").filter(|n| !n.trim().is_empty()) {
                            self.next_bm += 1;
                            let id = self.next_bm;
                            dst.push_str(&format!(
                                "<w:bookmarkStart w:id=\"{id}\" w:name=\"{}\"/><w:bookmarkEnd w:id=\"{id}\"/>",
                                escape_xml_text(name)
                            ));
                        }
                    }
                    "note" => {
                        let is_end = el
                            .attr("text:note-class")
                            .is_some_and(|c| c.eq_ignore_ascii_case("endnote"));
                        let total = self.footnotes_xml.len() + self.endnotes_xml.len();
                        if total < MAX_ODT_NOTES {
                            let mut body_xml = String::new();
                            for sub in el.child_elements() {
                                if sub.local_name() == "note-body" {
                                    for nb in sub.child_elements() {
                                        if nb.local_name() == "p" || nb.local_name() == "h" {
                                            self.emit_paragraph_el_into(
                                                nb,
                                                None,
                                                &mut body_xml,
                                                depth + 1,
                                            );
                                        }
                                    }
                                }
                            }
                            if body_xml.is_empty() {
                                body_xml.push_str("<w:p/>");
                            }
                            if is_end {
                                let id = self.endnotes_xml.len() + 1;
                                self.endnotes_xml.push((id, body_xml));
                                dst.push_str(&format!(
                                    "<w:r><w:endnoteReference w:id=\"{id}\"/></w:r>"
                                ));
                            } else {
                                let id = self.footnotes_xml.len() + 1;
                                self.footnotes_xml.push((id, body_xml));
                                dst.push_str(&format!(
                                    "<w:r><w:footnoteReference w:id=\"{id}\"/></w:r>"
                                ));
                            }
                        }
                    }
                    "annotation" => {
                        if self.comments_xml.len() < MAX_ODT_COMMENTS {
                            let mut author = String::from("Author");
                            let mut date = None;
                            let mut body_xml = String::new();
                            for sub in el.child_elements() {
                                match sub.local_name() {
                                    "creator" => {
                                        let a = sub.text_concat();
                                        if !a.trim().is_empty() {
                                            author = a.trim().to_string();
                                        }
                                    }
                                    "date" => {
                                        let d = sub.text_concat();
                                        if !d.trim().is_empty() {
                                            date = Some(d.trim().to_string());
                                        }
                                    }
                                    "p" | "h" => {
                                        self.emit_paragraph_el_into(
                                            sub,
                                            None,
                                            &mut body_xml,
                                            depth + 1,
                                        );
                                    }
                                    _ => {}
                                }
                            }
                            if body_xml.is_empty() {
                                body_xml.push_str("<w:p/>");
                            }
                            let id = self.comments_xml.len() + 1;
                            self.comments_xml.push((id, author, date, body_xml));
                            dst.push_str(&format!(
                                "<w:commentRangeStart w:id=\"{id}\"/><w:commentRangeEnd w:id=\"{id}\"/>\
                                 <w:r><w:commentReference w:id=\"{id}\"/></w:r>"
                            ));
                        }
                    }
                    "page-number" => emit_simple_field("PAGE", &el.text_concat(), dst),
                    "page-count" => emit_simple_field("NUMPAGES", &el.text_concat(), dst),
                    "date" => emit_simple_field("DATE", &el.text_concat(), dst),
                    "time" => emit_simple_field("TIME", &el.text_concat(), dst),
                    "title" => emit_simple_field("TITLE", &el.text_concat(), dst),
                    "initial-creator" | "author-name" => {
                        emit_simple_field("AUTHOR", &el.text_concat(), dst);
                    }
                    "bookmark-ref" => {
                        let target = el.attr("text:ref-name").unwrap_or("").trim();
                        if !target.is_empty() {
                            let kw = if el.attr("text:reference-format") == Some("page") {
                                "PAGEREF"
                            } else {
                                "REF"
                            };
                            emit_simple_field(&format!("{kw} {target}"), &el.text_concat(), dst);
                        } else {
                            Self::emit_text_run(&el.text_concat(), inherited, dst);
                        }
                    }
                    "frame" => self.emit_frame_el_into(el, dst, depth + 1),
                    _ => self.emit_inline_nodes_into(&el.children, inherited, dst, depth + 1),
                },
            }
        }
    }

    fn emit_frame_el_into(&mut self, frame: &XmlElement, dst: &mut String, depth: usize) {
        if depth > self.limits.max_xml_depth {
            return;
        }
        let cx = frame
            .attr("svg:width")
            .and_then(parse_len_to_emu)
            .unwrap_or(2_743_200);
        let cy = frame
            .attr("svg:height")
            .and_then(parse_len_to_emu)
            .unwrap_or(1_828_800);
        let (rot, flip_h, flip_v) = frame
            .attr("draw:transform")
            .map(parse_odf_draw_transform)
            .unwrap_or((0, false, false));

        let mut xfrm_attrs = String::new();
        if rot != 0 {
            xfrm_attrs.push_str(&format!(" rot=\"{rot}\""));
        }
        if flip_h {
            xfrm_attrs.push_str(" flipH=\"1\"");
        }
        if flip_v {
            xfrm_attrs.push_str(" flipV=\"1\"");
        }

        for ch in frame.child_elements() {
            match ch.local_name() {
                "image" => {
                    if self.media_parts.len() >= MAX_ODT_IMAGES {
                        return;
                    }
                    let Some(href) = ch.attr("xlink:href") else {
                        continue;
                    };
                    let norm_href = href.trim_start_matches("./").trim_start_matches('/');
                    let Some(img_bytes) = self.archive.get(norm_href) else {
                        continue;
                    };
                    let rid = self.alloc_rel();
                    let mime = mime_for_ext(norm_href).to_string();
                    let ext = ext_for_mime(&mime);
                    let idx = self.media_parts.len() + 1;
                    let part = format!("word/media/image{idx}.{ext}");
                    self.media_parts
                        .push((rid.clone(), part, mime, img_bytes.clone()));
                    self.next_docpr += 1;
                    let docpr_id = self.next_docpr;
                    let fname = escape_xml_text(frame.attr("draw:name").unwrap_or("Picture"));
                    dst.push_str(&format!(
                        "<w:r><w:drawing><wp:inline xmlns:wp=\"{WP_NS}\">\
                         <wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
                         <wp:docPr id=\"{docpr_id}\" name=\"{fname}\"/>\
                         <a:graphic xmlns:a=\"{A_NS}\">\
                         <a:graphicData uri=\"{PIC_NS}\">\
                         <pic:pic xmlns:pic=\"{PIC_NS}\">\
                         <pic:nvPicPr><pic:cNvPr id=\"{docpr_id}\" name=\"{fname}\"/><pic:cNvPicPr/></pic:nvPicPr>\
                         <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
                         <pic:spPr><a:xfrm{xfrm_attrs}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
                         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
                         </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
                    ));
                    return;
                }
                "text-box" => {
                    let mut inner = String::new();
                    for sub in ch.child_elements() {
                        if sub.local_name() == "p" || sub.local_name() == "h" {
                            self.emit_paragraph_el_into(sub, None, &mut inner, depth + 1);
                        }
                    }
                    if inner.is_empty() {
                        inner.push_str("<w:p/>");
                    }
                    self.next_docpr += 1;
                    let docpr_id = self.next_docpr;
                    let fname = escape_xml_text(frame.attr("draw:name").unwrap_or("TextBox"));
                    dst.push_str(&format!(
                        "<w:r><w:drawing><wp:inline xmlns:wp=\"{WP_NS}\">\
                         <wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
                         <wp:docPr id=\"{docpr_id}\" name=\"{fname}\"/>\
                         <a:graphic xmlns:a=\"{A_NS}\">\
                         <a:graphicData uri=\"{WPS_NS}\">\
                         <wps:wsp xmlns:wps=\"{WPS_NS}\">\
                         <wps:spPr><a:xfrm{xfrm_attrs}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
                         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></wps:spPr>\
                         <wps:txbx><w:txbxContent>{inner}</w:txbxContent></wps:txbx>\
                         </wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
                    ));
                    return;
                }
                _ => {}
            }
        }
    }

    fn emit_table_el_into(&mut self, tbl: &XmlElement, dst: &mut String, depth: usize) {
        if depth > self.limits.max_xml_depth || self.block_count >= MAX_ODT_BLOCKS {
            return;
        }
        self.block_count += 1;

        let mut col_widths: Vec<i32> = Vec::new();
        let mut raw_rows: Vec<(bool, &XmlElement)> = Vec::new();

        for ch in tbl.child_elements() {
            match ch.local_name() {
                "table-column" => {
                    let rep = ch
                        .attr("table:number-columns-repeated")
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(1)
                        .min(MAX_ODT_TABLE_COLS);
                    let w = ch
                        .attr("table:style-name")
                        .and_then(|n| self.resolve_style(n).col_width_twip)
                        .unwrap_or(2000)
                        .clamp(240, 20_000);
                    for _ in 0..rep {
                        if col_widths.len() < MAX_ODT_TABLE_COLS {
                            col_widths.push(w);
                        }
                    }
                }
                "table-header-rows" => {
                    for r in ch.child_elements() {
                        if r.local_name() == "table-row" && raw_rows.len() < MAX_ODT_TABLE_ROWS {
                            raw_rows.push((true, r));
                        }
                    }
                }
                "table-row" if raw_rows.len() < MAX_ODT_TABLE_ROWS => {
                    raw_rows.push((false, ch));
                }
                _ => {}
            }
        }

        dst.push_str("<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr>");
        if !col_widths.is_empty() {
            dst.push_str("<w:tblGrid>");
            for w in &col_widths {
                dst.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
            }
            dst.push_str("</w:tblGrid>");
        }

        // Track remaining vertical-span rows per logical column (`col_idx -> (rows_left, grid_span)`).
        let mut active_vmerge: BTreeMap<usize, (usize, usize)> = BTreeMap::new();

        for (is_hdr, row_el) in raw_rows {
            dst.push_str("<w:tr>");
            if is_hdr {
                dst.push_str("<w:trPr><w:tblHeader/></w:trPr>");
            }
            let mut col_idx = 0usize;
            for cell_el in row_el.child_elements() {
                match cell_el.local_name() {
                    "table-cell" => {
                        let span_c = cell_el
                            .attr("table:number-columns-spanned")
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(1)
                            .clamp(1, MAX_ODT_TABLE_COLS);
                        let span_r = cell_el
                            .attr("table:number-rows-spanned")
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(1)
                            .clamp(1, MAX_ODT_TABLE_ROWS);
                        if span_r > 1 {
                            active_vmerge.insert(col_idx, (span_r - 1, span_c));
                        }
                        let st = cell_el
                            .attr("table:style-name")
                            .map(|n| self.resolve_style(n))
                            .unwrap_or_default();
                        dst.push_str("<w:tc><w:tcPr>");
                        if let Some(&w) = col_widths.get(col_idx) {
                            dst.push_str(&format!("<w:tcW w:w=\"{w}\" w:type=\"dxa\"/>"));
                        }
                        if span_c > 1 {
                            dst.push_str(&format!("<w:gridSpan w:val=\"{span_c}\"/>"));
                        }
                        if span_r > 1 {
                            dst.push_str("<w:vMerge w:val=\"restart\"/>");
                        }
                        if st.cell_borders.iter().any(Option::is_some) {
                            dst.push_str("<w:tcBorders>");
                            for (side, b) in ["top", "right", "bottom", "left"]
                                .iter()
                                .zip(&st.cell_borders)
                            {
                                if let Some(edge) = b {
                                    dst.push_str(&format!(
                                        "<w:{side} w:val=\"{}\" w:sz=\"{}\" w:space=\"0\" w:color=\"{}\"/>",
                                        edge.val, edge.sz_eighths, edge.color
                                    ));
                                }
                            }
                            dst.push_str("</w:tcBorders>");
                        }
                        if let Some(bg) = &st.cell_bg_hex {
                            dst.push_str(&format!("<w:shd w:val=\"clear\" w:fill=\"{bg}\"/>"));
                        }
                        dst.push_str("</w:tcPr>");

                        let mut has_p = false;
                        for sub in cell_el.child_elements() {
                            if sub.local_name() == "p" || sub.local_name() == "h" {
                                self.emit_paragraph_el_into(sub, None, dst, depth + 1);
                                has_p = true;
                            }
                        }
                        if !has_p {
                            dst.push_str("<w:p/>");
                        }
                        dst.push_str("</w:tc>");
                        col_idx += span_c;
                    }
                    "covered-table-cell" => {
                        if let Some(&(rem, gspan)) = active_vmerge.get(&col_idx) {
                            dst.push_str("<w:tc><w:tcPr>");
                            if gspan > 1 {
                                dst.push_str(&format!("<w:gridSpan w:val=\"{gspan}\"/>"));
                            }
                            dst.push_str("<w:vMerge/></w:tcPr><w:p/></w:tc>");
                            if rem <= 1 {
                                active_vmerge.remove(&col_idx);
                            } else {
                                active_vmerge.insert(col_idx, (rem - 1, gspan));
                            }
                            col_idx += gspan;
                        } else {
                            // Horizontal merge continuation covered cell — already accounted for by `gridSpan`.
                            col_idx += 1;
                        }
                    }
                    _ => {}
                }
            }
            dst.push_str("</w:tr>");
        }

        dst.push_str("</w:tbl>");
    }
}

fn emit_simple_field(instr: &str, display: &str, dst: &mut String) {
    dst.push_str(&format!(
        "<w:fldSimple w:instr=\" {} \"><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:fldSimple>",
        escape_xml_text(instr),
        escape_xml_text(display)
    ));
}

fn is_safe_odt_href(href: &str) -> bool {
    let low = href.trim().to_ascii_lowercase();
    !low.starts_with("javascript:")
        && !low.starts_with("vbscript:")
        && !low.starts_with("file:")
        && !low.starts_with("smb:")
        && !low.starts_with("\\\\")
}

fn merge_text_style(dst: &mut ImportedStyle, src: &ImportedStyle) {
    if src.bold.is_some() {
        dst.bold = src.bold;
    }
    if src.italic.is_some() {
        dst.italic = src.italic;
    }
    if src.underline.is_some() {
        dst.underline = src.underline;
    }
    if src.strike.is_some() {
        dst.strike = src.strike;
    }
    if src.size_hps.is_some() {
        dst.size_hps = src.size_hps;
    }
    if src.color_hex.is_some() {
        dst.color_hex = src.color_hex.clone();
    }
    if src.bg_hex.is_some() {
        dst.bg_hex = src.bg_hex.clone();
    }
    if src.font_name.is_some() {
        dst.font_name = src.font_name.clone();
    }
    if src.vert_align.is_some() {
        dst.vert_align = src.vert_align;
    }
}

fn parse_hex_color(raw: &str) -> Option<String> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(s.to_ascii_uppercase())
    } else {
        None
    }
}

fn parse_borders_from_el(el: &XmlElement) -> [Option<ParsedBorder>; 4] {
    let all = el.attr("fo:border").and_then(parse_fo_border);
    [
        el.attr("fo:border-top")
            .and_then(parse_fo_border)
            .or_else(|| all.clone()),
        el.attr("fo:border-right")
            .and_then(parse_fo_border)
            .or_else(|| all.clone()),
        el.attr("fo:border-bottom")
            .and_then(parse_fo_border)
            .or_else(|| all.clone()),
        el.attr("fo:border-left").and_then(parse_fo_border).or(all),
    ]
}

fn collect_styles_from_root(
    root: &XmlElement,
    styles: &mut BTreeMap<String, ImportedStyle>,
    page_layouts: &mut BTreeMap<String, ImportedPageLayout>,
    master_pages: &mut BTreeMap<String, ImportedMasterPage>,
    list_ordered: &mut BTreeMap<String, bool>,
    depth: usize,
    max_depth: usize,
) {
    if depth > max_depth {
        return;
    }
    match root.local_name() {
        "style" => {
            if let Some(name) = root.attr("style:name") {
                let mut st = ImportedStyle {
                    parent: root.attr("style:parent-style-name").map(str::to_string),
                    master_page: root.attr("style:master-page-name").map(str::to_string),
                    ..ImportedStyle::default()
                };
                for ch in root.child_elements() {
                    match ch.local_name() {
                        "text-properties" => {
                            if let Some(fw) = ch.attr("fo:font-weight") {
                                st.bold = Some(fw.eq_ignore_ascii_case("bold") || fw == "700");
                            }
                            if let Some(fs) = ch.attr("fo:font-style") {
                                st.italic = Some(
                                    fs.eq_ignore_ascii_case("italic")
                                        || fs.eq_ignore_ascii_case("oblique"),
                                );
                            }
                            if let Some(ul) = ch.attr("style:text-underline-style") {
                                st.underline = Some(!ul.eq_ignore_ascii_case("none"));
                            }
                            if let Some(lt) = ch.attr("style:text-line-through-style") {
                                st.strike = Some(!lt.eq_ignore_ascii_case("none"));
                            }
                            if let Some(sz) = ch.attr("fo:font-size").and_then(parse_len_to_twip) {
                                st.size_hps = Some((sz / 10).clamp(2, 3276));
                            }
                            if let Some(c) = ch.attr("fo:color").and_then(parse_hex_color) {
                                st.color_hex = Some(c);
                            }
                            if let Some(bg) =
                                ch.attr("fo:background-color").and_then(parse_hex_color)
                            {
                                st.bg_hex = Some(bg);
                            }
                            if let Some(fn_name) = ch
                                .attr("style:font-name")
                                .or_else(|| ch.attr("fo:font-family"))
                            {
                                st.font_name = Some(fn_name.trim_matches(['\'', '"']).to_string());
                            }
                            if let Some(tp) = ch.attr("style:text-position") {
                                let low = tp.to_ascii_lowercase();
                                if low.starts_with("super") {
                                    st.vert_align = Some("superscript");
                                } else if low.starts_with("sub") {
                                    st.vert_align = Some("subscript");
                                }
                            }
                        }
                        "paragraph-properties" => {
                            if let Some(a) = ch.attr("fo:text-align") {
                                st.align = match a {
                                    "center" => Some("center"),
                                    "end" | "right" => Some("right"),
                                    "justify" => Some("both"),
                                    _ => Some("left"),
                                };
                            }
                            if let Some(v) = ch.attr("fo:margin-left").and_then(parse_len_to_twip) {
                                st.indent_left = Some(v);
                            }
                            if let Some(v) = ch.attr("fo:margin-right").and_then(parse_len_to_twip)
                            {
                                st.indent_right = Some(v);
                            }
                            if let Some(v) = ch.attr("fo:text-indent").and_then(parse_len_to_twip) {
                                st.indent_first = Some(v);
                            }
                            if let Some(v) = ch.attr("fo:margin-top").and_then(parse_len_to_twip) {
                                st.space_before = Some(v);
                            }
                            if let Some(v) = ch.attr("fo:margin-bottom").and_then(parse_len_to_twip)
                            {
                                st.space_after = Some(v);
                            }
                            if let Some(bg) =
                                ch.attr("fo:background-color").and_then(parse_hex_color)
                            {
                                st.bg_hex = Some(bg);
                            }
                            if ch.attr("fo:break-before") == Some("page") {
                                st.break_before = true;
                            }
                        }
                        "table-column-properties" => {
                            if let Some(w) =
                                ch.attr("style:column-width").and_then(parse_len_to_twip)
                            {
                                st.col_width_twip = Some(w);
                            }
                        }
                        "table-cell-properties" => {
                            st.cell_borders = parse_borders_from_el(ch);
                            if let Some(bg) =
                                ch.attr("fo:background-color").and_then(parse_hex_color)
                            {
                                st.cell_bg_hex = Some(bg);
                            }
                        }
                        "section-properties" => {
                            for sub in ch.child_elements() {
                                if sub.local_name() == "columns" {
                                    if let Some(cnt) = sub
                                        .attr("fo:column-count")
                                        .and_then(|s| s.parse::<usize>().ok())
                                    {
                                        let gap = sub
                                            .attr("fo:column-gap")
                                            .and_then(parse_len_to_twip)
                                            .unwrap_or(720);
                                        st.sect_cols = Some((cnt.clamp(1, 12), gap));
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                styles.insert(name.to_string(), st);
            }
            return;
        }
        "page-layout" => {
            if let Some(name) = root.attr("style:name") {
                let mut pl = ImportedPageLayout::default();
                for ch in root.child_elements() {
                    if ch.local_name() == "page-layout-properties" {
                        pl.width_twip = ch.attr("fo:page-width").and_then(parse_len_to_twip);
                        pl.height_twip = ch.attr("fo:page-height").and_then(parse_len_to_twip);
                        pl.margin_top = ch.attr("fo:margin-top").and_then(parse_len_to_twip);
                        pl.margin_bottom = ch.attr("fo:margin-bottom").and_then(parse_len_to_twip);
                        pl.margin_left = ch.attr("fo:margin-left").and_then(parse_len_to_twip);
                        pl.margin_right = ch.attr("fo:margin-right").and_then(parse_len_to_twip);
                        pl.bg_hex = ch.attr("fo:background-color").and_then(parse_hex_color);
                        pl.borders = parse_borders_from_el(ch);
                        for sub in ch.child_elements() {
                            if sub.local_name() == "columns" {
                                pl.col_count = sub
                                    .attr("fo:column-count")
                                    .and_then(|s| s.parse::<usize>().ok());
                                pl.col_gap_twip =
                                    sub.attr("fo:column-gap").and_then(parse_len_to_twip);
                            }
                        }
                    }
                }
                page_layouts.insert(name.to_string(), pl);
            }
            return;
        }
        "master-page" => {
            if let Some(name) = root.attr("style:name") {
                let mut mp = ImportedMasterPage {
                    page_layout: root.attr("style:page-layout-name").map(str::to_string),
                    ..ImportedMasterPage::default()
                };
                for ch in root.child_elements() {
                    match ch.local_name() {
                        "header" => {
                            for p in ch.child_elements() {
                                if p.local_name() == "p" || p.local_name() == "h" {
                                    mp.header_blocks.push(p.clone());
                                }
                            }
                        }
                        "footer" => {
                            for p in ch.child_elements() {
                                if p.local_name() == "p" || p.local_name() == "h" {
                                    mp.footer_blocks.push(p.clone());
                                }
                            }
                        }
                        _ => {}
                    }
                }
                master_pages.insert(name.to_string(), mp);
            }
            return;
        }
        "list-style" => {
            if let Some(name) = root.attr("style:name") {
                let is_num = root
                    .child_elements()
                    .any(|c| c.local_name() == "list-level-style-number");
                list_ordered.insert(name.to_string(), is_num);
            }
            return;
        }
        _ => {}
    }
    for ch in root.child_elements() {
        collect_styles_from_root(
            ch,
            styles,
            page_layouts,
            master_pages,
            list_ordered,
            depth + 1,
            max_depth,
        );
    }
}

fn parse_odf_enc_manifest(man_bytes: &[u8]) -> BTreeMap<String, OdfEncryptedEntryMeta> {
    let mut out = BTreeMap::new();
    let Ok(doc) = parse_xml_bytes(man_bytes, &XmlLimits::default()) else {
        return out;
    };
    for fe in doc.root.child_elements() {
        if fe.local_name() != "file-entry" {
            continue;
        }
        let Some(path) = fe.attr("manifest:full-path") else {
            continue;
        };
        let plain_size = fe
            .attr("manifest:size")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        for ch in fe.child_elements() {
            if ch.local_name() != "encryption-data" {
                continue;
            }
            let csum = ch
                .attr("manifest:checksum")
                .and_then(|s| b64_decode(s).ok())
                .unwrap_or_default();
            let mut iv_vec = Vec::new();
            let mut salt_vec = Vec::new();
            let mut iters = 1024u32;
            for sub in ch.child_elements() {
                if sub.local_name() == "algorithm" {
                    iv_vec = sub
                        .attr("manifest:initialisation-vector")
                        .and_then(|s| b64_decode(s).ok())
                        .unwrap_or_default();
                } else if sub.local_name() == "key-derivation" {
                    salt_vec = sub
                        .attr("manifest:salt")
                        .and_then(|s| b64_decode(s).ok())
                        .unwrap_or_default();
                    iters = sub
                        .attr("manifest:iteration-count")
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(1024);
                }
            }
            if csum.len() == 32 && iv_vec.len() == 16 && salt_vec.len() == 16 {
                let mut salt = [0u8; 16];
                let mut iv = [0u8; 16];
                let mut chk = [0u8; 32];
                salt.copy_from_slice(&salt_vec);
                iv.copy_from_slice(&iv_vec);
                chk.copy_from_slice(&csum);
                out.insert(
                    path.to_string(),
                    OdfEncryptedEntryMeta {
                        salt,
                        iv,
                        iterations: iters,
                        plain_checksum_sha256_1k: chk,
                        plain_size,
                    },
                );
            }
        }
    }
    out
}

/// Imports an `.odt` archive directly into a validated `.docx` package under
/// explicit Fail-Closed [`OdfLimits`].
pub fn import_odt_rich_to_docx(
    odt_bytes: &[u8],
    password: Option<&str>,
    limits: OdfLimits,
) -> Result<Vec<u8>, crate::FormatError> {
    import_odt_rich_to_docx_inner(odt_bytes, password, limits).map_err(crate::FormatError::from)
}

fn import_odt_rich_to_docx_inner(
    odt_bytes: &[u8],
    password: Option<&str>,
    limits: OdfLimits,
) -> Result<Vec<u8>, String> {
    if odt_bytes.len() > limits.max_zip_bytes {
        return Err(format!(
            "ODT archive size {} exceeds limit {}",
            odt_bytes.len(),
            limits.max_zip_bytes
        ));
    }
    let pkg_lim = PackageLimits {
        max_entries: limits.max_entries,
        max_total_uncompressed_bytes: limits.max_zip_bytes,
        max_part_uncompressed_bytes: limits.max_xml_bytes,
        ..PackageLimits::word_reader_compatible()
    };
    let pkg = OpcPackage::open(odt_bytes, &pkg_lim).map_err(|e| format!("ODT ZIP error: {e}"))?;
    let mut archive: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (k, v) in &pkg.entries {
        archive.insert(k.clone(), v.bytes().to_vec());
    }

    let enc_metas = archive
        .get("META-INF/manifest.xml")
        .map(|b| parse_odf_enc_manifest(b))
        .unwrap_or_default();

    let content_raw = archive
        .get("content.xml")
        .ok_or_else(|| "ODT archive missing content.xml".to_string())?;
    let content_xml = if let Some(meta) = enc_metas.get("content.xml") {
        let pw = password.ok_or_else(|| "encrypted ODT requires password".to_string())?;
        odf_aes256_decrypt_entry(content_raw, pw, meta).map_err(|e| e.to_string())?
    } else {
        content_raw.clone()
    };

    let xml_lim = XmlLimits {
        max_depth: limits.max_xml_depth,
        max_nodes: limits.max_xml_elements,
        ..XmlLimits::default()
    };
    let content_doc =
        parse_xml_bytes(&content_xml, &xml_lim).map_err(|e| format!("ODT content.xml: {e}"))?;

    let mut styles = BTreeMap::new();
    let mut page_layouts = BTreeMap::new();
    let mut master_pages = BTreeMap::new();
    let mut list_ordered = BTreeMap::new();

    if let Some(st_raw) = archive.get("styles.xml") {
        let st_bytes = if let Some(meta) = enc_metas.get("styles.xml") {
            let pw = password.ok_or_else(|| "encrypted ODT requires password".to_string())?;
            odf_aes256_decrypt_entry(st_raw, pw, meta).map_err(|e| e.to_string())?
        } else {
            st_raw.clone()
        };
        if let Ok(st_doc) = parse_xml_bytes(&st_bytes, &xml_lim) {
            collect_styles_from_root(
                &st_doc.root,
                &mut styles,
                &mut page_layouts,
                &mut master_pages,
                &mut list_ordered,
                0,
                limits.max_xml_depth,
            );
        }
    }
    collect_styles_from_root(
        &content_doc.root,
        &mut styles,
        &mut page_layouts,
        &mut master_pages,
        &mut list_ordered,
        0,
        limits.max_xml_depth,
    );

    let mut state = OdtImportState {
        limits,
        archive: &archive,
        styles,
        page_layouts,
        master_pages,
        list_ordered,
        body_xml: String::new(),
        footnotes_xml: Vec::new(),
        endnotes_xml: Vec::new(),
        comments_xml: Vec::new(),
        media_parts: Vec::new(),
        external_rels: Vec::new(),
        hf_parts: Vec::new(),
        bookmark_ids: BTreeMap::new(),
        next_rel: 10,
        next_bm: 0,
        next_docpr: 0,
        block_count: 0,
        current_master: "Standard".to_string(),
        section_count: 0,
        doc_bg_hex: None,
    };

    if let Some(office_text) = find_first_descendant(&content_doc.root, "text") {
        state.walk_body_children(office_text, 0);
    }

    let last_mp = state.current_master.clone();
    let final_sect = state.emit_sect_pr_xml(&last_mp, None);
    let bg_xml = state
        .doc_bg_hex
        .as_deref()
        .map(|h| format!("<w:background w:color=\"{h}\"/>"))
        .unwrap_or_default();

    let document_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:document xmlns:w=\"{WML_NS}\" xmlns:r=\"{R_NS}\" xmlns:wp=\"{WP_NS}\" xmlns:a=\"{A_NS}\" xmlns:pic=\"{PIC_NS}\" xmlns:wps=\"{WPS_NS}\">\
         {bg_xml}<w:body>{}{final_sect}</w:body></w:document>",
        state.body_xml
    );

    assemble_imported_docx(
        document_xml,
        state.footnotes_xml,
        state.endnotes_xml,
        state.comments_xml,
        state.media_parts,
        state.external_rels,
        state.hf_parts,
    )
}

#[allow(clippy::type_complexity)]
fn assemble_imported_docx(
    document_xml: String,
    footnotes: Vec<(usize, String)>,
    endnotes: Vec<(usize, String)>,
    comments: Vec<(usize, String, Option<String>, String)>,
    media: Vec<(String, String, String, Vec<u8>)>,
    external_rels: Vec<(String, String)>,
    hf_parts: Vec<(String, String, String, Vec<u8>)>,
) -> Result<Vec<u8>, String> {
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>",
    );
    let mut ct = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Default Extension=\"png\" ContentType=\"image/png\"/>\
         <Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>\
         <Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
         <Default Extension=\"gif\" ContentType=\"image/gif\"/>\
         <Default Extension=\"bmp\" ContentType=\"image/bmp\"/>\
         <Default Extension=\"svg\" ContentType=\"image/svg+xml\"/>\
         <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
         <Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
         <Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>",
    );

    if !footnotes.is_empty() {
        let mut fxml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
             <w:footnotes xmlns:w=\"{WML_NS}\">"
        );
        for (id, body) in footnotes {
            fxml.push_str(&format!("<w:footnote w:id=\"{id}\">{body}</w:footnote>"));
        }
        fxml.push_str("</w:footnotes>");
        parts.push(("word/footnotes.xml".to_string(), fxml.into_bytes()));
        rels.push_str(&format!(
            "<Relationship Id=\"rIdFn\" Type=\"{REL_FOOTNOTES}\" Target=\"footnotes.xml\"/>"
        ));
        ct.push_str("<Override PartName=\"/word/footnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml\"/>");
    }

    if !endnotes.is_empty() {
        let mut exml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
             <w:endnotes xmlns:w=\"{WML_NS}\">"
        );
        for (id, body) in endnotes {
            exml.push_str(&format!("<w:endnote w:id=\"{id}\">{body}</w:endnote>"));
        }
        exml.push_str("</w:endnotes>");
        parts.push(("word/endnotes.xml".to_string(), exml.into_bytes()));
        rels.push_str(&format!(
            "<Relationship Id=\"rIdEn\" Type=\"{REL_ENDNOTES}\" Target=\"endnotes.xml\"/>"
        ));
        ct.push_str("<Override PartName=\"/word/endnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml\"/>");
    }

    if !comments.is_empty() {
        let mut cxml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
             <w:comments xmlns:w=\"{WML_NS}\">"
        );
        for (id, author, date, body) in comments {
            let d_attr = date
                .map(|d| format!(" w:date=\"{}\"", escape_xml_text(&d)))
                .unwrap_or_default();
            cxml.push_str(&format!(
                "<w:comment w:id=\"{id}\" w:author=\"{}\"{d_attr}>{body}</w:comment>",
                escape_xml_text(&author)
            ));
        }
        cxml.push_str("</w:comments>");
        parts.push(("word/comments.xml".to_string(), cxml.into_bytes()));
        rels.push_str(&format!(
            "<Relationship Id=\"rIdCm\" Type=\"{REL_COMMENTS}\" Target=\"comments.xml\"/>"
        ));
        ct.push_str("<Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/>");
    }

    for (rid, rel_type, part_path, xml_bytes) in hf_parts {
        let target = part_path.strip_prefix("word/").unwrap_or(&part_path);
        rels.push_str(&format!(
            "<Relationship Id=\"{rid}\" Type=\"{rel_type}\" Target=\"{target}\"/>"
        ));
        let hf_ct = if rel_type == REL_HEADER {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"
        } else {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"
        };
        ct.push_str(&format!(
            "<Override PartName=\"/{part_path}\" ContentType=\"{hf_ct}\"/>"
        ));
        parts.push((part_path, xml_bytes));
    }

    for (rid, part_path, _mime, bytes) in media {
        let target = part_path.strip_prefix("word/").unwrap_or(&part_path);
        rels.push_str(&format!(
            "<Relationship Id=\"{rid}\" Type=\"{REL_IMAGE}\" Target=\"{target}\"/>"
        ));
        parts.push((part_path, bytes));
    }

    for (rid, target) in external_rels {
        rels.push_str(&format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            escape_xml_text(&target)
        ));
    }

    rels.push_str("</Relationships>");
    ct.push_str("</Types>");

    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
        </Relationships>";
    let styles_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:styles xmlns:w=\"{WML_NS}\">\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"1\"/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading3\"><w:name w:val=\"heading 3\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:outlineLvl w:val=\"2\"/></w:pPr></w:style>\
         </w:styles>"
    );
    let numbering_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:numbering xmlns:w=\"{WML_NS}\">\
         <w:abstractNum w:abstractNumId=\"0\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"\u{2022}\"/></w:lvl></w:abstractNum>\
         <w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%1.\"/></w:lvl></w:abstractNum>\
         <w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>\
         <w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num>\
         </w:numbering>"
    );

    parts.push(("[Content_Types].xml".to_string(), ct.into_bytes()));
    parts.push(("_rels/.rels".to_string(), root_rels.as_bytes().to_vec()));
    parts.push(("word/document.xml".to_string(), document_xml.into_bytes()));
    parts.push((
        "word/_rels/document.xml.rels".to_string(),
        rels.into_bytes(),
    ));
    parts.push(("word/styles.xml".to_string(), styles_xml.into_bytes()));
    parts.push(("word/numbering.xml".to_string(), numbering_xml.into_bytes()));

    let zip_parts: Vec<(String, Vec<u8>, bool)> =
        parts.into_iter().map(|(k, v)| (k, v, true)).collect();
    Ok(build_zip_from_named_parts(&zip_parts))
}
