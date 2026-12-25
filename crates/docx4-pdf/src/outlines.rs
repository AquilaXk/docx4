// SPDX-License-Identifier: MIT OR Apache-2.0
//! Hierarchical PDF `/Outlines` bookmark tree compiler and `PageDisplayList` heading extractor.

use std::fmt::Write as _;

use docx4_layout::{DrawCmd, PageDisplayList};
use docx4_units::Twip;

use crate::metadata::encode_utf16be_bom_hex;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PdfDestination {
    Xyz {
        page_index: usize,
        left_pt: Option<f64>,
        top_pt: Option<f64>,
        zoom: Option<f64>,
    },
    Fit {
        page_index: usize,
    },
    FitH {
        page_index: usize,
        top_pt: Option<f64>,
    },
    FitV {
        page_index: usize,
        left_pt: Option<f64>,
    },
    FitR {
        page_index: usize,
        left_pt: f64,
        bottom_pt: f64,
        right_pt: f64,
        top_pt: f64,
    },
    FitB {
        page_index: usize,
    },
}

impl PdfDestination {
    pub fn page_index(&self) -> usize {
        match *self {
            Self::Xyz { page_index, .. }
            | Self::Fit { page_index }
            | Self::FitH { page_index, .. }
            | Self::FitV { page_index, .. }
            | Self::FitR { page_index, .. }
            | Self::FitB { page_index } => page_index,
        }
    }

