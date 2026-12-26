// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 Part 1 §17.7 style inheritance cascade using single-instruction `ToggleBitset16` XOR,
//! `word/theme/theme1.xml` color & HSL tint/shade modulation, `tcBorders` conflict weight solver,
//! and [MS-OI29500] §17.3.2.26 Unicode character-to-font-slot routing.

#![forbid(unsafe_code)]

mod cache;
mod graph;
mod masks;
mod table_look;
#[doc(hidden)]
pub mod theme;

pub use cache::{
    estimate_para_style_bytes, estimate_run_style_bytes, StyleCascadeCache,
    StyleCascadeCacheConfig, StyleCascadeCacheKey, StyleCascadeCacheMetrics,
};
pub use graph::{
    compute_minimal_style_delta, descendants_of, detect_style_cycles, diff_paragraph_props,
    diff_run_props, lowest_common_ancestor, rebase_style_onto, resolve_style_chain_checked,
    topological_style_order, validate_style_graph, ParagraphStyleDelta, ResolvedStyleChain,
    RunStyleDelta, StyleCycle, StyleDiff, StyleGraphIssue, StyleGraphReport,
};
pub use masks::{
    BitIter64, MaskedParagraphAccumulator, MaskedRunAccumulator, ParagraphPropsMask, RunPropsMask,
};
pub use table_look::{
    solve_table_cell_regions, table_region_precedence, TableGridPosition, TableRegionMask,
    TblLookMask,
};
pub use theme::{
    apply_color_transforms, parse_color_transform_ops, resolve_auto_foreground_hex,
    ColorTransformOp, ResolvedThemeRgba, ThemeColorMap, ThemeEffectPrimitive, ThemeEffectStyle,
    ThemeFontCascade, ThemeFormatScheme, ThemeLineStyle,
};

use std::collections::{HashMap, HashSet};

use docx4_model::{
    parse_p_pr, parse_r_pr, serialize_p_pr, serialize_r_pr, word_highlight_name_to_hex,
    CellMarginsSpec, FontSlots, FrameProps, Justification, LineRule, ModelBorderEdge,
    ParagraphBorders, ParagraphProps, RunProps, TabStopKind, TabStopSpec, TableBordersSpec,
    VertAlignRun,
};
use docx4_units::{EighthPt, HalfPt, Line240, ToggleBitset16, Twip};
use docx4_xml::{NamespaceRegistry, XmlDocument, XmlElement, XmlError, XmlLimits, XmlNode};
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    Paragraph,
    Character,
    Table,
    Numbering,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableConditionRegion {
    WholeTable,
    Band1Horz,
    Band2Horz,
    Band1Vert,
    Band2Vert,
    FirstCol,
    LastCol,
    FirstRow,
    LastRow,
    NwCell,
    NeCell,
    SwCell,
    SeCell,
}

#[derive(Debug, Clone, Default)]
pub struct StyleDef {
    pub style_id: String,
    pub kind: Option<StyleKind>,
    pub based_on: Option<String>,
    pub is_default: bool,
    pub p_pr: ParagraphProps,
    pub r_pr: RunProps,
    pub table_conditionals: HashMap<TableConditionRegion, (ParagraphProps, RunProps)>,
}

#[derive(Debug, Clone, Default)]
pub struct ThemeFonts {
    pub major_latin: String,
    pub major_east_asia: String,
    pub minor_latin: String,
    pub minor_east_asia: String,
}

impl ThemeFonts {
    pub fn word_modern_defaults() -> Self {
        Self {
            major_latin: "Calibri Light".to_string(),
            major_east_asia: "맑은 고딕".to_string(),
            minor_latin: "Calibri".to_string(),
            minor_east_asia: "맑은 고딕".to_string(),
        }
    }

    pub fn apply_theme_root(&mut self, root: &XmlElement) {
        let mut stack = vec![root];
        while let Some(el) = stack.pop() {
            if el.local_name() == "fontScheme" {
                for ch in el.child_elements() {
                    if ch.local_name() == "majorFont" {
                        extract_theme_font_group(
                            ch,
                            &mut self.major_latin,
                            &mut self.major_east_asia,
                        );
                    } else if ch.local_name() == "minorFont" {
                        extract_theme_font_group(
                            ch,
                            &mut self.minor_latin,
                            &mut self.minor_east_asia,
                        );
                    }
                }
                return;
            }
            for ch in el.child_elements() {
                stack.push(ch);
            }
        }
    }
}

