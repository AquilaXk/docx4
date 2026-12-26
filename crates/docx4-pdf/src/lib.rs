// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust spec-compliant PDF 1.7 exporter (`docx4-pdf`, `#![forbid(unsafe_code)]`).
//! Supports TrueType (`/FontFile2`) and OpenType CFF (`/FontFile3` `/CIDFontType0C`) binary font subsetting,
//! vector glyph outlines, `/ToUnicode` CMap text extraction, PDF/UA-1 `/StructTreeRoot` tagging,
//! `/Outlines` bookmarks, `/Annots` `/Link` hyperlinks, `/DCTDecode` JPEG passthrough, and print imposition.

#![forbid(unsafe_code)]

pub mod acroform_widgets;
pub mod cmap;
pub mod color_management;
pub mod colorspace_halftone;
pub mod conformance;
pub mod form_acroform;
pub mod images;
pub mod imposition;
pub mod links;
pub mod metadata;
pub mod outlines;
pub mod pdf_inspector;
pub mod security_xref;
pub mod shading_gstate;
pub mod subset_cff;
pub mod subset_ttf;
pub mod tags;
pub mod vector_graphics;
pub mod viewer_prefs;
pub mod xref_security;

/// Typed error returned by PDF 1.7 export, subsetting, security, and inspection APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PdfError {
    Export(String),
}

impl PdfError {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Export(s) => s.as_str(),
        }
    }

    pub fn contains(&self, pat: &str) -> bool {
        self.as_str().contains(pat)
    }
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::error::Error for PdfError {}

impl From<PdfError> for String {
    fn from(e: PdfError) -> Self {
        e.to_string()
    }
}

impl From<String> for PdfError {
    fn from(s: String) -> Self {
        Self::Export(s)
    }
}

impl From<&str> for PdfError {
    fn from(s: &str) -> Self {
        Self::Export(s.to_string())
    }
}

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::Arc;

use docx4_image::DecodedImage;
use docx4_layout::{DrawCmd, FontMetricsProvider, PageDisplayList, TrueTypeFontRegistry};
use docx4_opc::zlib_ffi;
use docx4_ttf::TrueTypeFont;
use docx4_units::{DashPatternBits, Twip};