    pub(crate) fn format_pdf_array(&self, page_obj_ids: &[u32]) -> String {
        if page_obj_ids.is_empty() {
            return String::from("[null /Fit]");
        }
        let pid = page_obj_ids[self.page_index().min(page_obj_ids.len() - 1)];
        let opt_f = |v: Option<f64>| match v {
            Some(x) => format!("{:.3}", x),
            None => String::from("null"),
        };
        match *self {
            Self::Xyz {
                left_pt,
                top_pt,
                zoom,
                ..
            } => format!(
                "[{} 0 R /XYZ {} {} {}]",
                pid,
                opt_f(left_pt),
                opt_f(top_pt),
                opt_f(zoom)
            ),
            Self::Fit { .. } => format!("[{} 0 R /Fit]", pid),
            Self::FitH { top_pt, .. } => format!("[{} 0 R /FitH {}]", pid, opt_f(top_pt)),
            Self::FitV { left_pt, .. } => format!("[{} 0 R /FitV {}]", pid, opt_f(left_pt)),
            Self::FitR {
                left_pt,
                bottom_pt,
                right_pt,
                top_pt,
                ..
            } => format!(
                "[{} 0 R /FitR {:.3} {:.3} {:.3} {:.3}]",
                pid, left_pt, bottom_pt, right_pt, top_pt
            ),
            Self::FitB { .. } => format!("[{} 0 R /FitB]", pid),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfOutlineItem {
    pub title: String,
    pub dest: PdfDestination,
    pub open: bool,
    pub bold: bool,
    pub italic: bool,
    pub color_rgb: Option<[f32; 3]>,
    pub children: Vec<PdfOutlineItem>,
}

impl PdfOutlineItem {
    pub fn new_xyz(title: impl Into<String>, page_index: usize, top_pt: f64) -> Self {
        Self {
            title: title.into(),
            dest: PdfDestination::Xyz {
                page_index,
                left_pt: Some(0.0),
                top_pt: Some(top_pt),
                zoom: None,
            },
            open: true,
            bold: false,
            italic: false,
            color_rgb: None,
            children: Vec::new(),
        }
    }

    pub(crate) fn visible_descendant_count(&self) -> usize {
        if !self.open || self.children.is_empty() {
            return 0;
        }
        let mut sum = self.children.len();
        for ch in &self.children {
            sum += ch.visible_descendant_count();
        }
        sum
    }

    pub fn total_node_count(&self) -> usize {
        1 + self
            .children
            .iter()
            .map(|c| c.total_node_count())
            .sum::<usize>()
    }
}

#[derive(Debug, Clone)]
pub struct CompiledOutlineObject {
    pub obj_id: u32,
    pub dict_bytes: Vec<u8>,
}

pub fn compile_outline_objects(
    roots: &[PdfOutlineItem],
    first_free_obj_id: u32,
    page_obj_ids: &[u32],
) -> Option<(u32, Vec<CompiledOutlineObject>)> {
    if roots.is_empty() || page_obj_ids.is_empty() {
        return None;
    }
    let root_id = first_free_obj_id;
    let mut next_id = first_free_obj_id + 1;
    let mut objects: Vec<CompiledOutlineObject> = Vec::new();

    let mut root_ids = Vec::with_capacity(roots.len());
    for _ in roots {
        root_ids.push(next_id);
        next_id += 1;
    }

    let mut root_visible_count = roots.len() as i32;
    for r in roots {
        root_visible_count += r.visible_descendant_count() as i32;
    }

    let root_dict = format!(
        "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
        root_ids[0],
        root_ids[root_ids.len() - 1],
        root_visible_count
    );
    objects.push(CompiledOutlineObject {
        obj_id: root_id,
        dict_bytes: root_dict.into_bytes(),
    });

    emit_outline_siblings(
        roots,
        &root_ids,
        root_id,
        &mut next_id,
        page_obj_ids,
        &mut objects,
    );
    Some((root_id, objects))
}

fn emit_outline_siblings(
    items: &[PdfOutlineItem],
    assigned_ids: &[u32],
    parent_id: u32,
    next_id: &mut u32,
    page_obj_ids: &[u32],
    objects: &mut Vec<CompiledOutlineObject>,
) {
    for (i, item) in items.iter().enumerate() {
        let my_id = assigned_ids[i];
        let prev_id = if i > 0 {
            Some(assigned_ids[i - 1])
        } else {
            None
        };
        let next_sib_id = if i + 1 < items.len() {
            Some(assigned_ids[i + 1])
        } else {
            None
        };

        let mut child_ids = Vec::with_capacity(item.children.len());
        for _ in &item.children {
            child_ids.push(*next_id);
            *next_id += 1;
        }

        let mut dict = String::with_capacity(256);
        dict.push_str("<<");
        let _ = write!(
            dict,
            " /Title <{}> /Parent {} 0 R",
            encode_utf16be_bom_hex(&item.title),
            parent_id
        );
        if let Some(pid) = prev_id {
            let _ = write!(dict, " /Prev {} 0 R", pid);
        }
        if let Some(nid) = next_sib_id {
            let _ = write!(dict, " /Next {} 0 R", nid);
        }
        if !child_ids.is_empty() {
            let _ = write!(
                dict,
                " /First {} 0 R /Last {} 0 R",
                child_ids[0],
                child_ids[child_ids.len() - 1]
            );
            let vis = if item.open {
                (item.children.len() + item.visible_descendant_count()) as i32
            } else {
                -((item.children.len()) as i32)
            };
            let _ = write!(dict, " /Count {}", vis);
        }
        let _ = write!(dict, " /Dest {}", item.dest.format_pdf_array(page_obj_ids));

        let flags = (if item.italic { 1u8 } else { 0u8 }) | (if item.bold { 2u8 } else { 0u8 });
        if flags != 0 {
            let _ = write!(dict, " /F {}", flags);
        }
        if let Some([r, g, b]) = item.color_rgb {
            let _ = write!(
                dict,
                " /C [{:.3} {:.3} {:.3}]",
                r.clamp(0.0, 1.0),
                g.clamp(0.0, 1.0),
                b.clamp(0.0, 1.0)
            );
        }
        dict.push_str(" >>");

        objects.push(CompiledOutlineObject {
            obj_id: my_id,
            dict_bytes: dict.into_bytes(),
        });

        if !item.children.is_empty() {
            emit_outline_siblings(
                &item.children,
                &child_ids,
                my_id,
                next_id,
                page_obj_ids,
                objects,
            );
        }
    }
}

pub fn auto_extract_headings_from_pages(pages: &[&PageDisplayList]) -> Vec<PdfOutlineItem> {
    #[derive(Clone)]
    struct RawHeading {
        level: u8,
        page_idx: usize,
        top_pt: f64,
        text: String,
    }

    let mut raw: Vec<RawHeading> = Vec::new();
    for (p_idx, page) in pages.iter().enumerate() {
        let page_h = page.height_twip.0;
        let top_band = Twip(1080);
        let bottom_band = Twip(page_h.saturating_sub(1080));

        let mut cur_y: Option<i32> = None;
        let mut cur_size: i32 = 0;
        let mut cur_bold = false;
        let mut cur_text = String::new();

        let flush = |raw_out: &mut Vec<RawHeading>,
                     y_opt: Option<i32>,
                     sz: i32,
                     bold: bool,
                     txt: &mut String| {
            let trimmed = txt.trim();
            if !trimmed.is_empty() {
                if let Some(y_tw) = y_opt {
                    let level = if sz >= 32 {
                        Some(1u8)
                    } else if sz >= 26 && bold {
                        Some(2u8)
                    } else if sz >= 23 && bold {
                        Some(3u8)
                    } else {
                        None
                    };
                    if let Some(lvl) = level {
                        let top_pt = ((page_h - y_tw).max(0) as f64) * 0.05 + 14.0;
                        raw_out.push(RawHeading {
                            level: lvl,
                            page_idx: p_idx,
                            top_pt,
                            text: trimmed.to_string(),
                        });
                    }
                }
            }
            txt.clear();
        };

        for cmd in &page.commands {
            if let DrawCmd::DrawGlyphCluster {
                size_hps,
                bold,
                baseline_y,
                text,
                ..
            } = cmd
            {
                if baseline_y.0 < top_band.0 || baseline_y.0 > bottom_band.0 {
                    continue;
                }
                if let Some(py) = cur_y {
                    if (py - baseline_y.0).abs() <= 40
                        && cur_size == size_hps.0
                        && cur_bold == *bold
                    {
                        cur_text.push_str(text);
                        continue;
                    }
                }
                flush(&mut raw, cur_y, cur_size, cur_bold, &mut cur_text);
                cur_y = Some(baseline_y.0);
                cur_size = size_hps.0;
                cur_bold = *bold;
                cur_text.push_str(text);
            }
        }
        flush(&mut raw, cur_y, cur_size, cur_bold, &mut cur_text);
    }

    let mut roots: Vec<PdfOutlineItem> = Vec::new();
    for h in raw {
        let mut node = PdfOutlineItem::new_xyz(h.text, h.page_idx, h.top_pt);
        node.bold = h.level == 1;
        if h.level == 1 || roots.is_empty() {
            roots.push(node);
        } else if h.level == 2 {
            if let Some(last_l1) = roots.last_mut() {
                last_l1.children.push(node);
            }
        } else if let Some(last_l1) = roots.last_mut() {
            if let Some(last_l2) = last_l1.children.last_mut() {
                last_l2.children.push(node);
            } else {
                last_l1.children.push(node);
            }
        }
    }
    roots
}