fn extract_theme_font_group(group: &XmlElement, latin_out: &mut String, ea_out: &mut String) {
    let mut hang_fallback = None;
    for fc in group.child_elements() {
        match fc.local_name() {
            "latin" => {
                if let Some(tf) = fc.attr("typeface").filter(|s| !s.is_empty()) {
                    *latin_out = tf.to_string();
                }
            }
            "ea" => {
                if let Some(tf) = fc.attr("typeface").filter(|s| !s.is_empty()) {
                    *ea_out = tf.to_string();
                }
            }
            "font" => {
                if matches!(
                    fc.attr("script"),
                    Some("Hang") | Some("Jpan") | Some("Hans")
                ) {
                    if let Some(tf) = fc.attr("typeface").filter(|s| !s.is_empty()) {
                        if fc.attr("script") == Some("Hang") || hang_fallback.is_none() {
                            hang_fallback = Some(tf.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(hf) = hang_fallback {
        if ea_out.is_empty() || ea_out == "맑은 고딕" {
            *ea_out = hf;
        }
    }
}

#[derive(Debug, Clone)]
pub struct ThemePalette {
    pub colors: HashMap<String, [u8; 3]>,
}

impl Default for ThemePalette {
    fn default() -> Self {
        let mut colors = HashMap::new();
        colors.insert("dk1".to_string(), [0x00, 0x00, 0x00]);
        colors.insert("lt1".to_string(), [0xFF, 0xFF, 0xFF]);
        colors.insert("dk2".to_string(), [0x44, 0x54, 0x6A]);
        colors.insert("lt2".to_string(), [0xE7, 0xE6, 0xE6]);
        colors.insert("accent1".to_string(), [0x44, 0x72, 0xC4]);
        colors.insert("accent2".to_string(), [0xED, 0x7D, 0x31]);
        colors.insert("accent3".to_string(), [0xA5, 0xA5, 0xA5]);
        colors.insert("accent4".to_string(), [0xFF, 0xC0, 0x00]);
        colors.insert("accent5".to_string(), [0x5B, 0x9B, 0xD5]);
        colors.insert("accent6".to_string(), [0x70, 0xAD, 0x47]);
        colors.insert("hlink".to_string(), [0x05, 0x63, 0xC1]);
        colors.insert("folHlink".to_string(), [0x95, 0x4F, 0x72]);
        colors.insert("text1".to_string(), [0x00, 0x00, 0x00]);
        colors.insert("background1".to_string(), [0xFF, 0xFF, 0xFF]);
        colors.insert("text2".to_string(), [0x44, 0x54, 0x6A]);
        colors.insert("background2".to_string(), [0xE7, 0xE6, 0xE6]);
        Self { colors }
    }
}

impl ThemePalette {
    pub fn resolve_color_hex(
        &self,
        literal_hex: Option<&str>,
        theme_color: Option<&str>,
        theme_tint: Option<u8>,
        theme_shade: Option<u8>,
    ) -> String {
        if let Some(tc) = theme_color {
            if let Some(&base_rgb) = self.colors.get(tc) {
                let modulated = apply_hsl_tint_shade(base_rgb, theme_tint, theme_shade);
                return format!(
                    "{:02X}{:02X}{:02X}",
                    modulated[0], modulated[1], modulated[2]
                );
            }
        }
        match literal_hex {
            Some(h) if h.len() == 6 && h != "auto" => h.to_ascii_uppercase(),
            _ => "000000".to_string(),
        }
    }

    pub fn apply_theme_root(&mut self, root: &XmlElement) {
        let mut stack = vec![root];
        while let Some(el) = stack.pop() {
            if el.local_name() == "clrScheme" {
                for slot in el.child_elements() {
                    if let Some(rgb) = extract_drawingml_rgb(slot) {
                        self.insert_scheme_color_with_aliases(slot.local_name(), rgb);
                    }
                }
                return;
            }
            for ch in el.child_elements() {
                stack.push(ch);
            }
        }
    }

    fn insert_scheme_color_with_aliases(&mut self, key: &str, rgb: [u8; 3]) {
        if !matches!(
            key,
            "dk1"
                | "lt1"
                | "dk2"
                | "lt2"
                | "accent1"
                | "accent2"
                | "accent3"
                | "accent4"
                | "accent5"
                | "accent6"
                | "hlink"
                | "folHlink"
        ) {
            return;
        }
        self.colors.insert(key.to_string(), rgb);
        match key {
            "dk1" => {
                self.colors.insert("text1".to_string(), rgb);
                self.colors.insert("dark1".to_string(), rgb);
            }
            "lt1" => {
                self.colors.insert("background1".to_string(), rgb);
                self.colors.insert("light1".to_string(), rgb);
            }
            "dk2" => {
                self.colors.insert("text2".to_string(), rgb);
                self.colors.insert("dark2".to_string(), rgb);
            }
            "lt2" => {
                self.colors.insert("background2".to_string(), rgb);
                self.colors.insert("light2".to_string(), rgb);
            }
            "hlink" => {
                self.colors.insert("hyperlink".to_string(), rgb);
            }
            "folHlink" => {
                self.colors.insert("followedHyperlink".to_string(), rgb);
            }
            _ => {}
        }
    }
}

pub(crate) fn parse_rgb6_bytes(hex6: &str) -> Option<[u8; 3]> {
    if hex6.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex6[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex6[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex6[4..6], 16).ok()?;
    Some([r, g, b])
}

fn extract_drawingml_rgb(slot: &XmlElement) -> Option<[u8; 3]> {
    for c in slot.child_elements() {
        if c.local_name() == "srgbClr" {
            if let Some(v) = c.attr("val").and_then(parse_rgb6_bytes) {
                return Some(v);
            }
        } else if c.local_name() == "sysClr" {
            if let Some(v) = c
                .attr("lastClr")
                .or_else(|| c.attr("val"))
                .and_then(parse_rgb6_bytes)
            {
                return Some(v);
            }
        }
    }
    None
}

pub fn border_val_style_rank(val: &str) -> u8 {
    match val {
        "none" | "nil" | "" => 0,
        "dotted" => 1,
        "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash" => 2,
        "single" | "wave" => 3,
        "thick" | "triple" => 4,
        "double" | "thinThickSmallGap" | "thickThinSmallGap" => 5,
        _ => 3,
    }
}

/// Applies ECMA-376 §17.18.106 HSL luminance `themeTint` / `themeShade` modulation (`0x00..=0xFF`).
pub fn apply_hsl_tint_shade(rgb: [u8; 3], tint: Option<u8>, shade: Option<u8>) -> [u8; 3] {
    if tint.is_none() && shade.is_none() {
        return rgb;
    }
    let (h, s, mut l) = rgb_to_hsl(rgb);
    if let Some(t) = tint {
        let factor = (t as f64) / 255.0;
        l = l * factor + (1.0 - factor);
    }
    if let Some(sh) = shade {
        let factor = (sh as f64) / 255.0;
        l *= factor;
    }
    hsl_to_rgb(h, s, l.clamp(0.0, 1.0))
}

pub(crate) fn rgb_to_hsl(rgb: [u8; 3]) -> (f64, f64, f64) {
    let r = (rgb[0] as f64) / 255.0;
    let g = (rgb[1] as f64) / 255.0;
    let b = (rgb[2] as f64) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-9 {
        let mut x = (g - b) / d;
        if g < b {
            x += 6.0;
        }
        x / 6.0
    } else if (max - g).abs() < 1e-9 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, s, l)
}

pub(crate) fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [u8; 3] {
    if s.abs() < 1e-9 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let chan = |mut t: f64| -> u8 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        let val = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (val.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    [chan(h + 1.0 / 3.0), chan(h), chan(h - 1.0 / 3.0)]
}

/// ECMA-376 Part 4 `tcBorders` conflict resolution specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorderSpec {
    pub is_explicit_cell: bool,
    pub style_rank: u8, // 0 = nil/none, 1 = dotted, 2 = dashed, 3 = single, 4 = thick, 5 = double
    pub size_eighth_pt: EighthPt,
    pub color_rgb: [u8; 3],
}

impl BorderSpec {
    pub const NONE: Self = Self {
        is_explicit_cell: false,
        style_rank: 0,
        size_eighth_pt: EighthPt(0),
        color_rgb: [0, 0, 0],
    };

    pub fn conflict_weight(&self) -> i32 {
        (self.style_rank as i32) * self.size_eighth_pt.0.max(0)
    }

    pub fn brightness(&self) -> i32 {
        (self.color_rgb[0] as i32) + 2 * (self.color_rgb[1] as i32) + (self.color_rgb[2] as i32)
    }
}

/// Resolves shared edge border conflict between two adjacent table cells (`w:tblCellSpacing == 0`).
pub fn resolve_tc_border_conflict<'a>(
    first: &'a BorderSpec,
    second: &'a BorderSpec,
) -> &'a BorderSpec {
    if first.style_rank == 0 {
        return second;
    }
    if second.style_rank == 0 {
        return first;
    }
    if first.is_explicit_cell != second.is_explicit_cell {
        return if first.is_explicit_cell {
            first
        } else {
            second
        };
    }
    let w1 = first.conflict_weight();
    let w2 = second.conflict_weight();
    if w1 != w2 {
        return if w1 > w2 { first } else { second };
    }
    if first.style_rank != second.style_rank {
        return if first.style_rank > second.style_rank {
            first
        } else {
            second
        };
    }
    let b1 = first.brightness();
    let b2 = second.brightness();
    if b1 != b2 {
        return if b1 < b2 { first } else { second };
    }
    first
}

/// Table-level style properties (`<w:tblPr>` inside `<w:style w:type="table">`),
/// including inherited table borders, default cell margins, and table indent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableStyleProps {
    pub borders: TableBordersSpec,
    pub cell_margins: CellMarginsSpec,
    pub indent_left: Option<Twip>,
}

#[derive(Debug, Clone)]
pub struct StyleSheet {
    pub doc_default_p: ParagraphProps,
    pub doc_default_r: RunProps,
    pub default_paragraph_style: Option<String>,
    pub styles: HashMap<String, StyleDef>,
    pub table_style_props: HashMap<String, TableStyleProps>,
    pub theme_fonts: ThemeFonts,
    pub theme_palette: ThemePalette,
}

impl Default for StyleSheet {
    fn default() -> Self {
        Self {
            doc_default_p: ParagraphProps::default(),
            doc_default_r: RunProps {
                size_hps: Some(HalfPt(20)),
                ..RunProps::default()
            },
            default_paragraph_style: None,
            styles: HashMap::new(),
            table_style_props: HashMap::new(),
            theme_fonts: ThemeFonts::word_modern_defaults(),
            theme_palette: ThemePalette::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedParagraphStyle {
    pub keep_next: bool,
    pub keep_lines: bool,
    pub page_break_before: bool,
    pub widow_control: bool,
    pub word_wrap: bool,
    pub snap_to_grid: bool,
    pub contextual_spacing: bool,
    pub space_before: Twip,
    pub space_after: Twip,
    pub line_rule: LineRule,
    pub line_auto: Line240,
    pub line_twip: Twip,
    pub indent_left: Twip,
    pub indent_right: Twip,
    pub indent_first_line: Twip,
    pub indent_hanging: Twip,
    pub justification: Justification,
    pub borders: Option<ParagraphBorders>,
    pub shading_fill_hex: Option<String>,
    pub tabs: Vec<TabStopSpec>,
    pub frame_pr: Option<FrameProps>,
    pub suppress_line_numbers: bool,
    pub suppress_auto_hyphens: bool,
    pub bidi: bool,
    pub kinsoku: bool,
    pub overflow_punct: bool,
    pub top_line_punct: bool,
    pub auto_space_de: bool,
    pub auto_space_dn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRunStyle {
    pub fonts: FontSlots,
    pub toggle_bits: u16,
    pub bold: bool,
    pub italic: bool,
    pub caps: bool,
    pub small_caps: bool,
    pub strike: bool,
    pub dstrike: bool,
    pub vanish: bool,
    pub size_hps: HalfPt,
    pub color_hex: String,
    pub underline_style: Option<String>,
    pub underline_color_hex: Option<String>,
    pub vert_align: VertAlignRun,
    pub highlight_hex: Option<String>,
    pub shading_fill_hex: Option<String>,
    pub char_spacing_twip: Twip,
    pub char_scale_pct: u16,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TableCellContext<'a> {
    pub table_style_id: Option<&'a str>,
    pub active_regions: &'a [TableConditionRegion],
}

impl StyleSheet {
    pub fn parse_styles_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let doc = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut sheet = StyleSheet::default();

        for child in doc.root.child_elements() {
            match child.qname.as_str() {
                "w:docDefaults" => {
                    for dc in child.child_elements() {
                        if dc.qname == "w:rPrDefault" {
                            if let Some(rpr) = dc.find_child("w:rPr") {
                                sheet.doc_default_r = parse_r_pr(rpr);
                            }
                        } else if dc.qname == "w:pPrDefault" {
                            if let Some(ppr) = dc.find_child("w:pPr") {
                                sheet.doc_default_p = parse_p_pr(ppr);
                            }
                        }
                    }
                }
                "w:style" => {
                    if let Some(sd) = parse_style_def(child) {
                        if let Some(tsp) = parse_style_tbl_pr(child) {
                            sheet.table_style_props.insert(sd.style_id.clone(), tsp);
                        }
                        if sd.is_default && sd.kind == Some(StyleKind::Paragraph) {
                            sheet.default_paragraph_style = Some(sd.style_id.clone());
                        }
                        sheet.styles.insert(sd.style_id.clone(), sd);
                    }
                }
                _ => {}
            }
        }
        Ok(sheet)
    }

    /// Serializes this `StyleSheet` into a standalone ECMA-376 `word/styles.xml` document.
    pub fn serialize_styles_xml(&self) -> Vec<u8> {
        self.serialize_styles_xml_with_base(None, &XmlLimits::default())
    }

    /// Serializes this `StyleSheet` into `word/styles.xml`, optionally merging into an
    /// existing `base_xml` to preserve `<w:latentStyles>`, style ordering, `<w:name>`,
    /// `<w:qFormat>`, `<w:uiPriority>`, and other residual elements.
    pub fn serialize_styles_xml_with_base(
        &self,
        base_xml: Option<&[u8]>,
        limits: &XmlLimits,
    ) -> Vec<u8> {
        let parsed_base = base_xml.and_then(|b| docx4_xml::parse_xml_bytes(b, limits).ok());
        let (declaration, mut namespaces, mut root) = match parsed_base {
            Some(doc) => (doc.declaration, doc.root_namespaces, doc.root),
            None => {
                let mut ns = NamespaceRegistry::default();
                ns.insert_or_keep(
                    "xmlns:w".to_string(),
                    "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
                );
                let mut r = XmlElement::new("w:styles");
                r.set_attr(
                    "xmlns:w",
                    "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
                );
                (
                    Some(
                        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string(),
                    ),
                    ns,
                    r,
                )
            }
        };

        let has_w_ns = root.attrs.iter().any(|(k, _)| k == "xmlns:w")
            || namespaces.uri_for_prefix("w").is_some();
        if !has_w_ns {
            root.set_attr(
                "xmlns:w",
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            );
            namespaces.insert_or_keep(
                "xmlns:w".to_string(),
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
            );
        }

        let doc_defaults_el = build_doc_defaults_element(&self.doc_default_r, &self.doc_default_p);
        let mut emitted_defaults = false;
        let mut emitted_ids = HashSet::new();
        let mut new_children = Vec::with_capacity(root.children.len() + self.styles.len());

        for node in root.children.drain(..) {
            match node {
                XmlNode::Element(el) if el.qname == "w:docDefaults" => {
                    if !emitted_defaults {
                        if let Some(dd) = &doc_defaults_el {
                            new_children.push(XmlNode::Element(dd.clone()));
                        }
                        emitted_defaults = true;
                    }
                }
                XmlNode::Element(el) if el.qname == "w:style" => {
                    if let Some(sid) = el.attr("w:styleId").map(str::to_string) {
                        if let Some(sd) = self.styles.get(&sid) {
                            let updated = merge_style_def_into_element(
                                Some(el),
                                sd,
                                self.table_style_props.get(&sid),
                            );
                            new_children.push(XmlNode::Element(updated));
                            emitted_ids.insert(sid);
                        }
                    }
                }
                other => new_children.push(other),
            }
        }

        if !emitted_defaults {
            if let Some(dd) = doc_defaults_el {
                new_children.insert(0, XmlNode::Element(dd));
            }
        }

        let mut remaining_ids: Vec<&String> = self
            .styles
            .keys()
            .filter(|id| !emitted_ids.contains(id.as_str()))
            .collect();
        remaining_ids.sort();
        for sid in remaining_ids {
            if let Some(sd) = self.styles.get(sid) {
                let el = merge_style_def_into_element(None, sd, self.table_style_props.get(sid));
                new_children.push(XmlNode::Element(el));
            }
        }

        root.children = new_children;
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: declaration.or_else(|| {
                Some("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string())
            }),
            root_namespaces: namespaces,
            root,
        })
    }

    pub fn apply_theme_xml(&mut self, bytes: &[u8], limits: &XmlLimits) -> Result<(), XmlError> {
        let doc = docx4_xml::parse_xml_bytes(bytes, limits)?;
        self.theme_palette.apply_theme_root(&doc.root);
        self.theme_fonts.apply_theme_root(&doc.root);
        Ok(())
    }

    pub fn model_border_to_spec(
        &self,
        edge: &ModelBorderEdge,
        is_explicit_cell: bool,
    ) -> BorderSpec {
        let rank = border_val_style_rank(&edge.val);
        if rank == 0 {
            return BorderSpec {
                is_explicit_cell,
                style_rank: 0,
                size_eighth_pt: EighthPt(0),
                color_rgb: [0, 0, 0],
            };
        }
        let hex = self.theme_palette.resolve_color_hex(
            edge.color_hex.as_deref(),
            edge.theme_color.as_deref(),
            edge.theme_tint,
            edge.theme_shade,
        );
        let rgb = parse_rgb6_bytes(&hex).unwrap_or([0, 0, 0]);
        BorderSpec {
            is_explicit_cell,
            style_rank: rank,
            size_eighth_pt: EighthPt((edge.sz_eighth_pt as i32).max(2)),
            color_rgb: rgb,
        }
    }

    /// Resolves inherited table-level properties (`w:tblBorders`, `w:tblCellMar`, `w:tblInd`)
    /// along the `w:basedOn` chain for `table_style_id`, applying the ECMA-376 built-in `TableGrid`
    /// 0.5pt (`sz=4`, `#000000`) single borders whenever `TableGrid` is referenced or inherited.
    pub fn resolve_table_style_props(&self, table_style_id: Option<&str>) -> TableStyleProps {
        let mut out = TableStyleProps::default();
        let Some(ts_id) = table_style_id.filter(|s| !s.trim().is_empty()) else {
            return out;
        };
        let chain = self.collect_based_on_chain(ts_id);
        let mut inherits_table_grid = is_builtin_table_grid_id(ts_id);
        for sd in &chain {
            if is_builtin_table_grid_id(&sd.style_id)
                || sd
                    .based_on
                    .as_deref()
                    .map(is_builtin_table_grid_id)
                    .unwrap_or(false)
            {
                inherits_table_grid = true;
            }
            if let Some(tsp) = self.table_style_props.get(&sd.style_id) {
                merge_table_style_props(&mut out, tsp);
            }
        }
        if let Some(tsp) = self.table_style_props.get(ts_id) {
            if chain.is_empty() {
                merge_table_style_props(&mut out, tsp);
            }
        }
        if inherits_table_grid {
            let def_edge = builtin_table_grid_border_edge();
            if out.borders.top.is_none() {
                out.borders.top = Some(def_edge.clone());
            }
            if out.borders.bottom.is_none() {
                out.borders.bottom = Some(def_edge.clone());
            }
            if out.borders.left.is_none() {
                out.borders.left = Some(def_edge.clone());
            }
            if out.borders.right.is_none() {
                out.borders.right = Some(def_edge.clone());
            }
            if out.borders.inside_h.is_none() {
                out.borders.inside_h = Some(def_edge.clone());
            }
            if out.borders.inside_v.is_none() {
                out.borders.inside_v = Some(def_edge);
            }
            if out.cell_margins.top.is_none() {
                out.cell_margins.top = Some(Twip::ZERO);
            }
            if out.cell_margins.bottom.is_none() {
                out.cell_margins.bottom = Some(Twip::ZERO);
            }
            if out.cell_margins.left.is_none() {
                out.cell_margins.left = Some(Twip(108));
            }
            if out.cell_margins.right.is_none() {
                out.cell_margins.right = Some(Twip(108));
            }
            if out.indent_left.is_none() {
                out.indent_left = Some(Twip::ZERO);
            }
        }
        out
    }

    pub fn fingerprint(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.default_paragraph_style.hash(&mut h);
        self.theme_fonts.major_latin.hash(&mut h);
        self.theme_fonts.major_east_asia.hash(&mut h);
        self.theme_fonts.minor_latin.hash(&mut h);
        self.theme_fonts.minor_east_asia.hash(&mut h);
        self.doc_default_r.size_hps.map(|s| s.0).hash(&mut h);
        self.doc_default_r.color_hex.hash(&mut h);
        self.doc_default_p.space_after.map(|s| s.0).hash(&mut h);
        self.doc_default_p
            .line_spacing_auto
            .map(|s| s.0)
            .hash(&mut h);
        let mut keys: Vec<&String> = self.styles.keys().collect();
        keys.sort();
        for k in keys {
            k.hash(&mut h);
            if let Some(sd) = self.styles.get(k) {
                sd.based_on.hash(&mut h);
                sd.r_pr.size_hps.map(|s| s.0).hash(&mut h);
                sd.r_pr.toggles.0.hash(&mut h);
                sd.r_pr.color_hex.hash(&mut h);
                sd.p_pr.space_before.map(|s| s.0).hash(&mut h);
                sd.p_pr.space_after.map(|s| s.0).hash(&mut h);
                sd.p_pr.indent_left.map(|s| s.0).hash(&mut h);
            }
        }
        let mut ckeys: Vec<&String> = self.theme_palette.colors.keys().collect();
        ckeys.sort();
        for ck in ckeys {
            ck.hash(&mut h);
            self.theme_palette.colors[ck].hash(&mut h);
        }
        let mut tkeys: Vec<&String> = self.table_style_props.keys().collect();
        tkeys.sort();
        for tk in tkeys {
            tk.hash(&mut h);
            if let Some(tsp) = self.table_style_props.get(tk) {
                tsp.borders.top.is_some().hash(&mut h);
                tsp.borders.bottom.is_some().hash(&mut h);
                tsp.borders.left.is_some().hash(&mut h);
                tsp.borders.right.is_some().hash(&mut h);
                tsp.borders.inside_h.is_some().hash(&mut h);
                tsp.borders.inside_v.is_some().hash(&mut h);
                tsp.indent_left.map(|v| v.0).hash(&mut h);
            }
        }
        h.finish()
    }

    pub fn resolve_paragraph(
        &self,
        direct: &ParagraphProps,
        table_ctx: Option<TableCellContext<'_>>,
    ) -> ResolvedParagraphStyle {
        self.resolve_paragraph_masked_with_cost(direct, table_ctx).0
    }

    /// Resolves paragraph properties using `O(1)` 64-bit `ParagraphPropsMask` top-down pruning
    /// and returns `(resolved, recompute_cost_units)` for cost-aware caching.
    pub fn resolve_paragraph_masked_with_cost(
        &self,
        direct: &ParagraphProps,
        table_ctx: Option<TableCellContext<'_>>,
    ) -> (ResolvedParagraphStyle, u32) {
        let mut acc = MaskedParagraphAccumulator::new();
        let mut cost = 1u32;
        acc.apply_fallback_layer(direct, ParagraphPropsMask::from_para_props(direct));
        self.apply_para_style_chain(&mut acc, direct, &mut cost);
        self.apply_table_para_layers(&mut acc, table_ctx, &mut cost);
        acc.apply_fallback_layer(
            &self.doc_default_p,
            ParagraphPropsMask::from_para_props(&self.doc_default_p),
        );
        (finalize_resolved_paragraph(acc.into_props()), cost)
    }

    pub fn resolve_paragraph_num_pr(&self, direct: &ParagraphProps) -> (Option<i32>, Option<u8>) {
        let mut num_id = direct.num_id;
        let mut num_ilvl = direct.num_ilvl;
        if num_id.is_some() && num_ilvl.is_some() {
            return (num_id, num_ilvl);
        }
        let target = direct
            .style_id
            .as_deref()
            .or(self.default_paragraph_style.as_deref());
        if let Some(ps_id) = target {
            for s in self.collect_based_on_chain(ps_id).into_iter().rev() {
                if num_id.is_none() {
                    num_id = s.p_pr.num_id;
                }
                if num_ilvl.is_none() {
                    num_ilvl = s.p_pr.num_ilvl;
                }
                if num_id.is_some() && num_ilvl.is_some() {
                    break;
                }
            }
        }
        (num_id, num_ilvl)
    }

    fn apply_para_style_chain(
        &self,
        acc: &mut MaskedParagraphAccumulator,
        direct: &ParagraphProps,
        cost: &mut u32,
    ) {
        let target = direct
            .style_id
            .as_deref()
            .or(self.default_paragraph_style.as_deref());
        if let Some(ps_id) = target {
            for s in self.collect_based_on_chain(ps_id).into_iter().rev() {
                *cost += 2;
                acc.apply_fallback_layer(&s.p_pr, ParagraphPropsMask::from_para_props(&s.p_pr));
            }
        }
    }

    fn apply_table_para_layers(
        &self,
        acc: &mut MaskedParagraphAccumulator,
        table_ctx: Option<TableCellContext<'_>>,
        cost: &mut u32,
    ) {
        let Some(tctx) = table_ctx else {
            return;
        };
        let Some(ts_id) = tctx.table_style_id else {
            return;
        };
        let regions_rev =
            TableRegionMask::from_regions(tctx.active_regions).to_reverse_ordered_vec();
        for s in self.collect_based_on_chain(ts_id).into_iter().rev() {
            for region in &regions_rev {
                if let Some((cp, _)) = s.table_conditionals.get(region) {
                    *cost += 3;
                    acc.apply_fallback_layer(cp, ParagraphPropsMask::from_para_props(cp));
                }
            }
            *cost += 2;
            acc.apply_fallback_layer(&s.p_pr, ParagraphPropsMask::from_para_props(&s.p_pr));
        }
    }

    /// Resolves effective run properties using branchless `ToggleBitset16` XOR across all 16 toggle bits
    /// and `O(1)` 64-bit `RunPropsMask` top-down pruning for non-toggle properties.
    pub fn resolve_run(
        &self,
        para_direct: &ParagraphProps,
        run_direct: &RunProps,
        table_ctx: Option<TableCellContext<'_>>,
    ) -> ResolvedRunStyle {
        self.resolve_run_masked_with_cost(para_direct, run_direct, table_ctx)
            .0
    }

    /// Resolves run properties with `O(1)` `RunPropsMask` layer skipping and returns `(resolved, cost)`.
    pub fn resolve_run_masked_with_cost(
        &self,
        para_direct: &ParagraphProps,
        run_direct: &RunProps,
        table_ctx: Option<TableCellContext<'_>>,
    ) -> (ResolvedRunStyle, u32) {
        let mut acc = MaskedRunAccumulator::new();
        let mut cost = 1u32;

        acc.apply_fallback_layer(run_direct, RunPropsMask::from_run_props(run_direct));

        let c_toggles = self.apply_char_style_run_layer(&mut acc, run_direct, &mut cost);
        let p_toggles = self.apply_para_style_run_layer(&mut acc, para_direct, &mut cost);
        let t_toggles = self.apply_table_style_run_layer(&mut acc, table_ctx, &mut cost);

        acc.apply_fallback_layer(
            &self.doc_default_r,
            RunPropsMask::from_run_props(&self.doc_default_r),
        );

        let toggle_bits = ToggleBitset16::resolve_ecma376_xor(
            sync_legacy_toggles(&self.doc_default_r),
            t_toggles,
            p_toggles,
            c_toggles,
            sync_legacy_toggles(run_direct),
        );
        let resolved = self.finalize_resolved_run(acc.into_props(), toggle_bits);
        (resolved, cost)
    }

    /// Resolves paragraph and run styles for a table cell from `w:tblLook` and grid coordinates directly.
    pub fn resolve_table_cell(
        &self,
        table_style_id: Option<&str>,
        tbl_look: TblLookMask,
        pos: TableGridPosition,
        para_direct: &ParagraphProps,
        run_direct: &RunProps,
    ) -> (ResolvedParagraphStyle, ResolvedRunStyle) {
        let active = solve_table_cell_regions(tbl_look, pos).to_ordered_vec();
        let ctx = TableCellContext {
            table_style_id,
            active_regions: &active,
        };
        let p = self.resolve_paragraph(para_direct, Some(ctx));
        let r = self.resolve_run(para_direct, run_direct, Some(ctx));
        (p, r)
    }

    fn apply_char_style_run_layer(
        &self,
        acc: &mut MaskedRunAccumulator,
        run_direct: &RunProps,
        cost: &mut u32,
    ) -> ToggleBitset16 {
        let mut toggles = ToggleBitset16::empty();
        if let Some(cs_id) = run_direct.style_id.as_deref() {
            let chain = self.collect_based_on_chain(cs_id);
            for s in &chain {
                toggles = toggles.override_with(sync_legacy_toggles(&s.r_pr));
            }
            for s in chain.into_iter().rev() {
                *cost += 2;
                acc.apply_fallback_layer(&s.r_pr, RunPropsMask::from_run_props(&s.r_pr));
            }
        }
        toggles
    }

    fn apply_para_style_run_layer(
        &self,
        acc: &mut MaskedRunAccumulator,
        para_direct: &ParagraphProps,
        cost: &mut u32,
    ) -> ToggleBitset16 {
        let mut toggles = ToggleBitset16::empty();
        let target_p_style = para_direct
            .style_id
            .as_deref()
            .or(self.default_paragraph_style.as_deref());
        if let Some(ps_id) = target_p_style {
            let chain = self.collect_based_on_chain(ps_id);
            for s in &chain {
                toggles = toggles.override_with(sync_legacy_toggles(&s.r_pr));
            }
            for s in chain.into_iter().rev() {
                *cost += 2;
                acc.apply_fallback_layer(&s.r_pr, RunPropsMask::from_run_props(&s.r_pr));
            }
        }
        toggles
    }

    fn apply_table_style_run_layer(
        &self,
        acc: &mut MaskedRunAccumulator,
        table_ctx: Option<TableCellContext<'_>>,
        cost: &mut u32,
    ) -> ToggleBitset16 {
        let mut toggles = ToggleBitset16::empty();
        let Some(tctx) = table_ctx else {
            return toggles;
        };
        let Some(ts_id) = tctx.table_style_id else {
            return toggles;
        };
        let regions = TableRegionMask::from_regions(tctx.active_regions).to_ordered_vec();
        let chain = self.collect_based_on_chain(ts_id);
        for s in &chain {
            toggles = toggles.override_with(sync_legacy_toggles(&s.r_pr));
            for region in &regions {
                if let Some((_, cr)) = s.table_conditionals.get(region) {
                    toggles = toggles.override_with(sync_legacy_toggles(cr));
                }
            }
        }
        for s in chain.into_iter().rev() {
            for region in regions.iter().rev() {
                if let Some((_, cr)) = s.table_conditionals.get(region) {
                    *cost += 3;
                    acc.apply_fallback_layer(cr, RunPropsMask::from_run_props(cr));
                }
            }
            *cost += 2;
            acc.apply_fallback_layer(&s.r_pr, RunPropsMask::from_run_props(&s.r_pr));
        }
        toggles
    }

    fn finalize_resolved_run(&self, flat: RunProps, toggle_bits: u16) -> ResolvedRunStyle {
        let caps = (toggle_bits & ToggleBitset16::CAPS) != 0;
        let dstrike = (toggle_bits & ToggleBitset16::DSTRIKE) != 0;
        let color_hex = self.theme_palette.resolve_color_hex(
            flat.color_hex.as_deref(),
            flat.theme_color.as_deref(),
            flat.theme_tint,
            flat.theme_shade,
        );
        let (underline_style, underline_color_hex) =
            self.resolve_underline_spec(flat.underline.as_ref());
        let highlight_hex = flat
            .highlight
            .as_deref()
            .and_then(word_highlight_name_to_hex)
            .map(str::to_string);

        ResolvedRunStyle {
            fonts: flat.fonts.unwrap_or_default(),
            toggle_bits,
            bold: (toggle_bits & ToggleBitset16::BOLD) != 0,
            italic: (toggle_bits & ToggleBitset16::ITALIC) != 0,
            caps,
            small_caps: !caps && ((toggle_bits & ToggleBitset16::SMALL_CAPS) != 0),
            strike: !dstrike && ((toggle_bits & ToggleBitset16::STRIKE) != 0),
            dstrike,
            vanish: (toggle_bits & ToggleBitset16::VANISH) != 0,
            size_hps: flat.size_hps.unwrap_or(HalfPt(20)),
            color_hex,
            underline_style,
            underline_color_hex,
            vert_align: flat.vert_align.unwrap_or(VertAlignRun::Baseline),
            highlight_hex,
            shading_fill_hex: flat.shading_fill_hex,
            char_spacing_twip: flat.char_spacing_twip.unwrap_or(Twip::ZERO),
            char_scale_pct: flat.char_scale_pct.unwrap_or(100),
        }
    }

    fn resolve_underline_spec(
        &self,
        spec: Option<&docx4_model::UnderlineSpec>,
    ) -> (Option<String>, Option<String>) {
        let Some(u) = spec.filter(|u| u.is_active()) else {
            return (None, None);
        };
        let uc = if u.color_hex.is_some() || u.theme_color.is_some() {
            Some(self.theme_palette.resolve_color_hex(
                u.color_hex.as_deref(),
                u.theme_color.as_deref(),
                u.theme_tint,
                u.theme_shade,
            ))
        } else {
            None
        };
        (Some(u.val.clone()), uc)
    }

    pub fn font_for_char(&self, resolved: &ResolvedRunStyle, ch: char) -> String {
        let slot = classify_char_slot(ch, resolved.fonts.hint.as_deref());
        let f = &resolved.fonts;
        let pick = |theme: Option<&str>, lit: Option<&str>| {
            theme.and_then(|t| self.resolve_theme_slot(t)).or_else(|| {
                lit.and_then(|t| self.resolve_theme_slot(t))
                    .or_else(|| lit.map(str::to_string))
            })
        };
        let chosen = match slot {
            CharFontSlot::Ascii => pick(f.ascii_theme.as_deref(), f.ascii.as_deref()),
            CharFontSlot::HAnsi => pick(f.h_ansi_theme.as_deref(), f.h_ansi.as_deref())
                .or_else(|| pick(f.ascii_theme.as_deref(), f.ascii.as_deref())),
            CharFontSlot::EastAsia => {
                let ea = pick(f.east_asia_theme.as_deref(), f.east_asia.as_deref());
                let asc = pick(f.ascii_theme.as_deref(), f.ascii.as_deref());
                let han = pick(f.h_ansi_theme.as_deref(), f.h_ansi.as_deref());
                if ea.as_deref() == Some("Times New Roman") && asc == han {
                    asc.or(ea)
                } else {
                    ea
                }
            }
            CharFontSlot::ComplexScript => f
                .cs_theme
                .as_deref()
                .and_then(|t| self.resolve_theme_slot(t))
                .or_else(|| f.cs.clone())
                .or_else(|| pick(f.ascii_theme.as_deref(), f.ascii.as_deref())),
        };
        chosen.unwrap_or_else(|| match slot {
            CharFontSlot::EastAsia => self.theme_fonts.minor_east_asia.clone(),
            _ => self.theme_fonts.minor_latin.clone(),
        })
    }

    fn resolve_theme_slot(&self, token: &str) -> Option<String> {
        match token {
            "majorAscii" | "majorHAnsi" | "majorBidi" | "+mj-lt" | "+mj-cs" => {
                Some(self.theme_fonts.major_latin.clone())
            }
            "majorEastAsia" | "+mj-ea" => Some(self.theme_fonts.major_east_asia.clone()),
            "minorAscii" | "minorHAnsi" | "minorBidi" | "+mn-lt" | "+mn-cs" => {
                Some(self.theme_fonts.minor_latin.clone())
            }
            "minorEastAsia" | "+mn-ea" => Some(self.theme_fonts.minor_east_asia.clone()),
            _ => None,
        }
    }

    fn collect_based_on_chain(&self, leaf_id: &str) -> Vec<&StyleDef> {
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut cur = Some(leaf_id);
        while let Some(id) = cur {
            if !visited.insert(id) {
                break;
            }
            if let Some(sd) = self.styles.get(id) {
                chain.push(sd);
                cur = sd.based_on.as_deref();
            } else {
                break;
            }
        }
        chain.reverse();
        chain
    }
}

#[inline]
fn sync_legacy_toggles(r: &RunProps) -> ToggleBitset16 {
    let mut tb = r.toggles;
    if r.bold.is_some() {
        tb.set(ToggleBitset16::BOLD, r.bold);
    }
    if r.italic.is_some() {
        tb.set(ToggleBitset16::ITALIC, r.italic);
    }
    if r.caps.is_some() {
        tb.set(ToggleBitset16::CAPS, r.caps);
    }
    if r.small_caps.is_some() {
        tb.set(ToggleBitset16::SMALL_CAPS, r.small_caps);
    }
    if r.strike.is_some() {
        tb.set(ToggleBitset16::STRIKE, r.strike);
    }
    if r.dstrike.is_some() {
        tb.set(ToggleBitset16::DSTRIKE, r.dstrike);
    }
    if r.vanish.is_some() {
        tb.set(ToggleBitset16::VANISH, r.vanish);
    }
    tb
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharFontSlot {
    Ascii,
    HAnsi,
    EastAsia,
    ComplexScript,
}

pub fn classify_char_slot(ch: char, hint: Option<&str>) -> CharFontSlot {
    let u = ch as u32;
    let ea_hint = hint == Some("eastAsia");
    match u {
        0x0000..=0x007F => CharFontSlot::Ascii,
        0x0590..=0x07BF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE => CharFontSlot::ComplexScript,
        0x1100..=0x11FF
        | 0x2F00..=0x9FAF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7AF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFFEF => CharFontSlot::EastAsia,
        0x02B0..=0x04FF | 0x2000..=0x27BF | 0x2E80..=0x2EFF | 0xE000..=0xF8FF => {
            if ea_hint {
                CharFontSlot::EastAsia
            } else {
                CharFontSlot::HAnsi
            }
        }
        _ => CharFontSlot::HAnsi,
    }
}

fn is_builtin_table_grid_id(id: &str) -> bool {
    id.eq_ignore_ascii_case("TableGrid") || id.eq_ignore_ascii_case("Table Grid")
}

fn builtin_table_grid_border_edge() -> ModelBorderEdge {
    ModelBorderEdge {
        val: "single".to_string(),
        sz_eighth_pt: 4,
        space_pt: 0,
        color_hex: Some("000000".to_string()),
        theme_color: None,
        theme_tint: None,
        theme_shade: None,
    }
}

fn merge_table_style_props(dst: &mut TableStyleProps, src: &TableStyleProps) {
    copy_if_some(&mut dst.borders.top, &src.borders.top);
    copy_if_some(&mut dst.borders.bottom, &src.borders.bottom);
    copy_if_some(&mut dst.borders.left, &src.borders.left);
    copy_if_some(&mut dst.borders.right, &src.borders.right);
    copy_if_some(&mut dst.borders.inside_h, &src.borders.inside_h);
    copy_if_some(&mut dst.borders.inside_v, &src.borders.inside_v);
    copy_if_some(&mut dst.cell_margins.top, &src.cell_margins.top);
    copy_if_some(&mut dst.cell_margins.bottom, &src.cell_margins.bottom);
    copy_if_some(&mut dst.cell_margins.left, &src.cell_margins.left);
    copy_if_some(&mut dst.cell_margins.right, &src.cell_margins.right);
    copy_if_some(&mut dst.indent_left, &src.indent_left);
}

fn parse_style_border_edge(el: &XmlElement) -> ModelBorderEdge {
    ModelBorderEdge {
        val: el.attr("w:val").unwrap_or("none").to_string(),
        sz_eighth_pt: el
            .attr("w:sz")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0),
        space_pt: el
            .attr("w:space")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0),
        color_hex: el
            .attr("w:color")
            .filter(|c| *c != "auto")
            .map(str::to_string),
        theme_color: el.attr("w:themeColor").map(str::to_string),
        theme_tint: el
            .attr("w:themeTint")
            .and_then(|v| u8::from_str_radix(v, 16).ok()),
        theme_shade: el
            .attr("w:themeShade")
            .and_then(|v| u8::from_str_radix(v, 16).ok()),
    }
}

fn parse_style_tbl_pr(style_el: &XmlElement) -> Option<TableStyleProps> {
    let tbl_pr = style_el.find_child("w:tblPr")?;
    let mut out = TableStyleProps::default();
    let mut has_any = false;
    for c in tbl_pr.child_elements() {
        match c.qname.as_str() {
            "w:tblBorders" => {
                for bc in c.child_elements() {
                    let edge = parse_style_border_edge(bc);
                    match bc.local_name() {
                        "top" => {
                            out.borders.top = Some(edge);
                            has_any = true;
                        }
                        "bottom" => {
                            out.borders.bottom = Some(edge);
                            has_any = true;
                        }
                        "left" | "start" => {
                            out.borders.left = Some(edge);
                            has_any = true;
                        }
                        "right" | "end" => {
                            out.borders.right = Some(edge);
                            has_any = true;
                        }
                        "insideH" => {
                            out.borders.inside_h = Some(edge);
                            has_any = true;
                        }
                        "insideV" => {
                            out.borders.inside_v = Some(edge);
                            has_any = true;
                        }
                        _ => {}
                    }
                }
            }
            "w:tblCellMar" => {
                for mc in c.child_elements() {
                    if mc.attr("w:type").map(|t| t == "dxa").unwrap_or(true) {
                        if let Some(w) = mc.attr("w:w").and_then(|v| v.parse::<i32>().ok()) {
                            let tw = Twip(w.max(0));
                            match mc.local_name() {
                                "top" => {
                                    out.cell_margins.top = Some(tw);
                                    has_any = true;
                                }
                                "bottom" => {
                                    out.cell_margins.bottom = Some(tw);
                                    has_any = true;
                                }
                                "left" | "start" => {
                                    out.cell_margins.left = Some(tw);
                                    has_any = true;
                                }
                                "right" | "end" => {
                                    out.cell_margins.right = Some(tw);
                                    has_any = true;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            "w:tblInd" if c.attr("w:type").map(|t| t == "dxa").unwrap_or(true) => {
                if let Some(w) = c.attr("w:w").and_then(|v| v.parse::<i32>().ok()) {
                    out.indent_left = Some(Twip(w));
                    has_any = true;
                }
            }
            _ => {}
        }
    }
    has_any.then_some(out)
}

fn parse_style_def(el: &XmlElement) -> Option<StyleDef> {
    let style_id = el.attr("w:styleId")?.to_string();
    let kind = match el.attr("w:type") {
        Some("paragraph") => Some(StyleKind::Paragraph),
        Some("character") => Some(StyleKind::Character),
        Some("table") => Some(StyleKind::Table),
        Some("numbering") => Some(StyleKind::Numbering),
        _ => None,
    };
    let is_default = matches!(el.attr("w:default"), Some("1") | Some("true"));
    let mut based_on = None;
    let mut p_pr = ParagraphProps::default();
    let mut r_pr = RunProps::default();
    let mut table_conditionals = HashMap::new();

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:basedOn" => based_on = c.attr("w:val").map(str::to_string),
            "w:pPr" => p_pr = parse_p_pr(c),
            "w:rPr" => r_pr = parse_r_pr(c),
            "w:tblStylePr" => {
                if let Some(reg) = c.attr("w:type").and_then(parse_table_region) {
                    let cp = c.find_child("w:pPr").map(parse_p_pr).unwrap_or_default();
                    let cr = c.find_child("w:rPr").map(parse_r_pr).unwrap_or_default();
                    table_conditionals.insert(reg, (cp, cr));
                }
            }
            _ => {}
        }
    }

    Some(StyleDef {
        style_id,
        kind,
        based_on,
        is_default,
        p_pr,
        r_pr,
        table_conditionals,
    })
}

fn parse_table_region(s: &str) -> Option<TableConditionRegion> {
    match s {
        "wholeTable" => Some(TableConditionRegion::WholeTable),
        "band1Horz" => Some(TableConditionRegion::Band1Horz),
        "band2Horz" => Some(TableConditionRegion::Band2Horz),
        "band1Vert" => Some(TableConditionRegion::Band1Vert),
        "band2Vert" => Some(TableConditionRegion::Band2Vert),
        "firstCol" => Some(TableConditionRegion::FirstCol),
        "lastCol" => Some(TableConditionRegion::LastCol),
        "firstRow" => Some(TableConditionRegion::FirstRow),
        "lastRow" => Some(TableConditionRegion::LastRow),
        "nwCell" => Some(TableConditionRegion::NwCell),
        "neCell" => Some(TableConditionRegion::NeCell),
        "swCell" => Some(TableConditionRegion::SwCell),
        "seCell" => Some(TableConditionRegion::SeCell),
        _ => None,
    }
}

fn table_region_to_str(reg: TableConditionRegion) -> &'static str {
    match reg {
        TableConditionRegion::WholeTable => "wholeTable",
        TableConditionRegion::Band1Horz => "band1Horz",
        TableConditionRegion::Band2Horz => "band2Horz",
        TableConditionRegion::Band1Vert => "band1Vert",
        TableConditionRegion::Band2Vert => "band2Vert",
        TableConditionRegion::FirstCol => "firstCol",
        TableConditionRegion::LastCol => "lastCol",
        TableConditionRegion::FirstRow => "firstRow",
        TableConditionRegion::LastRow => "lastRow",
        TableConditionRegion::NwCell => "nwCell",
        TableConditionRegion::NeCell => "neCell",
        TableConditionRegion::SwCell => "swCell",
        TableConditionRegion::SeCell => "seCell",
    }
}

fn style_kind_to_str(kind: StyleKind) -> &'static str {
    match kind {
        StyleKind::Paragraph => "paragraph",
        StyleKind::Character => "character",
        StyleKind::Table => "table",
        StyleKind::Numbering => "numbering",
    }
}

fn build_doc_defaults_element(
    doc_default_r: &RunProps,
    doc_default_p: &ParagraphProps,
) -> Option<XmlElement> {
    let rpr = serialize_r_pr(doc_default_r);
    let ppr = serialize_p_pr(doc_default_p);
    if rpr.is_none() && ppr.is_none() {
        return None;
    }
    let mut dd = XmlElement::new("w:docDefaults");
    if let Some(r) = rpr {
        let mut rdef = XmlElement::new("w:rPrDefault");
        rdef.children.push(XmlNode::Element(r));
        dd.children.push(XmlNode::Element(rdef));
    }
    if let Some(p) = ppr {
        let mut pdef = XmlElement::new("w:pPrDefault");
        pdef.children.push(XmlNode::Element(p));
        dd.children.push(XmlNode::Element(pdef));
    }
    Some(dd)
}

fn serialize_style_border_edge(tag: &str, edge: &ModelBorderEdge) -> XmlElement {
    let mut el = XmlElement::new(tag);
    el.set_attr("w:val", &edge.val);
    if edge.sz_eighth_pt > 0 {
        el.set_attr("w:sz", edge.sz_eighth_pt.to_string());
    }
    el.set_attr("w:space", edge.space_pt.to_string());
    if let Some(hex) = &edge.color_hex {
        el.set_attr("w:color", hex);
    } else if edge.val != "none" && edge.val != "nil" {
        el.set_attr("w:color", "auto");
    }
    if let Some(tc) = &edge.theme_color {
        el.set_attr("w:themeColor", tc);
    }
    if let Some(tt) = edge.theme_tint {
        el.set_attr("w:themeTint", format!("{:02X}", tt));
    }
    if let Some(ts) = edge.theme_shade {
        el.set_attr("w:themeShade", format!("{:02X}", ts));
    }
    el
}

fn serialize_style_tbl_pr(tsp: &TableStyleProps) -> Option<XmlElement> {
    let mut tbl_pr = XmlElement::new("w:tblPr");
    if let Some(ind) = tsp.indent_left {
        let mut ind_el = XmlElement::new("w:tblInd");
        ind_el.set_attr("w:w", ind.0.to_string());
        ind_el.set_attr("w:type", "dxa");
        tbl_pr.children.push(XmlNode::Element(ind_el));
    }
    let mut borders_el = XmlElement::new("w:tblBorders");
    for (tag, edge_opt) in [
        ("w:top", &tsp.borders.top),
        ("w:left", &tsp.borders.left),
        ("w:bottom", &tsp.borders.bottom),
        ("w:right", &tsp.borders.right),
        ("w:insideH", &tsp.borders.inside_h),
        ("w:insideV", &tsp.borders.inside_v),
    ] {
        if let Some(edge) = edge_opt {
            borders_el
                .children
                .push(XmlNode::Element(serialize_style_border_edge(tag, edge)));
        }
    }
    if !borders_el.children.is_empty() {
        tbl_pr.children.push(XmlNode::Element(borders_el));
    }
    let mut mar_el = XmlElement::new("w:tblCellMar");
    for (tag, val_opt) in [
        ("w:top", tsp.cell_margins.top),
        ("w:left", tsp.cell_margins.left),
        ("w:bottom", tsp.cell_margins.bottom),
        ("w:right", tsp.cell_margins.right),
    ] {
        if let Some(tw) = val_opt {
            let mut m = XmlElement::new(tag);
            m.set_attr("w:w", tw.0.to_string());
            m.set_attr("w:type", "dxa");
            mar_el.children.push(XmlNode::Element(m));
        }
    }
    if !mar_el.children.is_empty() {
        tbl_pr.children.push(XmlNode::Element(mar_el));
    }
    (!tbl_pr.children.is_empty()).then_some(tbl_pr)
}

fn merge_style_def_into_element(
    base: Option<XmlElement>,
    sd: &StyleDef,
    tsp: Option<&TableStyleProps>,
) -> XmlElement {
    let mut el = base.unwrap_or_else(|| {
        let mut fresh = XmlElement::new("w:style");
        let mut name_el = XmlElement::new("w:name");
        name_el.set_attr("w:val", &sd.style_id);
        fresh.children.push(XmlNode::Element(name_el));
        fresh
    });

    if let Some(kind) = sd.kind {
        el.set_attr("w:type", style_kind_to_str(kind));
    }
    el.set_attr("w:styleId", &sd.style_id);
    if sd.is_default {
        el.set_attr("w:default", "1");
    } else {
        el.attrs.retain(|(k, _)| k != "w:default");
    }

    // Keep preserved metadata children (e.g. w:name, w:next, w:link, w:uiPriority, w:qFormat, w:rsid)
    // and replace structured children (w:basedOn, w:pPr, w:rPr, w:tblPr, w:tblStylePr).
    let mut preserved = Vec::new();
    let mut existing_tbl_pr = None;
    for node in el.children.drain(..) {
        match node {
            XmlNode::Element(child)
                if matches!(
                    child.qname.as_str(),
                    "w:basedOn" | "w:pPr" | "w:rPr" | "w:tblStylePr"
                ) => {}
            XmlNode::Element(child) if child.qname == "w:tblPr" => {
                existing_tbl_pr = Some(child);
            }
            other => preserved.push(other),
        }
    }
    el.children = preserved;

    if let Some(bo) = &sd.based_on {
        let mut bo_el = XmlElement::new("w:basedOn");
        bo_el.set_attr("w:val", bo);
        el.children.push(XmlNode::Element(bo_el));
    }
    if let Some(ppr) = serialize_p_pr(&sd.p_pr) {
        el.children.push(XmlNode::Element(ppr));
    }
    if let Some(rpr) = serialize_r_pr(&sd.r_pr) {
        el.children.push(XmlNode::Element(rpr));
    }
    if let Some(t) = tsp.and_then(serialize_style_tbl_pr).or(existing_tbl_pr) {
        el.children.push(XmlNode::Element(t));
    }

    if !sd.table_conditionals.is_empty() {
        let ordered_regions = [
            TableConditionRegion::WholeTable,
            TableConditionRegion::FirstRow,
            TableConditionRegion::LastRow,
            TableConditionRegion::FirstCol,
            TableConditionRegion::LastCol,
            TableConditionRegion::Band1Vert,
            TableConditionRegion::Band2Vert,
            TableConditionRegion::Band1Horz,
            TableConditionRegion::Band2Horz,
            TableConditionRegion::NeCell,
            TableConditionRegion::NwCell,
            TableConditionRegion::SeCell,
            TableConditionRegion::SwCell,
        ];
        for reg in ordered_regions {
            if let Some((cp, cr)) = sd.table_conditionals.get(&reg) {
                let mut cond_el = XmlElement::new("w:tblStylePr");
                cond_el.set_attr("w:type", table_region_to_str(reg));
                if let Some(ppr) = serialize_p_pr(cp) {
                    cond_el.children.push(XmlNode::Element(ppr));
                }
                if let Some(rpr) = serialize_r_pr(cr) {
                    cond_el.children.push(XmlNode::Element(rpr));
                }
                el.children.push(XmlNode::Element(cond_el));
            }
        }
    }
    el
}

fn finalize_resolved_paragraph(acc: ParagraphProps) -> ResolvedParagraphStyle {
    ResolvedParagraphStyle {
        keep_next: acc.keep_next.unwrap_or(false),
        keep_lines: acc.keep_lines.unwrap_or(false),
        page_break_before: acc.page_break_before.unwrap_or(false),
        widow_control: acc.widow_control.unwrap_or(true),
        word_wrap: acc.word_wrap.unwrap_or(true),
        snap_to_grid: acc.snap_to_grid.unwrap_or(true),
        contextual_spacing: acc.contextual_spacing.unwrap_or(false),
        space_before: acc.space_before.unwrap_or(Twip::ZERO),
        space_after: acc.space_after.unwrap_or(Twip::ZERO),
        line_rule: acc.line_rule.unwrap_or(LineRule::Auto),
        line_auto: acc.line_spacing_auto.unwrap_or(Line240(240)),
        line_twip: acc.line_spacing_twip.unwrap_or(Twip(240)),
        indent_left: acc.indent_left.unwrap_or(Twip::ZERO),
        indent_right: acc.indent_right.unwrap_or(Twip::ZERO),
        indent_first_line: acc.indent_first_line.unwrap_or(Twip::ZERO),
        indent_hanging: acc.indent_hanging.unwrap_or(Twip::ZERO),
        justification: acc.justification.unwrap_or(Justification::Start),
        borders: acc.borders,
        shading_fill_hex: acc.shading_fill_hex,
        tabs: acc.tabs,
        frame_pr: acc.frame_pr,
        suppress_line_numbers: acc.suppress_line_numbers.unwrap_or(false),
        suppress_auto_hyphens: acc.suppress_auto_hyphens.unwrap_or(false),
        bidi: acc.bidi.unwrap_or(false),
        kinsoku: acc.kinsoku.unwrap_or(true),
        overflow_punct: acc.overflow_punct.unwrap_or(true),
        top_line_punct: acc.top_line_punct.unwrap_or(false),
        auto_space_de: acc.auto_space_de.unwrap_or(true),
        auto_space_dn: acc.auto_space_dn.unwrap_or(true),
    }
}

pub(crate) fn merge_p_pr(dst: &mut ParagraphProps, src: &ParagraphProps) {
    merge_p_pr_flow_and_spacing(dst, src);
    merge_p_pr_borders_and_tabs(dst, src);
    merge_p_pr_typography(dst, src);
}

fn copy_if_some<T: Clone>(dst: &mut Option<T>, src: &Option<T>) {
    if src.is_some() {
        *dst = src.clone();
    }
}

fn merge_p_pr_flow_and_spacing(dst: &mut ParagraphProps, src: &ParagraphProps) {
    copy_if_some(&mut dst.keep_next, &src.keep_next);
    copy_if_some(&mut dst.keep_lines, &src.keep_lines);
    copy_if_some(&mut dst.page_break_before, &src.page_break_before);
    copy_if_some(&mut dst.widow_control, &src.widow_control);
    copy_if_some(&mut dst.word_wrap, &src.word_wrap);
    copy_if_some(&mut dst.snap_to_grid, &src.snap_to_grid);
    copy_if_some(&mut dst.contextual_spacing, &src.contextual_spacing);
    copy_if_some(&mut dst.space_before, &src.space_before);
    copy_if_some(&mut dst.space_after, &src.space_after);
    copy_if_some(&mut dst.line_rule, &src.line_rule);
    copy_if_some(&mut dst.line_spacing_auto, &src.line_spacing_auto);
    copy_if_some(&mut dst.line_spacing_twip, &src.line_spacing_twip);
    copy_if_some(&mut dst.indent_left, &src.indent_left);
    copy_if_some(&mut dst.indent_right, &src.indent_right);
    copy_if_some(&mut dst.indent_first_line, &src.indent_first_line);
    copy_if_some(&mut dst.indent_hanging, &src.indent_hanging);
    copy_if_some(&mut dst.justification, &src.justification);
}

fn merge_p_pr_borders_and_tabs(dst: &mut ParagraphProps, src: &ParagraphProps) {
    if let Some(sb) = &src.borders {
        let mut db = dst.borders.take().unwrap_or_default();
        copy_if_some(&mut db.top, &sb.top);
        copy_if_some(&mut db.bottom, &sb.bottom);
        copy_if_some(&mut db.left, &sb.left);
        copy_if_some(&mut db.right, &sb.right);
        copy_if_some(&mut db.between, &sb.between);
        copy_if_some(&mut db.bar, &sb.bar);
        dst.borders = Some(db);
    }
    copy_if_some(&mut dst.shading_fill_hex, &src.shading_fill_hex);
    if !src.tabs.is_empty() {
        for st in &src.tabs {
            dst.tabs.retain(|t| t.pos != st.pos);
            if st.kind != TabStopKind::Clear {
                dst.tabs.push(st.clone());
            }
        }
        dst.tabs.sort_by_key(|t| t.pos.0);
    }
}

fn merge_p_pr_typography(dst: &mut ParagraphProps, src: &ParagraphProps) {
    copy_if_some(&mut dst.frame_pr, &src.frame_pr);
    copy_if_some(&mut dst.suppress_line_numbers, &src.suppress_line_numbers);
    copy_if_some(&mut dst.suppress_auto_hyphens, &src.suppress_auto_hyphens);
    copy_if_some(&mut dst.bidi, &src.bidi);
    copy_if_some(&mut dst.kinsoku, &src.kinsoku);
    copy_if_some(&mut dst.overflow_punct, &src.overflow_punct);
    copy_if_some(&mut dst.top_line_punct, &src.top_line_punct);
    copy_if_some(&mut dst.auto_space_de, &src.auto_space_de);
    copy_if_some(&mut dst.auto_space_dn, &src.auto_space_dn);
}

pub(crate) fn merge_r_pr_plain(dst: &mut RunProps, src: &RunProps) {
    dst.toggles = dst.toggles.override_with(sync_legacy_toggles(src));
    if let Some(sf) = &src.fonts {
        merge_font_slots(dst.fonts.get_or_insert_with(FontSlots::default), sf);
    }
    copy_if_some(&mut dst.size_hps, &src.size_hps);
    copy_if_some(&mut dst.size_cs_hps, &src.size_cs_hps);
    if src.color_hex.is_some() || src.theme_color.is_some() {
        dst.color_hex = src.color_hex.clone();
        dst.theme_color = src.theme_color.clone();
        dst.theme_tint = src.theme_tint;
        dst.theme_shade = src.theme_shade;
    }
    copy_if_some(&mut dst.underline, &src.underline);
    copy_if_some(&mut dst.vert_align, &src.vert_align);
    copy_if_some(&mut dst.highlight, &src.highlight);
    copy_if_some(&mut dst.shading_fill_hex, &src.shading_fill_hex);
    copy_if_some(&mut dst.char_spacing_twip, &src.char_spacing_twip);
    copy_if_some(&mut dst.char_scale_pct, &src.char_scale_pct);
}

fn merge_font_slots(df: &mut FontSlots, sf: &FontSlots) {
    if sf.ascii.is_some() || sf.ascii_theme.is_some() {
        df.ascii = sf.ascii.clone();
        df.ascii_theme = sf.ascii_theme.clone();
    }
    if sf.h_ansi.is_some() || sf.h_ansi_theme.is_some() {
        df.h_ansi = sf.h_ansi.clone();
        df.h_ansi_theme = sf.h_ansi_theme.clone();
    }
    if sf.east_asia.is_some() || sf.east_asia_theme.is_some() {
        df.east_asia = sf.east_asia.clone();
        df.east_asia_theme = sf.east_asia_theme.clone();
    }
    if sf.cs.is_some() || sf.cs_theme.is_some() {
        df.cs = sf.cs.clone();
        df.cs_theme = sf.cs_theme.clone();
    }
    copy_if_some(&mut df.hint, &sf.hint);
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_model::UnderlineSpec;

    #[test]
    fn toggle_property_xor_across_style_levels_and_direct_override() {
        let styles_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="HeadingBold">
    <w:rPr><w:b/></w:rPr>
  </w:style>
  <w:style w:type="character" w:styleId="EmphasisToggle">
    <w:rPr><w:b/></w:rPr>
  </w:style>
</w:styles>"#
            .as_bytes();
        let sheet = StyleSheet::parse_styles_xml(styles_xml, &XmlLimits::default()).unwrap();

        let p = ParagraphProps {
            style_id: Some("HeadingBold".to_string()),
            ..ParagraphProps::default()
        };
        let r_toggled_off = RunProps {
            style_id: Some("EmphasisToggle".to_string()),
            ..RunProps::default()
        };
        assert!(!sheet.resolve_run(&p, &r_toggled_off, None).bold);

        let r_direct_on = RunProps {
            style_id: Some("EmphasisToggle".to_string()),
            bold: Some(true),
            ..RunProps::default()
        };
        assert!(sheet.resolve_run(&p, &r_direct_on, None).bold);
    }

    #[test]
    fn resolves_tc_border_conflicts_and_theme_hsl_tint() {
        let tbl_border = BorderSpec {
            is_explicit_cell: false,
            style_rank: 5,
            size_eighth_pt: EighthPt(24),
            color_rgb: [0, 0, 0],
        };
        let cell_border = BorderSpec {
            is_explicit_cell: true,
            style_rank: 3,
            size_eighth_pt: EighthPt(4),
            color_rgb: [120, 120, 120],
        };
        assert_eq!(
            resolve_tc_border_conflict(&tbl_border, &cell_border),
            &cell_border
        );

        let tinted = apply_hsl_tint_shade([0x44, 0x72, 0xC4], Some(0x80), None);
        assert!(tinted[0] > 0x44 && tinted[1] > 0x72 && tinted[2] > 0xC4);
    }

    #[test]
    fn parses_theme1_xml_colors_and_fonts_and_cascades_new_run_para_props() {
        let theme_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="CustomOffice">
  <a:themeElements>
    <a:clrScheme name="Custom">
      <a:dk1><a:sysClr val="windowText" lastClr="112233"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FDFDFD"/></a:lt1>
      <a:accent1><a:srgbClr val="AA3355"/></a:accent1>
      <a:hlink><a:srgbClr val="0055AA"/></a:hlink>
    </a:clrScheme>
    <a:fontScheme name="CustomFonts">
      <a:majorFont>
        <a:latin typeface="Carlito"/>
        <a:ea typeface="Noto Sans KR"/>
      </a:majorFont>
      <a:minorFont>
        <a:latin typeface="Carlito"/>
        <a:font script="Hang" typeface="Noto Sans KR"/>
      </a:minorFont>
    </a:fontScheme>
  </a:themeElements>
</a:theme>"#;
        let mut sheet = StyleSheet::default();
        sheet
            .apply_theme_xml(theme_xml, &XmlLimits::default())
            .unwrap();
        assert_eq!(sheet.theme_fonts.major_latin, "Carlito");
        assert_eq!(sheet.theme_fonts.major_east_asia, "Noto Sans KR");
        assert_eq!(sheet.theme_fonts.minor_east_asia, "Noto Sans KR");

        let r = RunProps {
            theme_color: Some("accent1".to_string()),
            underline: Some(UnderlineSpec {
                val: "double".to_string(),
                color_hex: None,
                theme_color: Some("hlink".to_string()),
                theme_tint: None,
                theme_shade: None,
            }),
            vert_align: Some(VertAlignRun::Superscript),
            highlight: Some("yellow".to_string()),
            char_spacing_twip: Some(Twip(40)),
            char_scale_pct: Some(150),
            ..RunProps::default()
        };
        let res = sheet.resolve_run(&ParagraphProps::default(), &r, None);
        assert_eq!(res.color_hex, "AA3355");
        assert_eq!(res.underline_style.as_deref(), Some("double"));
        assert_eq!(res.underline_color_hex.as_deref(), Some("0055AA"));
        assert_eq!(res.vert_align, VertAlignRun::Superscript);
        assert_eq!(res.highlight_hex.as_deref(), Some("FFFF00"));
        assert_eq!(res.char_spacing_twip, Twip(40));
        assert_eq!(res.char_scale_pct, 150);
    }

    #[test]
    fn resolves_table_grid_builtin_and_inherited_tbl_borders() {
        // Case 1: TableGrid referenced directly when styles.xml has no TableGrid definition
        let empty_sheet = StyleSheet::default();
        let grid = empty_sheet.resolve_table_style_props(Some("TableGrid"));
        assert_eq!(
            grid.borders
                .top
                .as_ref()
                .map(|b| (b.val.as_str(), b.sz_eighth_pt)),
            Some(("single", 4))
        );
        assert_eq!(
            grid.borders
                .inside_h
                .as_ref()
                .map(|b| (b.val.as_str(), b.sz_eighth_pt)),
            Some(("single", 4))
        );
        assert_eq!(
            grid.borders
                .inside_v
                .as_ref()
                .map(|b| (b.val.as_str(), b.sz_eighth_pt)),
            Some(("single", 4))
        );
        assert_eq!(grid.cell_margins.top, Some(Twip::ZERO));
        assert_eq!(grid.cell_margins.left, Some(Twip(108)));

        // Case 2: Parsed from styles.xml and inherited via basedOn
        let styles_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="table" w:styleId="TableGrid">
    <w:tblPr>
      <w:tblInd w:w="0" w:type="dxa"/>
      <w:tblBorders>
        <w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/>
        <w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/>
        <w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/>
        <w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/>
        <w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/>
        <w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/>
      </w:tblBorders>
      <w:tblCellMar>
        <w:top w:w="0" w:type="dxa"/>
        <w:left w:w="108" w:type="dxa"/>
        <w:bottom w:w="0" w:type="dxa"/>
        <w:right w:w="108" w:type="dxa"/>
      </w:tblCellMar>
    </w:tblPr>
  </w:style>
  <w:style w:type="table" w:styleId="DerivedGrid">
    <w:basedOn w:val="TableGrid"/>
    <w:tblPr>
      <w:tblBorders>
        <w:top w:val="double" w:sz="8" w:space="0" w:color="1F4E79"/>
      </w:tblBorders>
    </w:tblPr>
  </w:style>
</w:styles>"#;
        let sheet = StyleSheet::parse_styles_xml(styles_xml, &XmlLimits::default()).unwrap();
        let derived = sheet.resolve_table_style_props(Some("DerivedGrid"));
        assert_eq!(
            derived.borders.top.as_ref().map(|b| (
                b.val.as_str(),
                b.sz_eighth_pt,
                b.color_hex.as_deref()
            )),
            Some(("double", 8, Some("1F4E79")))
        );
        assert_eq!(
            derived
                .borders
                .inside_v
                .as_ref()
                .map(|b| (b.val.as_str(), b.sz_eighth_pt)),
            Some(("single", 4))
        );
        assert_eq!(derived.indent_left, Some(Twip::ZERO));
    }

    #[test]
    fn resolve_paragraph_num_pr_inherits_from_style_chain_and_honors_direct_override() {
        let styles_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="ListBase">
    <w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="6"/></w:numPr></w:pPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="ListChild">
    <w:basedOn w:val="ListBase"/>
  </w:style>
</w:styles>"#;
        let sheet = StyleSheet::parse_styles_xml(styles_xml, &XmlLimits::default()).unwrap();
        let inherited = ParagraphProps {
            style_id: Some("ListChild".to_string()),
            ..ParagraphProps::default()
        };
        assert_eq!(
            sheet.resolve_paragraph_num_pr(&inherited),
            (Some(6), Some(1))
        );

        let overridden = ParagraphProps {
            style_id: Some("ListChild".to_string()),
            num_id: Some(9),
            num_ilvl: Some(0),
            ..ParagraphProps::default()
        };
        assert_eq!(
            sheet.resolve_paragraph_num_pr(&overridden),
            (Some(9), Some(0))
        );
    }
}