use crate::acroform_widgets::{compile_rich_widgets, RichWidgetSpec};
use crate::cmap::UnicodeCMapTable;
use crate::color_management::{
    build_full_srgb_icc_v2_profile, compile_custom_color_spaces, PdfOutputIntentSpec,
};
use crate::colorspace_halftone::PdfColorSpaceSpec;
use crate::conformance::{validate_pdf_conformance, ConformanceReport};
use crate::form_acroform::{compile_acroform_objects, PdfFormField};
use crate::images::{
    encode_png_predictor_rows, format_jpeg_xobject_dict, hash_image_rgba64, probe_jpeg_stream,
    split_rgba_to_rgb_and_alpha,
};
use crate::imposition::{format_prepress_page_boxes, impose_display_lists, ImpositionSpec};
use crate::links::{auto_detect_links_in_pages, PdfLinkAnnot};
use crate::metadata::{escape_pdf_literal, PdfConformanceProfile, PdfDocumentMetadata};
use crate::outlines::{
    auto_extract_headings_from_pages, compile_outline_objects, PdfDestination, PdfOutlineItem,
};
use crate::security_xref::compute_deterministic_pdf_id;
use crate::shading_gstate::{HatchTilingKind, PdfGradientSpec};
use crate::subset_cff::build_subset_cff;
use crate::subset_ttf::build_subset_truetype;
use crate::tags::{
    auto_tag_pages_from_display_lists, compile_struct_tree_objects, PageCmdTagBinding,
    PdfStructNode,
};
use crate::vector_graphics::{
    compile_shading_and_tiling_resources, format_graphics_resource_clauses, parse_rgba_hex,
    ExtGStateRegistry,
};
use crate::viewer_prefs::PdfViewerPrefs;
use crate::xref_security::{
    finalize_pdf_with_compressed_xref, CompiledPdfSecurity, PdfSecurityConfig,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfFontEmbedMode {
    VectorOutlinesWithHiddenText,
    SubsetFontStream,
    HybridSubsetWithVectorFallback,
}

pub type PageTilingPatternSpec = (usize, HatchTilingKind, f64, [f32; 3], Option<[f32; 3]>);

#[derive(Debug, Clone)]
pub struct PdfExportOptions {
    pub title: Option<String>,
    pub author: Option<String>,
    pub compress_streams: bool,
    pub font_embed_mode: PdfFontEmbedMode,
    pub use_png_predictor_for_images: bool,
    pub auto_extract_bookmarks: bool,
    pub bookmarks: Vec<PdfOutlineItem>,
    pub auto_detect_links: bool,
    pub links: Vec<PdfLinkAnnot>,
    pub named_destinations: Vec<(String, PdfDestination)>,
    pub emit_pdf_ua_tags: bool,
    pub custom_struct_tree: Vec<PdfStructNode>,
    pub imposition: ImpositionSpec,
    pub viewer_prefs: PdfViewerPrefs,
    pub metadata: PdfDocumentMetadata,
    pub raw_jpeg_streams: BTreeMap<usize, Arc<[u8]>>,
    pub form_fields: Vec<PdfFormField>,
    pub rich_widgets: Vec<RichWidgetSpec>,
    pub embed_srgb_output_intent: bool,
    pub custom_color_spaces: Vec<(String, PdfColorSpaceSpec)>,
    pub page_gradients: Vec<(usize, PdfGradientSpec)>,
    pub page_tiling_patterns: Vec<PageTilingPatternSpec>,
    pub use_compressed_xref_stream: bool,
    pub security: Option<PdfSecurityConfig>,
}

impl Default for PdfExportOptions {
    fn default() -> Self {
        Self {
            title: None,
            author: None,
            compress_streams: true,
            font_embed_mode: PdfFontEmbedMode::HybridSubsetWithVectorFallback,
            use_png_predictor_for_images: false,
            auto_extract_bookmarks: false,
            bookmarks: Vec::new(),
            auto_detect_links: false,
            links: Vec::new(),
            named_destinations: Vec::new(),
            emit_pdf_ua_tags: false,
            custom_struct_tree: Vec::new(),
            imposition: ImpositionSpec::default(),
            viewer_prefs: PdfViewerPrefs::default(),
            metadata: PdfDocumentMetadata::default(),
            raw_jpeg_streams: BTreeMap::new(),
            form_fields: Vec::new(),
            rich_widgets: Vec::new(),
            embed_srgb_output_intent: false,
            custom_color_spaces: Vec::new(),
            page_gradients: Vec::new(),
            page_tiling_patterns: Vec::new(),
            use_compressed_xref_stream: false,
            security: None,
        }
    }
}

impl PdfExportOptions {
    pub fn with_subset_fonts() -> Self {
        Self {
            font_embed_mode: PdfFontEmbedMode::SubsetFontStream,
            auto_extract_bookmarks: true,
            auto_detect_links: true,
            emit_pdf_ua_tags: true,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PdfExportReport {
    pub pdf_bytes: Vec<u8>,
    pub page_count: usize,
    pub embedded_subset_fonts: usize,
    pub embedded_images: usize,
    pub jpeg_passthrough_images: usize,
    pub outline_node_count: usize,
    pub link_annot_count: usize,
    pub struct_elem_count: usize,
    pub form_field_count: usize,
}

struct PdfObjectBuilder {
    objects: Vec<Vec<u8>>,
}

impl PdfObjectBuilder {
    fn new() -> Self {
        Self {
            objects: Vec::new(),
        }
    }

    fn next_free_id(&self) -> u32 {
        (self.objects.len() + 1) as u32
    }

    fn alloc_id(&mut self) -> u32 {
        self.objects.push(Vec::new());
        self.objects.len() as u32
    }

    fn ensure_slot(&mut self, id: u32) {
        while (self.objects.len() as u32) < id {
            self.objects.push(Vec::new());
        }
    }

    fn set_object(&mut self, id: u32, body: Vec<u8>) {
        self.ensure_slot(id);
        self.objects[(id - 1) as usize] = body;
    }

    fn add_object(&mut self, body: Vec<u8>) -> u32 {
        let id = self.alloc_id();
        self.set_object(id, body);
        id
    }

    fn add_raw_precompressed_stream(&mut self, dict_entries: &str, payload: &[u8]) -> u32 {
        let mut buf = Vec::with_capacity(dict_entries.len() + payload.len() + 48);
        let hdr = format!("<< {} /Length {} >>\nstream\n", dict_entries, payload.len());
        buf.extend_from_slice(hdr.as_bytes());
        buf.extend_from_slice(payload);
        buf.extend_from_slice(b"\nendstream");
        self.add_object(buf)
    }

    fn add_stream(
        &mut self,
        dict_entries: &str,
        raw_data: &[u8],
        compress: bool,
    ) -> Result<u32, String> {
        let (payload, filter_clause) = if compress && raw_data.len() > 48 {
            let z = zlib_ffi::deflate_zlib(raw_data, 6)?;
            (z, " /Filter /FlateDecode")
        } else {
            (raw_data.to_vec(), "")
        };
        let prefix = if dict_entries.is_empty() {
            String::new()
        } else {
            format!("{} ", dict_entries)
        };
        let mut buf = Vec::with_capacity(prefix.len() + payload.len() + 64);
        let hdr = format!(
            "<< {} /Length {}{} >>\nstream\n",
            prefix.trim_end(),
            payload.len(),
            filter_clause
        );
        buf.extend_from_slice(hdr.as_bytes());
        buf.extend_from_slice(&payload);
        buf.extend_from_slice(b"\nendstream");
        Ok(self.add_object(buf))
    }

    fn finish_with_options(
        self,
        root_id: u32,
        info_id: Option<u32>,
        encrypt_id: Option<u32>,
        doc_id: Option<[u8; 16]>,
        use_compressed_xref: bool,
        compress: bool,
    ) -> Result<Vec<u8>, String> {
        if use_compressed_xref {
            let id16 = doc_id.unwrap_or_else(|| {
                compute_deterministic_pdf_id(None, self.objects.len(), self.objects.len() * 64)
            });
            return finalize_pdf_with_compressed_xref(
                &self.objects,
                root_id,
                info_id,
                encrypt_id,
                id16,
                compress,
            )
            .map_err(String::from);
        }
        Ok(self.finish_classic(root_id, info_id, encrypt_id, doc_id))
    }

    fn finish_classic(
        self,
        root_id: u32,
        info_id: Option<u32>,
        encrypt_id: Option<u32>,
        doc_id: Option<[u8; 16]>,
    ) -> Vec<u8> {
        let mut out = Vec::with_capacity(16_384);
        out.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
        let mut offsets = Vec::with_capacity(self.objects.len() + 1);
        offsets.push(0usize);

        for (i, obj) in self.objects.iter().enumerate() {
            offsets.push(out.len());
            let prefix = format!("{} 0 obj\n", i + 1);
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(obj);
            out.extend_from_slice(b"\nendobj\n");
        }

        let xref_offset = out.len();
        let total = self.objects.len() + 1;
        let xref_hdr = format!("xref\n0 {}\n0000000000 65535 f \n", total);
        out.extend_from_slice(xref_hdr.as_bytes());
        for &off in &offsets[1..] {
            let row = format!("{:010} 00000 n \n", off);
            out.extend_from_slice(row.as_bytes());
        }

        let mut extra = String::new();
        if let Some(iid) = info_id {
            let _ = write!(extra, " /Info {} 0 R", iid);
        }
        if let Some(eid) = encrypt_id {
            let _ = write!(extra, " /Encrypt {} 0 R", eid);
        }
        if let Some(id16) = doc_id {
            let mut hex = String::with_capacity(32);
            for b in id16 {
                let _ = write!(hex, "{:02X}", b);
            }
            let _ = write!(extra, " /ID [<{}> <{}>]", hex, hex);
        }
        let trailer = format!(
            "trailer\n<< /Size {} /Root {} 0 R{} >>\nstartxref\n{}\n%%EOF\n",
            total, root_id, extra, xref_offset
        );
        out.extend_from_slice(trailer.as_bytes());
        out
    }
}

struct FontFaceCollector {
    ttf: TrueTypeFont,
    ps_base_name: String,
    resource_tag: String,
    type0_obj_id: u32,
    used_chars: BTreeMap<char, u16>,
}

pub fn export_arc_pages_to_pdf(
    pages: &[Arc<PageDisplayList>],
    fonts: &TrueTypeFontRegistry,
    opts: &PdfExportOptions,
) -> Result<Vec<u8>, crate::PdfError> {
    export_arc_pages_to_pdf_inner(pages, fonts, opts).map_err(crate::PdfError::from)
}

fn export_arc_pages_to_pdf_inner(
    pages: &[Arc<PageDisplayList>],
    fonts: &TrueTypeFontRegistry,
    opts: &PdfExportOptions,
) -> Result<Vec<u8>, String> {
    let refs: Vec<&PageDisplayList> = pages.iter().map(|p| p.as_ref()).collect();
    Ok(export_page_refs_with_report(&refs, fonts, opts)?.pdf_bytes)
}

pub fn export_pages_to_pdf(
    pages: &[PageDisplayList],
    fonts: &TrueTypeFontRegistry,
    opts: &PdfExportOptions,
) -> Result<Vec<u8>, crate::PdfError> {
    export_pages_to_pdf_inner(pages, fonts, opts).map_err(crate::PdfError::from)
}

fn export_pages_to_pdf_inner(
    pages: &[PageDisplayList],
    fonts: &TrueTypeFontRegistry,
    opts: &PdfExportOptions,
) -> Result<Vec<u8>, String> {
    let refs: Vec<&PageDisplayList> = pages.iter().collect();
    Ok(export_page_refs_with_report(&refs, fonts, opts)?.pdf_bytes)
}

pub fn export_pages_to_pdf_with_report(
    pages: &[PageDisplayList],
    fonts: &TrueTypeFontRegistry,
    opts: &PdfExportOptions,
) -> Result<PdfExportReport, crate::PdfError> {
    export_pages_to_pdf_with_report_inner(pages, fonts, opts).map_err(crate::PdfError::from)
}

fn export_pages_to_pdf_with_report_inner(
    pages: &[PageDisplayList],
    fonts: &TrueTypeFontRegistry,
    opts: &PdfExportOptions,
) -> Result<PdfExportReport, String> {
    let refs: Vec<&PageDisplayList> = pages.iter().collect();
    export_page_refs_with_report(&refs, fonts, opts)
}

type SubsetFontFaceKey = (usize, usize, u16);

fn subset_font_face_key(ttf: &TrueTypeFont) -> SubsetFontFaceKey {
    (
        ttf.raw_font_bytes().as_ptr() as usize,
        ttf.sfnt_offset(),
        ttf.num_glyphs,
    )
}

fn export_page_refs_with_report(
    raw_pages: &[&PageDisplayList],
    fonts: &TrueTypeFontRegistry,
    opts: &PdfExportOptions,
) -> Result<PdfExportReport, String> {
    let imposed_owned = impose_display_lists(raw_pages, &opts.imposition);
    let pages: Vec<&PageDisplayList> = imposed_owned.iter().collect();

    let mut pdf = PdfObjectBuilder::new();
    let catalog_id = pdf.alloc_id();
    let pages_root_id = pdf.alloc_id();
    let fallback_type0_id = pdf.alloc_id();

    let use_subset_mode = matches!(
        opts.font_embed_mode,
        PdfFontEmbedMode::SubsetFontStream | PdfFontEmbedMode::HybridSubsetWithVectorFallback
    );

    let mut face_collectors: HashMap<SubsetFontFaceKey, FontFaceCollector> = HashMap::new();
    let mut collector_order: Vec<SubsetFontFaceKey> = Vec::new();
    if use_subset_mode {
        for page in &pages {
            for cmd in &page.commands {
                if let DrawCmd::DrawGlyphCluster {
                    font_family,
                    bold,
                    italic,
                    text,
                    ..
                } = cmd
                {
                    for ch in text.chars() {
                        let (ttf_opt, _) =
                            fonts.resolve_ttf_styled(font_family, *bold, *italic, ch);
                        if let Some(ttf) = ttf_opt {
                            let gid = ttf.glyph_id(ch);
                            if gid != 0 && (ttf.has_glyf_outlines() || ttf.is_cff_font()) {
                                let key = subset_font_face_key(ttf);
                                let next_idx = face_collectors.len() + 2;
                                let entry = face_collectors.entry(key).or_insert_with(|| {
                                    collector_order.push(key);
                                    let idx = next_idx;
                                    let obj_id = pdf.alloc_id();
                                    let suffix = match (*bold, *italic) {
                                        (true, true) => "-BoldItalic",
                                        (true, false) => "-Bold",
                                        (false, true) => "-Italic",
                                        (false, false) => "",
                                    };
                                    FontFaceCollector {
                                        ttf: ttf.clone(),
                                        ps_base_name: format!("{}{}", font_family, suffix),
                                        resource_tag: format!("F{}", idx),
                                        type0_obj_id: obj_id,
                                        used_chars: BTreeMap::new(),
                                    }
                                });
                                entry.used_chars.insert(ch, gid);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut compiled_subset_maps: HashMap<SubsetFontFaceKey, (String, u32, BTreeMap<char, u16>)> =
        HashMap::new();
    let mut embedded_subset_fonts = 0usize;

    for key in collector_order {
        if let Some(fc) = face_collectors.get(&key) {
            let pairs: Vec<(char, u16)> = fc.used_chars.iter().map(|(&c, &g)| (c, g)).collect();
            if fc.ttf.has_glyf_outlines() {
                if let Ok(art) = build_subset_truetype(&fc.ttf, &pairs, &fc.ps_base_name) {
                    embed_subset_ttf_type0(&mut pdf, fc.type0_obj_id, &art, opts.compress_streams)?;
                    compiled_subset_maps.insert(
                        key,
                        (
                            fc.resource_tag.clone(),
                            fc.type0_obj_id,
                            art.char_to_new_gid,
                        ),
                    );
                    embedded_subset_fonts += 1;
                }
            } else if fc.ttf.is_cff_font() {
                if let Ok(art) = build_subset_cff(&fc.ttf, &pairs, &fc.ps_base_name) {
                    embed_subset_cff_type0(&mut pdf, fc.type0_obj_id, &art, opts.compress_streams)?;
                    compiled_subset_maps.insert(
                        key,
                        (
                            fc.resource_tag.clone(),
                            fc.type0_obj_id,
                            art.char_to_new_gid,
                        ),
                    );
                    embedded_subset_fonts += 1;
                }
            }
        }
    }

    let (struct_roots, cmd_tag_bindings) = if opts.emit_pdf_ua_tags {
        if !opts.custom_struct_tree.is_empty() {
            (opts.custom_struct_tree.clone(), Vec::new())
        } else {
            auto_tag_pages_from_display_lists(&pages)
        }
    } else {
        (Vec::new(), Vec::new())
    };

    let mut fallback_cmap = UnicodeCMapTable::new();
    let mut image_xobj_cache: HashMap<u64, (u32, String)> = HashMap::new();
    let mut embedded_images = 0usize;
    let mut jpeg_passthrough_images = 0usize;

    let mut page_obj_ids = Vec::with_capacity(pages.len().max(1));
    let mut page_content_ids = Vec::with_capacity(pages.len().max(1));
    let mut page_xobj_lists: Vec<Vec<(String, u32)>> = Vec::with_capacity(pages.len().max(1));
    let mut page_font_lists: Vec<Vec<(String, u32)>> = Vec::with_capacity(pages.len().max(1));
    let mut page_extgstate_lists: Vec<Vec<(String, u32)>> = Vec::with_capacity(pages.len().max(1));
    let mut page_shading_lists: Vec<Vec<(String, u32)>> = Vec::with_capacity(pages.len().max(1));
    let mut page_pattern_lists: Vec<Vec<(String, u32)>> = Vec::with_capacity(pages.len().max(1));

    for (p_idx, page) in pages.iter().enumerate() {
        let page_alloc_id = pdf.alloc_id();
        page_obj_ids.push(page_alloc_id);

        let page_h_twip = page.height_twip.0;
        let mut page_xobjs: Vec<(String, u32)> = Vec::new();
        let mut page_fonts: Vec<(String, u32)> = vec![(String::from("F1"), fallback_type0_id)];
        let mut gs_registry = ExtGStateRegistry::new();
        let mut stream = String::with_capacity(16_384);
        let page_bindings = cmd_tag_bindings.get(p_idx);

        for (c_idx, cmd) in page.commands.iter().enumerate() {
            let tag_bind = page_bindings.and_then(|b| b.get(c_idx));
            match tag_bind {
                Some(PageCmdTagBinding::Artifact(kind)) => {
                    let _ = writeln!(stream, "{}", kind.format_bdc_header());
                }
                Some(PageCmdTagBinding::Tagged { role, mcid }) => {
                    let _ = writeln!(stream, "{} << /MCID {} >> BDC", role.pdf_name(), mcid);
                }
                _ => {}
            }

            match cmd {
                DrawCmd::FillRect {
                    x,
                    y,
                    w,
                    h,
                    rgba_hex,
                } => {
                    let (r, g, b, alpha) = parse_rgba_hex(rgba_hex);
                    let rx = twip_to_pt(*x);
                    let rw = twip_to_pt(*w);
                    let rh = twip_to_pt(*h);
                    let ry = twip_to_pt(Twip(page_h_twip - (y.0 + h.0)));
                    let gs_clause = if alpha < 0.999 {
                        format!("/{} gs ", gs_registry.register_alpha(alpha, 1.0))
                    } else {
                        String::new()
                    };
                    let _ = writeln!(
                        stream,
                        "q {}{:.4} {:.4} {:.4} rg {:.3} {:.3} {:.3} {:.3} re f Q",
                        gs_clause, r, g, b, rx, ry, rw, rh
                    );
                }
                DrawCmd::StrokeRect {
                    x,
                    y,
                    w,
                    h,
                    stroke_twip,
                    rgba_hex,
                } => {
                    let (r, g, b, alpha) = parse_rgba_hex(rgba_hex);
                    let rx = twip_to_pt(*x);
                    let rw = twip_to_pt(*w);
                    let rh = twip_to_pt(*h);
                    let ry = twip_to_pt(Twip(page_h_twip - (y.0 + h.0)));
                    let lw = twip_to_pt(*stroke_twip).max(0.25);
                    let inset = (lw * 0.5).min(rw * 0.5).min(rh * 0.5);
                    let gs_clause = if alpha < 0.999 {
                        format!("/{} gs ", gs_registry.register_alpha(1.0, alpha))
                    } else {
                        String::new()
                    };
                    let _ = writeln!(
                        stream,
                        "q {}{:.4} {:.4} {:.4} RG {:.3} w [] 0 d {:.3} {:.3} {:.3} {:.3} re S Q",
                        gs_clause,
                        r,
                        g,
                        b,
                        lw,
                        rx + inset,
                        ry + inset,
                        (rw - 2.0 * inset).max(0.0),
                        (rh - 2.0 * inset).max(0.0)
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
                    let rx = twip_to_pt(*x);
                    let rw = twip_to_pt(*w);
                    let rh = twip_to_pt(*h);
                    let ry = twip_to_pt(Twip(page_h_twip - (y.0 + h.0)));
                    let rad = twip_to_pt(*radius_twip)
                        .min(rw * 0.5)
                        .min(rh * 0.5)
                        .max(0.0);
                    stream.push_str("q ");
                    if let Some(fh) = fill_hex {
                        let (r, g, b) = hex_to_rgb_f32(fh);
                        let _ = write!(stream, "{:.4} {:.4} {:.4} rg ", r, g, b);
                        append_rounded_rect_path(&mut stream, rx, ry, rw, rh, rad);
                        stream.push_str(" f ");
                    }
                    if let Some(sh) = stroke_hex {
                        let (r, g, b) = hex_to_rgb_f32(sh);
                        let lw = twip_to_pt(*stroke_twip).max(0.25);
                        let inset = (lw * 0.5).min(rw * 0.5).min(rh * 0.5);
                        let _ = write!(stream, "{:.4} {:.4} {:.4} RG {:.3} w [] 0 d ", r, g, b, lw);
                        append_rounded_rect_path(
                            &mut stream,
                            rx + inset,
                            ry + inset,
                            (rw - 2.0 * inset).max(0.0),
                            (rh - 2.0 * inset).max(0.0),
                            (rad - inset).max(0.0),
                        );
                        stream.push_str(" S ");
                    }
                    stream.push_str("Q\n");
                }
                DrawCmd::DrawLine {
                    x0,
                    y0,
                    x1,
                    y1,
                    stroke_twip,
                    rgba_hex,
                } => {
                    let (r, g, b) = hex_to_rgb_f32(rgba_hex);
                    let lw = twip_to_pt(*stroke_twip).max(0.25);
                    let px0 = twip_to_pt(*x0);
                    let py0 = twip_to_pt(Twip(page_h_twip - y0.0));
                    let px1 = twip_to_pt(*x1);
                    let py1 = twip_to_pt(Twip(page_h_twip - y1.0));
                    let _ = writeln!(
                        stream,
                        "q {:.4} {:.4} {:.4} RG {:.3} w [] 0 d {:.3} {:.3} m {:.3} {:.3} l S Q",
                        r, g, b, lw, px0, py0, px1, py1
                    );
                }
                DrawCmd::FillPolygon { points, fill_hex } => {
                    if points.len() >= 3 {
                        let (r, g, b) = hex_to_rgb_f32(fill_hex);
                        let _ = write!(stream, "q {:.4} {:.4} {:.4} rg ", r, g, b);
                        for (i, pt) in points.iter().enumerate() {
                            let px = twip_to_pt(pt.x);
                            let py = twip_to_pt(Twip(page_h_twip - pt.y.0));
                            if i == 0 {
                                let _ = write!(stream, "{:.3} {:.3} m ", px, py);
                            } else {
                                let _ = write!(stream, "{:.3} {:.3} l ", px, py);
                            }
                        }
                        stream.push_str("h f Q\n");
                    }
                }
                DrawCmd::StrokePolyline {
                    points,
                    closed,
                    stroke_twip,
                    dash,
                    rgba_hex,
                } => {
                    if points.len() >= 2 {
                        let (r, g, b) = hex_to_rgb_f32(rgba_hex);
                        let lw = twip_to_pt(*stroke_twip).max(0.35);
                        let dash_pdf = pdf_dash_spec(*dash, lw);
                        let _ = write!(
                            stream,
                            "q {:.4} {:.4} {:.4} RG {:.3} w {} ",
                            r, g, b, lw, dash_pdf
                        );
                        for (i, pt) in points.iter().enumerate() {
                            let px = twip_to_pt(pt.x);
                            let py = twip_to_pt(Twip(page_h_twip - pt.y.0));
                            if i == 0 {
                                let _ = write!(stream, "{:.3} {:.3} m ", px, py);
                            } else {
                                let _ = write!(stream, "{:.3} {:.3} l ", px, py);
                            }
                        }
                        if *closed {
                            stream.push_str("h S Q\n");
                        } else {
                            stream.push_str("S Q\n");
                        }
                    }
                }
                DrawCmd::DrawImage { x, y, w, h, image } => {
                    if image.width > 0 && image.height > 0 {
                        let ptr_key = Arc::as_ptr(image) as usize;
                        let content_key = hash_image_rgba64(image);
                        let (obj_id, name) = if let Some(existing) =
                            image_xobj_cache.get(&content_key)
                        {
                            existing.clone()
                        } else {
                            let img_idx = image_xobj_cache.len();
                            let nm = format!("Im{}", img_idx);
                            let oid = if let Some(raw_jpg) = opts.raw_jpeg_streams.get(&ptr_key) {
                                if let Ok(jinfo) = probe_jpeg_stream(raw_jpg) {
                                    jpeg_passthrough_images += 1;
                                    let jdict = format_jpeg_xobject_dict(&jinfo);
                                    pdf.add_raw_precompressed_stream(&jdict, raw_jpg)
                                } else {
                                    embed_pdf_image_xobject(
                                        &mut pdf,
                                        image,
                                        opts.compress_streams,
                                        opts.use_png_predictor_for_images,
                                    )?
                                }
                            } else {
                                embed_pdf_image_xobject(
                                    &mut pdf,
                                    image,
                                    opts.compress_streams,
                                    opts.use_png_predictor_for_images,
                                )?
                            };
                            embedded_images += 1;
                            image_xobj_cache.insert(content_key, (oid, nm.clone()));
                            (oid, nm)
                        };
                        if !page_xobjs.iter().any(|(n, _)| n == &name) {
                            page_xobjs.push((name.clone(), obj_id));
                        }
                        let rx = twip_to_pt(*x);
                        let rw = twip_to_pt(*w);
                        let rh = twip_to_pt(*h);
                        let ry = twip_to_pt(Twip(page_h_twip - (y.0 + h.0)));
                        let _ = writeln!(
                            stream,
                            "q {:.3} 0 0 {:.3} {:.3} {:.3} cm /{} Do Q",
                            rw, rh, rx, ry, name
                        );
                    }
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
                    if !text.is_empty() {
                        emit_glyph_cluster_cmd(
                            &mut stream,
                            fonts,
                            opts.font_embed_mode,
                            &compiled_subset_maps,
                            &mut page_fonts,
                            &mut fallback_cmap,
                            font_family,
                            *size_hps,
                            *bold,
                            *italic,
                            color_hex,
                            *x,
                            *baseline_y,
                            page_h_twip,
                            text,
                        );
                    }
                }
            }

            if matches!(
                tag_bind,
                Some(PageCmdTagBinding::Artifact(_)) | Some(PageCmdTagBinding::Tagged { .. })
            ) {
                stream.push_str("EMC\n");
            }
        }

        let content_id = pdf.add_stream("", stream.as_bytes(), opts.compress_streams)?;
        page_content_ids.push(content_id);
        page_xobj_lists.push(page_xobjs);
        page_font_lists.push(page_fonts);
        let mut gs_refs = Vec::new();
        for (nm, dict_bytes) in gs_registry.entries() {
            let oid = pdf.add_object(dict_bytes.clone());
            gs_refs.push((nm.clone(), oid));
        }
        page_extgstate_lists.push(gs_refs);

        let p_grads: Vec<PdfGradientSpec> = opts
            .page_gradients
            .iter()
            .filter(|(idx, _)| *idx == p_idx)
            .map(|(_, g)| g.clone())
            .collect();
        let p_tilings: Vec<vector_graphics::HatchTilingSpec> = opts
            .page_tiling_patterns
            .iter()
            .filter(|(idx, _, _, _, _)| *idx == p_idx)
            .map(|&(_, k, st, fg, bg)| (k, st, fg, bg))
            .collect();
        if !p_grads.is_empty() || !p_tilings.is_empty() {
            let start_id = pdf.next_free_id();
            let bundle = compile_shading_and_tiling_resources(&p_grads, &p_tilings, start_id)?;
            for (oid, body) in bundle.objects {
                pdf.set_object(oid, body);
            }
            page_shading_lists.push(bundle.shading_resources);
            page_pattern_lists.push(bundle.pattern_resources);
        } else {
            page_shading_lists.push(Vec::new());
            page_pattern_lists.push(Vec::new());
        }
    }

    if page_obj_ids.is_empty() {
        let p_alloc = pdf.alloc_id();
        let empty_content = pdf.add_stream("", b"", false)?;
        page_obj_ids.push(p_alloc);
        page_content_ids.push(empty_content);
        page_xobj_lists.push(Vec::new());
        page_font_lists.push(vec![(String::from("F1"), fallback_type0_id)]);
        page_extgstate_lists.push(Vec::new());
        page_shading_lists.push(Vec::new());
        page_pattern_lists.push(Vec::new());
    }

    let custom_cs_res = if !opts.custom_color_spaces.is_empty() {
        let start_id = pdf.next_free_id();
        let (objs, res) = compile_custom_color_spaces(&opts.custom_color_spaces, start_id);
        for (oid, body) in objs {
            pdf.set_object(oid, body);
        }
        res
    } else {
        Vec::new()
    };

    build_fallback_unicode_type0_font(
        &mut pdf,
        fallback_type0_id,
        &fallback_cmap,
        opts.compress_streams,
    )?;

    let mut all_links = opts.links.clone();
    if opts.auto_detect_links {
        all_links.extend(auto_detect_links_in_pages(&pages));
    }
    let mut page_annot_ids: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
    for lnk in &all_links {
        let p_idx = lnk.page_index.min(page_obj_ids.len() - 1);
        let dict = lnk.to_pdf_annot_dict(&page_obj_ids, &opts.named_destinations);
        let aid = pdf.add_object(dict);
        page_annot_ids.entry(p_idx).or_default().push(aid);
    }

    let compiled_acro =
        compile_combined_acroform(&mut pdf, opts, &page_obj_ids, &mut page_annot_ids);

    let compiled_struct = if !struct_roots.is_empty() {
        let start_id = pdf.next_free_id();
        let tree = compile_struct_tree_objects(&struct_roots, start_id, &page_obj_ids);
        if let Some(ref st) = tree {
            for &(oid, ref body) in &st.objects {
                pdf.set_object(oid, body.clone());
            }
        }
        tree
    } else {
        None
    };

    for (p_idx, &page_id) in page_obj_ids.iter().enumerate() {
        let (w_pt, h_pt) = if p_idx < pages.len() {
            (
                twip_to_pt(pages[p_idx].width_twip),
                twip_to_pt(pages[p_idx].height_twip),
            )
        } else {
            (595.30, 841.90)
        };
        let boxes = format_prepress_page_boxes(w_pt, h_pt, &opts.imposition.prepress);

        let mut font_res = String::from("/Font <<");
        for (tag, fid) in &page_font_lists[p_idx] {
            let _ = write!(font_res, " /{} {} 0 R", tag, fid);
        }
        font_res.push_str(" >>");

        let mut xobj_dict = String::new();
        if !page_xobj_lists[p_idx].is_empty() {
            xobj_dict.push_str(" /XObject <<");
            for (nm, oid) in &page_xobj_lists[p_idx] {
                let _ = write!(xobj_dict, " /{} {} 0 R", nm, oid);
            }
            xobj_dict.push_str(" >>");
        }

        let mut annots_clause = String::new();
        if let Some(aids) = page_annot_ids.get(&p_idx) {
            if !aids.is_empty() {
                annots_clause.push_str(" /Annots [");
                for (i, aid) in aids.iter().enumerate() {
                    if i > 0 {
                        annots_clause.push(' ');
                    }
                    let _ = write!(annots_clause, "{} 0 R", aid);
                }
                annots_clause.push(']');
                if compiled_struct.is_some() {
                    annots_clause.push_str(" /Tabs /S");
                }
            }
        }

        let mut struct_parents_clause = String::new();
        if let Some(ref st) = compiled_struct {
            if let Some(&pkey) = st.page_struct_parents.get(&p_idx) {
                let _ = write!(struct_parents_clause, " /StructParents {}", pkey);
            }
        }

        let gfx_res = format_graphics_resource_clauses(
            &page_extgstate_lists[p_idx],
            &page_shading_lists[p_idx],
            &page_pattern_lists[p_idx],
            &custom_cs_res,
        );

        let page_dict = format!(
            "<< /Type /Page /Parent {} 0 R {} /Resources << {}{}{} >> /Contents {} 0 R{}{} >>",
            pages_root_id,
            boxes,
            font_res,
            xobj_dict,
            gfx_res,
            page_content_ids[p_idx],
            annots_clause,
            struct_parents_clause
        );
        pdf.set_object(page_id, page_dict.into_bytes());
    }

    let mut kids = String::new();
    for &pid in &page_obj_ids {
        let _ = write!(kids, "{} 0 R ", pid);
    }
    pdf.set_object(
        pages_root_id,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.trim_end(),
            page_obj_ids.len()
        )
        .into_bytes(),
    );

    let effective_bookmarks = if !opts.bookmarks.is_empty() {
        opts.bookmarks.clone()
    } else if opts.auto_extract_bookmarks {
        auto_extract_headings_from_pages(&pages)
    } else {
        Vec::new()
    };
    let outline_node_count: usize = effective_bookmarks
        .iter()
        .map(|b| b.total_node_count())
        .sum();
    let outlines_root_id = if !effective_bookmarks.is_empty() {
        let start_id = pdf.next_free_id();
        if let Some((oid, objs)) =
            compile_outline_objects(&effective_bookmarks, start_id, &page_obj_ids)
        {
            for co in objs {
                pdf.set_object(co.obj_id, co.dict_bytes);
            }
            Some(oid)
        } else {
            None
        }
    } else {
        None
    };

    let xmp_meta_id = if opts.metadata.emit_xmp_stream
        || opts.metadata.profile != crate::metadata::PdfConformanceProfile::Standard17
    {
        let xmp = opts
            .metadata
            .build_xmp_packet_bytes(opts.title.as_deref(), opts.author.as_deref());
        Some(pdf.add_raw_precompressed_stream("/Type /Metadata /Subtype /XML", &xmp))
    } else {
        None
    };

    let vprefs_id = if opts.viewer_prefs.has_non_default_entries()
        && (opts.title.is_some()
            || opts.metadata.title.is_some()
            || opts.viewer_prefs.direction.is_some()
            || opts.viewer_prefs.duplex.is_some()
            || opts.viewer_prefs.fit_window
            || opts.viewer_prefs.center_window
            || opts.viewer_prefs.print_scaling.is_some())
    {
        Some(pdf.add_object(opts.viewer_prefs.to_pdf_dict_bytes()))
    } else {
        None
    };

    let output_intent_id = if opts.embed_srgb_output_intent
        || matches!(
            opts.metadata.profile,
            PdfConformanceProfile::PdfA2b | PdfConformanceProfile::PdfA2u
        ) {
        let icc_bytes = build_full_srgb_icc_v2_profile();
        let icc_id = pdf.add_stream(
            "/N 3 /Alternate /DeviceRGB",
            &icc_bytes,
            opts.compress_streams,
        )?;
        let oi_dict = PdfOutputIntentSpec::srgb_pdfa().to_pdf_dict_bytes(icc_id);
        Some(pdf.add_object(oi_dict))
    } else {
        None
    };

    let mut catalog = format!("<< /Type /Catalog /Pages {} 0 R", pages_root_id);
    if !opts.metadata.language.is_empty() && compiled_struct.is_some() {
        let _ = write!(
            catalog,
            " /Lang ({})",
            escape_pdf_literal(&opts.metadata.language)
        );
    }
    if let Some(oid) = outlines_root_id {
        let _ = write!(catalog, " /Outlines {} 0 R", oid);
        if opts.viewer_prefs.page_mode.is_none() {
            catalog.push_str(" /PageMode /UseOutlines");
        }
    }
    if let Some(pm) = opts.viewer_prefs.page_mode {
        let _ = write!(catalog, " /PageMode {}", pm.pdf_name());
    }
    if let Some(pl) = opts.viewer_prefs.page_layout {
        let _ = write!(catalog, " /PageLayout {}", pl.pdf_name());
    }
    if let Some(vid) = vprefs_id {
        let _ = write!(catalog, " /ViewerPreferences {} 0 R", vid);
    }
    if let Some(ref st) = compiled_struct {
        let _ = write!(
            catalog,
            " /MarkInfo << /Marked true /Suspects false >> /StructTreeRoot {} 0 R",
            st.struct_tree_root_id
        );
    }
    if let Some(af_dict_bytes) = compiled_acro {
        let af_id = pdf.add_object(af_dict_bytes);
        let _ = write!(catalog, " /AcroForm {} 0 R", af_id);
    }
    if let Some(mid) = xmp_meta_id {
        let _ = write!(catalog, " /Metadata {} 0 R", mid);
    }
    if let Some(oi_id) = output_intent_id {
        let _ = write!(catalog, " /OutputIntents [{} 0 R]", oi_id);
    }
    catalog.push_str(" >>");
    pdf.set_object(catalog_id, catalog.into_bytes());

    let info_bytes = opts
        .metadata
        .build_info_dict_bytes(opts.title.as_deref(), opts.author.as_deref());
    let info_id = Some(pdf.add_object(info_bytes));

    let needs_id =
        opts.security.is_some() || opts.use_compressed_xref_stream || output_intent_id.is_some();
    let doc_id = needs_id.then(|| {
        compute_deterministic_pdf_id(
            opts.title.as_deref().or(opts.metadata.title.as_deref()),
            page_obj_ids.len(),
            pdf.objects.len(),
        )
    });
    let encrypt_id = opts.security.as_ref().map(|sec_cfg| {
        let id16 = doc_id.unwrap_or([0u8; 16]);
        let compiled_sec = CompiledPdfSecurity::build(sec_cfg, id16);
        pdf.add_object(compiled_sec.encrypt_dict_bytes)
    });

    let struct_elem_count: usize = struct_roots.iter().map(|r| r.total_elem_count()).sum();
    let pdf_bytes = pdf.finish_with_options(
        catalog_id,
        info_id,
        encrypt_id,
        doc_id,
        opts.use_compressed_xref_stream,
        opts.compress_streams,
    )?;

    Ok(PdfExportReport {
        pdf_bytes,
        page_count: page_obj_ids.len(),
        embedded_subset_fonts,
        embedded_images,
        jpeg_passthrough_images,
        outline_node_count,
        link_annot_count: all_links.len(),
        struct_elem_count,
        form_field_count: opts.form_fields.len() + opts.rich_widgets.len(),
    })
}

fn compile_combined_acroform(
    pdf: &mut PdfObjectBuilder,
    opts: &PdfExportOptions,
    page_obj_ids: &[u32],
    page_annot_ids: &mut BTreeMap<usize, Vec<u32>>,
) -> Option<Vec<u8>> {
    if opts.form_fields.is_empty() && opts.rich_widgets.is_empty() {
        return None;
    }
    let start_id = pdf.next_free_id();
    let (helv_id, zadb_id, mut field_ids, next_id) = if !opts.form_fields.is_empty() {
        let c_af = compile_acroform_objects(&opts.form_fields, start_id, page_obj_ids)?;
        for &(oid, ref body) in &c_af.extra_objects {
            pdf.set_object(oid, body.clone());
        }
        for &(p_idx, wid_id) in &c_af.page_widget_ids {
            page_annot_ids.entry(p_idx).or_default().push(wid_id);
        }
        if opts.rich_widgets.is_empty() {
            return Some(c_af.acroform_dict_bytes);
        }
        let existing = extract_field_refs_from_acroform(&c_af.acroform_dict_bytes);
        (
            c_af.helv_font_obj_id,
            c_af.zadb_font_obj_id,
            existing,
            pdf.next_free_id(),
        )
    } else {
        let h_id = pdf.add_object(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        let z_id =
            pdf.add_object(b"<< /Type /Font /Subtype /Type1 /BaseFont /ZapfDingbats >>".to_vec());
        (h_id, z_id, Vec::new(), pdf.next_free_id())
    };
    let rich = compile_rich_widgets(&opts.rich_widgets, next_id, helv_id, page_obj_ids);
    for (oid, body) in rich.objects {
        pdf.set_object(oid, body);
    }
    for (p_idx, wid) in rich.page_widget_ids {
        page_annot_ids.entry(p_idx).or_default().push(wid);
    }
    field_ids.extend(rich.field_obj_ids);
    let mut fields_arr = String::from("[");
    for (i, fid) in field_ids.iter().enumerate() {
        if i > 0 {
            fields_arr.push(' ');
        }
        let _ = write!(fields_arr, "{} 0 R", fid);
    }
    fields_arr.push(']');
    let sig_clause = if rich.has_signature_field {
        " /SigFlags 3"
    } else {
        ""
    };
    Some(
        format!(
            "<< /Fields {} /NeedAppearances false{} /DR << /Font << /Helv {} 0 R /ZaDb {} 0 R >> >> /DA (/Helv 11 Tf 0 0 0 rg) >>",
            fields_arr, sig_clause, helv_id, zadb_id
        )
        .into_bytes(),
    )
}

fn extract_field_refs_from_acroform(dict_bytes: &[u8]) -> Vec<u32> {
    let s = String::from_utf8_lossy(dict_bytes);
    let Some(start) = s.find("/Fields [") else {
        return Vec::new();
    };
    let rest = &s[start + 9..];
    let Some(end) = rest.find(']') else {
        return Vec::new();
    };
    let toks: Vec<&str> = rest[..end].split_whitespace().collect();
    let mut ids = Vec::new();
    let mut i = 0;
    while i + 2 < toks.len() {
        if toks[i + 2] == "R" {
            if let Ok(v) = toks[i].parse::<u32>() {
                ids.push(v);
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    ids
}

#[allow(clippy::too_many_arguments)]
fn emit_glyph_cluster_cmd(
    stream: &mut String,
    fonts: &TrueTypeFontRegistry,
    embed_mode: PdfFontEmbedMode,
    subset_maps: &HashMap<SubsetFontFaceKey, (String, u32, BTreeMap<char, u16>)>,
    page_fonts: &mut Vec<(String, u32)>,
    fallback_cmap: &mut UnicodeCMapTable,
    font_family: &str,
    size_hps: docx4_units::HalfPt,
    bold: bool,
    italic: bool,
    color_hex: &str,
    x: Twip,
    baseline_y: Twip,
    page_h_twip: i32,
    text: &str,
) {
    let (r, g, b) = hex_to_rgb_f32(color_hex);
    let size_pt = (size_hps.0 as f64) * 0.5;
    let base_y_pt = twip_to_pt(Twip(page_h_twip - baseline_y.0));
    let start_x_pt = twip_to_pt(x);

    if matches!(
        embed_mode,
        PdfFontEmbedMode::SubsetFontStream | PdfFontEmbedMode::HybridSubsetWithVectorFallback
    ) && size_pt > 0.5
    {
        let mut all_covered = true;
        let mut runs: Vec<(String, u32, f64, bool, String)> = Vec::new();
        let mut pen_twip = x.0;

        for ch in text.chars() {
            let adv_twip = fonts.char_advance_styled_twip(font_family, bold, italic, ch, size_hps);
            if ch == ' ' || ch == '\u{00A0}' {
                pen_twip += adv_twip.0;
                continue;
            }
            let (ttf_opt, synth_italic) = fonts.resolve_ttf_styled(font_family, bold, italic, ch);
            let matched_sub = ttf_opt.and_then(|ttf| {
                let key = subset_font_face_key(ttf);
                subset_maps.get(&key).and_then(|(ftag, foid, cmap)| {
                    cmap.get(&ch)
                        .copied()
                        .filter(|&g| g != 0)
                        .map(|sub_gid| (ftag.clone(), *foid, sub_gid, synth_italic))
                })
            });

            if let Some((ftag, foid, sub_gid, s_ital)) = matched_sub {
                if !page_fonts.iter().any(|(t, _)| t == &ftag) {
                    page_fonts.push((ftag.clone(), foid));
                }
                let gx_pt = (pen_twip as f64) * 0.05;
                runs.push((ftag, foid, gx_pt, s_ital, format!("{:04X}", sub_gid)));
                pen_twip += adv_twip.0;
            } else {
                all_covered = false;
                break;
            }
        }

        if all_covered {
            if !runs.is_empty() {
                let _ = write!(stream, "q {:.4} {:.4} {:.4} rg BT ", r, g, b);
                for (ftag, _, gx_pt, s_ital, hex_gid) in runs {
                    let skew = if s_ital { 0.18f64 } else { 0.0f64 };
                    let _ = write!(
                        stream,
                        "/{} {:.2} Tf 0 Tr 1 0 {:.3} 1 {:.3} {:.3} Tm <{}> Tj ",
                        ftag, size_pt, skew, gx_pt, base_y_pt, hex_gid
                    );
                }
                stream.push_str("ET Q\n");
            }
            return;
        }
    }

    let mut pen_x_twip = x.0;
    let mut cid_hex = String::with_capacity(text.len() * 4);
    let _ = write!(stream, "q {:.4} {:.4} {:.4} rg ", r, g, b);
    let mut emitted_paths = 0usize;

    for ch in text.chars() {
        let adv_twip = fonts.char_advance_styled_twip(font_family, bold, italic, ch, size_hps);
        let width_1000 = if size_hps.0 > 0 {
            (((adv_twip.0 as i64) * 1000) / (size_hps.to_twip().0.max(1) as i64)).clamp(100, 2000)
                as u16
        } else {
            500
        };
        let cid = fallback_cmap.intern_char(ch, width_1000);
        let _ = write!(cid_hex, "{:04X}", cid);

        let (ttf_opt, synth_italic) = fonts.resolve_ttf_styled(font_family, bold, italic, ch);
        if let Some(ttf) = ttf_opt {
            let gid = ttf.glyph_id(ch);
            if gid != 0 {
                if let Some(outline) = ttf.glyph_outline(gid) {
                    if !outline.segments.is_empty() {
                        let scale_pt = size_pt / (ttf.units_per_em.max(1) as f64);
                        let shear = if synth_italic { 0.18f64 } else { 0.0f64 };
                        let gx_pt = (pen_x_twip as f64) * 0.05;
                        let mut prev_end: Option<(f32, f32)> = None;

                        for seg in &outline.segments {
                            let cont = prev_end
                                .map(|(px, py)| {
                                    (px - seg.x0).abs() <= 1e-3 && (py - seg.y0).abs() <= 1e-3
                                })
                                .unwrap_or(false);
                            if !cont {
                                let mx =
                                    gx_pt + ((seg.x0 as f64) + shear * (seg.y0 as f64)) * scale_pt;
                                let my = base_y_pt + (seg.y0 as f64) * scale_pt;
                                let _ = write!(stream, "{:.3} {:.3} m ", mx, my);
                            }
                            let lx = gx_pt + ((seg.x1 as f64) + shear * (seg.y1 as f64)) * scale_pt;
                            let ly = base_y_pt + (seg.y1 as f64) * scale_pt;
                            let _ = write!(stream, "{:.3} {:.3} l ", lx, ly);
                            prev_end = Some((seg.x1, seg.y1));
                            emitted_paths += 1;
                        }
                    }
                }
            }
        }
        pen_x_twip += adv_twip.0;
    }
    if emitted_paths > 0 {
        stream.push_str("f ");
    }
    stream.push_str("Q\n");

    if !cid_hex.is_empty() && size_pt > 0.5 {
        let _ = writeln!(
            stream,
            "BT /F1 {:.2} Tf 3 Tr 1 0 0 1 {:.3} {:.3} Tm <{}> Tj ET",
            size_pt, start_x_pt, base_y_pt, cid_hex
        );
    }
}

fn embed_subset_ttf_type0(
    pdf: &mut PdfObjectBuilder,
    type0_id: u32,
    art: &crate::subset_ttf::SubsetTtfArtifact,
    compress: bool,
) -> Result<(), String> {
    let mut cmap_tbl = UnicodeCMapTable::new();
    for (&ch, &sub_gid) in &art.char_to_new_gid {
        if sub_gid != 0 {
            let w1000 = art
                .widths_1000
                .get(sub_gid as usize)
                .copied()
                .unwrap_or(500);
            let mut b = [0u8; 4];
            cmap_tbl.intern_explicit_cid(sub_gid, ch.encode_utf8(&mut b), w1000);
        }
    }
    let cmap_bytes = cmap_tbl.compile_cmap_bytes();
    let to_unicode_id = pdf.add_stream("", &cmap_bytes, compress)?;

    let ff2_dict = format!("/Length1 {}", art.sfnt_bytes.len());
    let font_file2_id = pdf.add_stream(&ff2_dict, &art.sfnt_bytes, compress)?;

    let font_desc_id = pdf.add_object(
        format!(
            "<< /Type /FontDescriptor /FontName /{} /Flags 4 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {} 0 R >>",
            art.subset_font_name,
            art.bbox_1000[0],
            art.bbox_1000[1],
            art.bbox_1000[2],
            art.bbox_1000[3],
            art.ascent_1000,
            art.descent_1000,
            art.cap_height_1000,
            font_file2_id
        )
        .into_bytes(),
    );

    let mut w_arr = String::from("0 [");
    for (i, w) in art.widths_1000.iter().enumerate() {
        if i > 0 {
            w_arr.push(' ');
        }
        let _ = write!(w_arr, "{}", w);
    }
    w_arr.push(']');

    let cid_font_id = pdf.add_object(
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {} 0 R /CIDToGIDMap /Identity /DW 500 /W [{}] >>",
            art.subset_font_name, font_desc_id, w_arr
        )
        .into_bytes(),
    );

    pdf.set_object(
        type0_id,
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{} /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
            art.subset_font_name, cid_font_id, to_unicode_id
        )
        .into_bytes(),
    );
    Ok(())
}

fn embed_subset_cff_type0(
    pdf: &mut PdfObjectBuilder,
    type0_id: u32,
    art: &crate::subset_cff::SubsetCffArtifact,
    compress: bool,
) -> Result<(), String> {
    let mut cmap_tbl = UnicodeCMapTable::new();
    for (&ch, &sub_gid) in &art.char_to_new_gid {
        if sub_gid != 0 {
            let w1000 = art
                .widths_1000
                .get(sub_gid as usize)
                .copied()
                .unwrap_or(1000);
            let mut b = [0u8; 4];
            cmap_tbl.intern_explicit_cid(sub_gid, ch.encode_utf8(&mut b), w1000);
        }
    }
    let cmap_bytes = cmap_tbl.compile_cmap_bytes();
    let to_unicode_id = pdf.add_stream("", &cmap_bytes, compress)?;
    let font_file3_id = pdf.add_stream("/Subtype /CIDFontType0C", &art.cff_bytes, compress)?;

    let font_desc_id = pdf.add_object(
        format!(
            "<< /Type /FontDescriptor /FontName /{} /Flags 4 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile3 {} 0 R >>",
            art.subset_font_name,
            art.bbox_1000[0],
            art.bbox_1000[1],
            art.bbox_1000[2],
            art.bbox_1000[3],
            art.ascent_1000,
            art.descent_1000,
            art.cap_height_1000,
            font_file3_id
        )
        .into_bytes(),
    );

    let mut w_arr = String::from("0 [");
    for (i, w) in art.widths_1000.iter().enumerate() {
        if i > 0 {
            w_arr.push(' ');
        }
        let _ = write!(w_arr, "{}", w);
    }
    w_arr.push(']');

    let cid_font_id = pdf.add_object(
        format!(
            "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {} 0 R /DW 1000 /W [{}] >>",
            art.subset_font_name, font_desc_id, w_arr
        )
        .into_bytes(),
    );

    pdf.set_object(
        type0_id,
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{} /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
            art.subset_font_name, cid_font_id, to_unicode_id
        )
        .into_bytes(),
    );
    Ok(())
}

fn build_fallback_unicode_type0_font(
    pdf: &mut PdfObjectBuilder,
    type0_id: u32,
    table: &UnicodeCMapTable,
    compress: bool,
) -> Result<(), String> {
    let cmap_bytes = table.compile_cmap_bytes();
    let to_unicode_id = pdf.add_stream("", &cmap_bytes, compress)?;
    let widths = table.format_pdf_widths_array();

    let font_desc_id = pdf.add_object(
        b"<< /Type /FontDescriptor /FontName /Docx4Unicode /Flags 4 /FontBBox [-200 -300 1200 1000] /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 >>".to_vec(),
    );
    let cid_font_id = pdf.add_object(
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Docx4Unicode /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {} 0 R /DW 600 /W [{}] >>",
            font_desc_id, widths
        )
        .into_bytes(),
    );
    pdf.set_object(
        type0_id,
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /Docx4Unicode /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
            cid_font_id, to_unicode_id
        )
        .into_bytes(),
    );
    Ok(())
}

fn embed_pdf_image_xobject(
    pdf: &mut PdfObjectBuilder,
    img: &DecodedImage,
    compress: bool,
    use_predictor: bool,
) -> Result<u32, String> {
    let (rgb, alpha_opt) = split_rgba_to_rgb_and_alpha(img);
    let smask_clause = if let Some(alpha) = alpha_opt {
        let smask_dict = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8",
            img.width, img.height
        );
        let sm_id = pdf.add_stream(&smask_dict, &alpha, compress)?;
        format!(" /SMask {} 0 R", sm_id)
    } else {
        String::new()
    };

    if compress && use_predictor && img.width >= 4 {
        let predicted = encode_png_predictor_rows(&rgb, img.width, 3);
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns {} >>{}",
            img.width, img.height, img.width, smask_clause
        );
        pdf.add_stream(&dict, &predicted, true)
    } else {
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8{}",
            img.width, img.height, smask_clause
        );
        pdf.add_stream(&dict, &rgb, compress)
    }
}

#[inline]
fn twip_to_pt(t: Twip) -> f64 {
    (t.0 as f64) * 0.05
}

fn hex_to_rgb_f32(hex: &str) -> (f64, f64, f64) {
    let h = hex.trim_start_matches('#');
    if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0) as f64 / 255.0;
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0) as f64 / 255.0;
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0) as f64 / 255.0;
        (r, g, b)
    } else {
        (0.0, 0.0, 0.0)
    }
}

fn pdf_dash_spec(dash: DashPatternBits, lw: f64) -> String {
    if dash.is_solid() {
        return String::from("[] 0 d");
    }
    let u = lw.max(1.0);
    if dash == DashPatternBits::DOT {
        format!("[{:.2} {:.2}] 0 d", u * 1.2, u * 2.0)
    } else if dash == DashPatternBits::DASH_DOT {
        format!(
            "[{:.2} {:.2} {:.2} {:.2}] 0 d",
            u * 4.5,
            u * 2.2,
            u * 1.2,
            u * 2.2
        )
    } else if dash == DashPatternBits::LG_DASH {
        format!("[{:.2} {:.2}] 0 d", u * 7.5, u * 3.0)
    } else {
        format!("[{:.2} {:.2}] 0 d", u * 4.5, u * 3.0)
    }
}

fn append_rounded_rect_path(out: &mut String, x: f64, y: f64, w: f64, h: f64, r: f64) {
    if r <= 0.05 {
        let _ = write!(out, "{:.3} {:.3} {:.3} {:.3} re", x, y, w, h);
        return;
    }
    let k = 0.552_284_75 * r;
    let x0 = x;
    let y0 = y;
    let x1 = x + w;
    let y1 = y + h;
    let _ = write!(
        out,
        "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c {:.3} {:.3} l {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c {:.3} {:.3} l {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c {:.3} {:.3} l {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c h",
        x0 + r, y0,
        x1 - r, y0,
        x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r,
        x1, y1 - r,
        x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1,
        x0 + r, y1,
        x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r,
        x0, y0 + r,
        x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0
    );
}

/// Inspects an exported PDF byte stream and returns its structural summary.
pub fn inspect_and_verify_exported_pdf(
    pdf_bytes: &[u8],
) -> Result<crate::pdf_inspector::ParsedPdfSummary, crate::PdfError> {
    inspect_and_verify_exported_pdf_inner(pdf_bytes).map_err(crate::PdfError::from)
}

fn inspect_and_verify_exported_pdf_inner(
    pdf_bytes: &[u8],
) -> Result<crate::pdf_inspector::ParsedPdfSummary, String> {
    crate::pdf_inspector::inspect_pdf_bytes(pdf_bytes).map_err(String::from)
}

/// Validates an exported PDF byte stream against PDF/UA-1 or PDF/A-2 conformance rules.
pub fn validate_exported_pdf_conformance(
    pdf_bytes: &[u8],
    profile: PdfConformanceProfile,
) -> ConformanceReport {
    validate_pdf_conformance(pdf_bytes, profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_layout::LayoutEngine;
    use docx4_style::StyleSheet;

    #[test]
    fn exports_valid_pdf_17_with_unicode_tounicode_cmap_and_vector_paths() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>docx4 PDF 1.7 한글 및 Vector 검증</w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#
            .as_bytes();
        let doc = docx4_model::parse_document_xml(xml, &Default::default()).unwrap();
        let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
        let mut eng = LayoutEngine::default();
        let pages = eng.layout_document(&doc, &StyleSheet::default(), &fonts);

        let pdf_bytes = export_pages_to_pdf(
            &pages,
            &fonts,
            &PdfExportOptions {
                title: Some(String::from("Phase 5 PDF Test")),
                author: Some(String::from("docx4")),
                compress_streams: false,
                ..PdfExportOptions::default()
            },
        )
        .unwrap();

        assert!(pdf_bytes.starts_with(b"%PDF-1.7\n"));
        let as_lossy = String::from_utf8_lossy(&pdf_bytes);
        assert!(as_lossy.contains("/ToUnicode"));
        assert!(as_lossy.contains("<AC00>") || as_lossy.contains("<D55C>"));
        assert!(as_lossy.ends_with("%%EOF\n"));
    }
}
