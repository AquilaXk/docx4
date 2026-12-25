// SPDX-License-Identifier: MIT OR Apache-2.0
//! ISO 32000-1 Section 14.7 and ISO 14289-1 (PDF/UA-1) Logical Structure (`/StructTreeRoot`) compiler.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use docx4_layout::{DrawCmd, PageDisplayList};

use crate::metadata::{encode_utf16be_bom_hex, escape_pdf_literal};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PdfRole {
    Document,
    Part,
    Art,
    Sect,
    Div,
    BlockQuote,
    Caption,
    TOC,
    TOCI,
    Index,
    NonStruct,
    Private,
    P,
    H,
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
    L,
    LI,
    Lbl,
    LBody,
    Table,
    TR,
    TH,
    TD,
    THead,
    TBody,
    TFoot,
    Span,
    Quote,
    Note,
    Reference,
    BibEntry,
    Code,
    Link,
    Annot,
    Ruby,
    RB,
    RT,
    RP,
    Warichu,
    Figure,
    Formula,
    Form,
}

impl PdfRole {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Document => "/Document",
            Self::Part => "/Part",
            Self::Art => "/Art",
            Self::Sect => "/Sect",
            Self::Div => "/Div",
            Self::BlockQuote => "/BlockQuote",
            Self::Caption => "/Caption",
            Self::TOC => "/TOC",
            Self::TOCI => "/TOCI",
            Self::Index => "/Index",
            Self::NonStruct => "/NonStruct",
            Self::Private => "/Private",
            Self::P => "/P",
            Self::H => "/H",
            Self::H1 => "/H1",
            Self::H2 => "/H2",
            Self::H3 => "/H3",
            Self::H4 => "/H4",
            Self::H5 => "/H5",
            Self::H6 => "/H6",
            Self::L => "/L",
            Self::LI => "/LI",
            Self::Lbl => "/Lbl",
            Self::LBody => "/LBody",
            Self::Table => "/Table",
            Self::TR => "/TR",
            Self::TH => "/TH",
            Self::TD => "/TD",
            Self::THead => "/THead",
            Self::TBody => "/TBody",
            Self::TFoot => "/TFoot",
            Self::Span => "/Span",
            Self::Quote => "/Quote",
            Self::Note => "/Note",
            Self::Reference => "/Reference",
            Self::BibEntry => "/BibEntry",
            Self::Code => "/Code",
            Self::Link => "/Link",
            Self::Annot => "/Annot",
            Self::Ruby => "/Ruby",
            Self::RB => "/RB",
            Self::RT => "/RT",
            Self::RP => "/RP",
            Self::Warichu => "/Warichu",
            Self::Figure => "/Figure",
            Self::Formula => "/Formula",
            Self::Form => "/Form",
        }
    }

    pub fn from_word_style_id(style_id: &str) -> Self {
        let lower: String = style_id
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
            .flat_map(|c| c.to_lowercase())
            .collect();
        match lower.as_str() {
            "title" | "heading1" | "h1" => Self::H1,
            "subtitle" | "heading2" | "h2" => Self::H2,
            "heading3" | "h3" => Self::H3,
            "heading4" | "h4" => Self::H4,
            "heading5" | "h5" => Self::H5,
            "heading6" | "heading7" | "heading8" | "heading9" | "h6" => Self::H6,
            "caption" | "tablecaption" | "figurecaption" => Self::Caption,
            "quote" | "intensequote" | "blockquote" => Self::BlockQuote,
            "listparagraph" | "listbullet" | "listnumber" => Self::LI,
            "tocheading" => Self::H1,
            s if s.starts_with("toc") => Self::TOCI,
            s if s.starts_with("index") => Self::Index,
            "footnotetext" | "endnotetext" => Self::Note,
            "bibliography" => Self::BibEntry,
            "htmlcode" | "code" | "macrotext" => Self::Code,
            _ => Self::P,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfTableScope {
    Row,
    Column,
    Both,
}

impl PdfTableScope {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Row => "/Row",
            Self::Column => "/Column",
            Self::Both => "/Both",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfTableCellAttr {
    pub col_span: u32,
    pub row_span: u32,
    pub scope: Option<PdfTableScope>,
    pub headers: Vec<String>,
}

impl Default for PdfTableCellAttr {
    fn default() -> Self {
        Self {
            col_span: 1,
            row_span: 1,
            scope: None,
            headers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfArtifactKind {
    Header,
    Footer,
    Watermark,
    PageNumber,
    Background,
    LayoutBorder,
}

impl PdfArtifactKind {
    pub fn format_bdc_header(self) -> &'static str {
        match self {
            Self::Header => "/Artifact << /Type /Pagination /Subtype /Header >> BDC",
            Self::Footer => "/Artifact << /Type /Pagination /Subtype /Footer >> BDC",
            Self::Watermark => "/Artifact << /Type /Pagination /Subtype /Watermark >> BDC",
            Self::PageNumber => "/Artifact << /Type /Pagination >> BDC",
            Self::Background => "/Artifact << /Type /Background >> BDC",
            Self::LayoutBorder => "/Artifact << /Type /Layout >> BDC",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfMcidRef {
    pub page_index: usize,
    pub mcid: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfStructNode {
    pub role: PdfRole,
    pub custom_type_alias: Option<String>,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub alt_text: Option<String>,
    pub actual_text: Option<String>,
    pub bbox_pt: Option<[f64; 4]>,
    pub table_attr: Option<PdfTableCellAttr>,
    pub mcids: Vec<PdfMcidRef>,
    pub children: Vec<PdfStructNode>,
}

impl PdfStructNode {
    pub fn new(role: PdfRole) -> Self {
        Self {
            role,
            custom_type_alias: None,
            title: None,
            lang: None,
            alt_text: None,
            actual_text: None,
            bbox_pt: None,
            table_attr: None,
            mcids: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn with_mcid(mut self, page_index: usize, mcid: u32) -> Self {
        self.mcids.push(PdfMcidRef { page_index, mcid });
        self
    }

    pub fn with_alt(mut self, alt: impl Into<String>) -> Self {
        self.alt_text = Some(alt.into());
        self
    }

    pub fn total_elem_count(&self) -> usize {
        1 + self
            .children
            .iter()
            .map(|c| c.total_elem_count())
            .sum::<usize>()
    }
}

#[derive(Debug, Clone)]
pub struct CompiledStructTree {
    pub struct_tree_root_id: u32,
    pub objects: Vec<(u32, Vec<u8>)>,
    pub page_struct_parents: BTreeMap<usize, u32>,
}

pub fn compile_struct_tree_objects(
    roots: &[PdfStructNode],
    first_free_obj_id: u32,
    page_obj_ids: &[u32],
) -> Option<CompiledStructTree> {
    if roots.is_empty() || page_obj_ids.is_empty() {
        return None;
    }

    let struct_root_id = first_free_obj_id;
    let parent_tree_id = first_free_obj_id + 1;
    let mut next_id = first_free_obj_id + 2;

    let mut objects: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut role_map: BTreeMap<String, PdfRole> = BTreeMap::new();
    let mut per_page_mcids: BTreeMap<usize, BTreeMap<u32, u32>> = BTreeMap::new();

    let mut top_ids = Vec::with_capacity(roots.len());
    for _ in roots {
        top_ids.push(next_id);
        next_id += 1;
    }

    for (r_node, &r_id) in roots.iter().zip(top_ids.iter()) {
        emit_struct_node(
            r_node,
            r_id,
            struct_root_id,
            &mut next_id,
            page_obj_ids,
            &mut role_map,
            &mut per_page_mcids,
            &mut objects,
        );
    }

    let mut nums = String::from("[");
    let mut page_struct_parents = BTreeMap::new();
    let mut max_parent_key: u32 = 0;

    for (parent_key, (&page_idx, mcid_map)) in per_page_mcids.iter().enumerate() {
        let pkey = parent_key as u32;
        page_struct_parents.insert(page_idx, pkey);
        max_parent_key = max_parent_key.max(pkey + 1);
        let max_mcid = mcid_map.keys().copied().max().unwrap_or(0);
        let _ = write!(nums, "{} [", pkey);
        for m in 0..=max_mcid {
            if m > 0 {
                nums.push(' ');
            }
            if let Some(&elem_obj_id) = mcid_map.get(&m) {
                let _ = write!(nums, "{} 0 R", elem_obj_id);
            } else {
                nums.push_str("null");
            }
        }
        nums.push_str("] ");
    }
    if nums.ends_with(' ') {
        nums.pop();
    }
    nums.push(']');

    let parent_tree_dict = format!("<< /Nums {} >>", nums);
    objects.push((parent_tree_id, parent_tree_dict.into_bytes()));

    let mut role_map_clause = String::new();
    if !role_map.is_empty() {
        role_map_clause.push_str(" /RoleMap <<");
        for (alias, std_role) in &role_map {
            let clean_alias: String = alias
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !clean_alias.is_empty() {
                let _ = write!(role_map_clause, " /{} {}", clean_alias, std_role.pdf_name());
            }
        }
        role_map_clause.push_str(" >>");
    }

    let kids_str = if top_ids.len() == 1 {
        format!("{} 0 R", top_ids[0])
    } else {
        let mut s = String::from("[");
        for (i, id) in top_ids.iter().enumerate() {
            if i > 0 {
                s.push(' ');
            }
            let _ = write!(s, "{} 0 R", id);
        }
        s.push(']');
        s
    };

    let root_dict = format!(
        "<< /Type /StructTreeRoot /K {} /ParentTree {} 0 R /ParentTreeNextKey {}{} >>",
        kids_str, parent_tree_id, max_parent_key, role_map_clause
    );
    objects.insert(0, (struct_root_id, root_dict.into_bytes()));

    Some(CompiledStructTree {
        struct_tree_root_id: struct_root_id,
        objects,
        page_struct_parents,
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_struct_node(
    node: &PdfStructNode,
    my_id: u32,
    parent_id: u32,
    next_id: &mut u32,
    page_obj_ids: &[u32],
    role_map: &mut BTreeMap<String, PdfRole>,
    per_page_mcids: &mut BTreeMap<usize, BTreeMap<u32, u32>>,
    objects: &mut Vec<(u32, Vec<u8>)>,
) {
    let mut child_ids = Vec::with_capacity(node.children.len());
    for _ in &node.children {
        child_ids.push(*next_id);
        *next_id += 1;
    }

    let s_name = if let Some(alias) = &node.custom_type_alias {
        let clean: String = alias
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !clean.is_empty() {
            role_map.insert(clean.clone(), node.role);
            format!("/{}", clean)
        } else {
            node.role.pdf_name().to_string()
        }
    } else {
        node.role.pdf_name().to_string()
    };

    let mut dict = String::with_capacity(256);
    let _ = write!(
        dict,
        "<< /Type /StructElem /S {} /P {} 0 R",
        s_name, parent_id
    );

    if let Some(t) = &node.title {
        let _ = write!(dict, " /T <{}>", encode_utf16be_bom_hex(t));
    }
    if let Some(l) = &node.lang {
        let _ = write!(dict, " /Lang ({})", escape_pdf_literal(l));
    }
    if let Some(alt) = &node.alt_text {
        let _ = write!(dict, " /Alt <{}>", encode_utf16be_bom_hex(alt));
    }
    if let Some(act) = &node.actual_text {
        let _ = write!(dict, " /ActualText <{}>", encode_utf16be_bom_hex(act));
    }

    let mut attrs: Vec<String> = Vec::new();
    if let Some([x0, y0, x1, y1]) = node.bbox_pt {
        attrs.push(format!(
            "<< /O /Layout /BBox [{:.3} {:.3} {:.3} {:.3}] >>",
            x0, y0, x1, y1
        ));
    }
    if let Some(ta) = &node.table_attr {
        let mut t_attr = String::from("<< /O /Table");
        if ta.col_span > 1 {
            let _ = write!(t_attr, " /ColSpan {}", ta.col_span);
        }
        if ta.row_span > 1 {
            let _ = write!(t_attr, " /RowSpan {}", ta.row_span);
        }
        if let Some(sc) = ta.scope {
            let _ = write!(t_attr, " /Scope {}", sc.pdf_name());
        }
        if !ta.headers.is_empty() {
            t_attr.push_str(" /Headers [");
            for (hi, h_id) in ta.headers.iter().enumerate() {
                if hi > 0 {
                    t_attr.push(' ');
                }
                let _ = write!(t_attr, "({})", escape_pdf_literal(h_id));
            }
            t_attr.push(']');
        }
        t_attr.push_str(" >>");
        attrs.push(t_attr);
    }
    if attrs.len() == 1 {
        let _ = write!(dict, " /A {}", attrs[0]);
    } else if attrs.len() > 1 {
        let _ = write!(dict, " /A [{}]", attrs.join(" "));
    }

    let mut k_items: Vec<String> = Vec::new();
    for mref in &node.mcids {
        let p_idx = mref.page_index.min(page_obj_ids.len() - 1);
        let pid = page_obj_ids[p_idx];
        per_page_mcids
            .entry(p_idx)
            .or_default()
            .insert(mref.mcid, my_id);
        k_items.push(format!(
            "<< /Type /MCR /Pg {} 0 R /MCID {} >>",
            pid, mref.mcid
        ));
    }
    for &cid in &child_ids {
        k_items.push(format!("{} 0 R", cid));
    }

    if k_items.len() == 1 {
        let _ = write!(dict, " /K {}", k_items[0]);
    } else if k_items.len() > 1 {
        let _ = write!(dict, " /K [{}]", k_items.join(" "));
    }
    dict.push_str(" >>");

    objects.push((my_id, dict.into_bytes()));

    for (ch_node, &ch_id) in node.children.iter().zip(child_ids.iter()) {
        emit_struct_node(
            ch_node,
            ch_id,
            my_id,
            next_id,
            page_obj_ids,
            role_map,
            per_page_mcids,
            objects,
        );
    }
}

#[derive(Debug, Clone)]
pub enum PageCmdTagBinding {
    Artifact(PdfArtifactKind),
    Tagged { role: PdfRole, mcid: u32 },
    None,
}

pub fn auto_tag_pages_from_display_lists(
    pages: &[&PageDisplayList],
) -> (Vec<PdfStructNode>, Vec<Vec<PageCmdTagBinding>>) {
    let mut doc_node = PdfStructNode::new(PdfRole::Document);
    let mut all_bindings: Vec<Vec<PageCmdTagBinding>> = Vec::with_capacity(pages.len());

    for (p_idx, page) in pages.iter().enumerate() {
        let mut sect = PdfStructNode::new(PdfRole::Sect);
        let mut bindings = Vec::with_capacity(page.commands.len());
        let mut next_mcid: u32 = 0;
        let top_band = 1080i32;
        let bot_band = page.height_twip.0.saturating_sub(1080);

        for cmd in &page.commands {
            match cmd {
                DrawCmd::DrawGlyphCluster {
                    size_hps,
                    bold,
                    baseline_y,
                    text,
                    ..
                } => {
                    if text.is_empty() {
                        bindings.push(PageCmdTagBinding::None);
                    } else if baseline_y.0 < top_band {
                        bindings.push(PageCmdTagBinding::Artifact(PdfArtifactKind::Header));
                    } else if baseline_y.0 > bot_band {
                        bindings.push(PageCmdTagBinding::Artifact(PdfArtifactKind::Footer));
                    } else {
                        let role = if size_hps.0 >= 32 {
                            PdfRole::H1
                        } else if size_hps.0 >= 26 && *bold {
                            PdfRole::H2
                        } else if size_hps.0 >= 23 && *bold {
                            PdfRole::H3
                        } else {
                            PdfRole::P
                        };
                        let mcid = next_mcid;
                        next_mcid += 1;
                        let mut elem = PdfStructNode::new(role).with_mcid(p_idx, mcid);
                        elem.actual_text = Some(text.clone());
                        sect.children.push(elem);
                        bindings.push(PageCmdTagBinding::Tagged { role, mcid });
                    }
                }
                DrawCmd::DrawImage { x, y, w, h, image } => {
                    let mcid = next_mcid;
                    next_mcid += 1;
                    let page_h = page.height_twip.0;
                    let bx0 = (x.0 as f64) * 0.05;
                    let by0 = ((page_h - (y.0 + h.0)) as f64) * 0.05;
                    let bx1 = ((x.0 + w.0) as f64) * 0.05;
                    let by1 = ((page_h - y.0) as f64) * 0.05;
                    let mut fig = PdfStructNode::new(PdfRole::Figure)
                        .with_mcid(p_idx, mcid)
                        .with_alt(format!(
                            "Embedded figure ({}x{} px)",
                            image.width, image.height
                        ));
                    fig.bbox_pt = Some([bx0, by0, bx1, by1]);
                    sect.children.push(fig);
                    bindings.push(PageCmdTagBinding::Tagged {
                        role: PdfRole::Figure,
                        mcid,
                    });
                }
                DrawCmd::StrokeRect { .. } | DrawCmd::DrawLine { .. } => {
                    bindings.push(PageCmdTagBinding::Artifact(PdfArtifactKind::LayoutBorder));
                }
                _ => {
                    bindings.push(PageCmdTagBinding::None);
                }
            }
        }
        doc_node.children.push(sect);
        all_bindings.push(bindings);
    }

    (vec![doc_node], all_bindings)
}
