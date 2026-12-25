// SPDX-License-Identifier: MIT OR Apache-2.0
//! PDF `/Annots` `/Subtype /Link` interactive annotation compiler and URL/PAGEREF auto-detector.

use std::fmt::Write as _;

use docx4_layout::{DrawCmd, PageDisplayList};

use crate::metadata::escape_pdf_literal;
use crate::outlines::PdfDestination;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkHighlightMode {
    None,
    Invert,
    Outline,
    Push,
}

impl LinkHighlightMode {
    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::None => "/N",
            Self::Invert => "/I",
            Self::Outline => "/O",
            Self::Push => "/P",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PdfLinkTarget {
    ExternalUri(String),
    InternalDestination(PdfDestination),
    NamedBookmark(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfLinkAnnot {
    pub page_index: usize,
    pub rect_pt: [f64; 4],
    pub quad_points: Vec<[f64; 8]>,
    pub target: PdfLinkTarget,
    pub highlight: LinkHighlightMode,
    pub border_width_pt: f64,
    pub border_color_rgb: Option<[f32; 3]>,
    pub contents_tooltip: Option<String>,
}

impl PdfLinkAnnot {
    pub(crate) fn external_uri(
        page_index: usize,
        rect_pt: [f64; 4],
        uri: impl Into<String>,
    ) -> Self {
        Self {
            page_index,
            rect_pt,
            quad_points: Vec::new(),
            target: PdfLinkTarget::ExternalUri(uri.into()),
            highlight: LinkHighlightMode::Invert,
            border_width_pt: 0.0,
            border_color_rgb: None,
            contents_tooltip: None,
        }
    }

    pub(crate) fn internal_xyz(
        page_index: usize,
        rect_pt: [f64; 4],
        dest_page: usize,
        top_pt: f64,
    ) -> Self {
        Self {
            page_index,
            rect_pt,
            quad_points: Vec::new(),
            target: PdfLinkTarget::InternalDestination(PdfDestination::Xyz {
                page_index: dest_page,
                left_pt: Some(0.0),
                top_pt: Some(top_pt),
                zoom: None,
            }),
            highlight: LinkHighlightMode::Invert,
            border_width_pt: 0.0,
            border_color_rgb: None,
            contents_tooltip: None,
        }
    }

    pub fn to_pdf_annot_dict(
        &self,
        page_obj_ids: &[u32],
        named_dests: &[(String, PdfDestination)],
    ) -> Vec<u8> {
        let [x0, y0, x1, y1] = normalize_rect(self.rect_pt);
        let mut s = String::with_capacity(256);
        let _ = write!(
            s,
            "<< /Type /Annot /Subtype /Link /F 4 /Rect [{:.3} {:.3} {:.3} {:.3}] /H {}",
            x0,
            y0,
            x1,
            y1,
            self.highlight.pdf_name()
        );
        if self.border_width_pt <= 0.001 {
            s.push_str(" /Border [0 0 0]");
        } else {
            let _ = write!(
                s,
                " /BS << /Type /Border /W {:.2} /S /S >>",
                self.border_width_pt
            );
        }
        if let Some([r, g, b]) = self.border_color_rgb {
            let _ = write!(
                s,
                " /C [{:.3} {:.3} {:.3}]",
                r.clamp(0.0, 1.0),
                g.clamp(0.0, 1.0),
                b.clamp(0.0, 1.0)
            );
        }
        if !self.quad_points.is_empty() {
            s.push_str(" /QuadPoints [");
            for (qi, qp) in self.quad_points.iter().enumerate() {
                if qi > 0 {
                    s.push(' ');
                }
                let _ = write!(
                    s,
                    "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} {:.3}",
                    qp[0], qp[1], qp[2], qp[3], qp[4], qp[5], qp[6], qp[7]
                );
            }
            s.push(']');
        }
        if let Some(tip) = &self.contents_tooltip {
            let _ = write!(s, " /Contents ({})", escape_pdf_literal(tip));
        }

        match &self.target {
            PdfLinkTarget::ExternalUri(raw_uri) => {
                let clean = sanitize_rfc3986_uri(raw_uri);
                let _ = write!(
                    s,
                    " /A << /Type /Action /S /URI /URI ({}) >>",
                    escape_pdf_literal(&clean)
                );
            }
            PdfLinkTarget::InternalDestination(dest) => {
                let _ = write!(s, " /Dest {}", dest.format_pdf_array(page_obj_ids));
            }
            PdfLinkTarget::NamedBookmark(bm) => {
                if let Some((_, resolved)) = named_dests.iter().find(|(k, _)| k == bm) {
                    let _ = write!(s, " /Dest {}", resolved.format_pdf_array(page_obj_ids));
                } else {
                    let _ = write!(s, " /Dest ({})", escape_pdf_literal(bm));
                }
            }
        }
        s.push_str(" >>");
        s.into_bytes()
    }
}

fn normalize_rect(r: [f64; 4]) -> [f64; 4] {
    [
        r[0].min(r[2]),
        r[1].min(r[3]),
        r[0].max(r[2]),
        r[1].max(r[3]),
    ]
}

pub fn sanitize_rfc3986_uri(uri: &str) -> String {
    let trimmed = uri.trim();
    let mut out = String::with_capacity(trimmed.len() + 8);
    for b in trimmed.bytes() {
        match b {
            b' ' => out.push_str("%20"),
            b'"' => out.push_str("%22"),
            b'<' => out.push_str("%3C"),
            b'>' => out.push_str("%3E"),
            0x21..=0x7E => out.push(b as char),
            _ => {
                let _ = write!(out, "%{:02X}", b);
            }
        }
    }
    out
}

pub fn auto_detect_links_in_pages(pages: &[&PageDisplayList]) -> Vec<PdfLinkAnnot> {
    let mut out = Vec::new();
    let total_pages = pages.len();
    if total_pages == 0 {
        return out;
    }

    for (p_idx, page) in pages.iter().enumerate() {
        let page_h_pt = (page.height_twip.0 as f64) * 0.05;
        for cmd in &page.commands {
            if let DrawCmd::DrawGlyphCluster {
                size_hps,
                x,
                baseline_y,
                text,
                ..
            } = cmd
            {
                let size_pt = (size_hps.0 as f64) * 0.5;
                let base_y_pt = page_h_pt - (baseline_y.0 as f64) * 0.05;
                let start_x_pt = (x.0 as f64) * 0.05;
                let approx_char_w = (size_pt * 0.52).max(3.0);

                for prefix in ["https://", "http://", "mailto:"] {
                    let mut search_from = 0usize;
                    while let Some(rel) = text[search_from..].find(prefix) {
                        let abs_start = search_from + rel;
                        let tail = &text[abs_start..];
                        let url_end = tail
                            .find(|c: char| {
                                c.is_whitespace()
                                    || matches!(c, ')' | ']' | '>' | '"' | '\'' | '，' | '。')
                            })
                            .unwrap_or(tail.len());
                        let matched = tail[..url_end].trim_end_matches(&['.', ',', ';', ':'][..]);
                        if matched.len() > prefix.len() {
                            let pre_chars = text[..abs_start].chars().count() as f64;
                            let url_chars = matched.chars().count() as f64;
                            let lx0 = start_x_pt + pre_chars * approx_char_w;
                            let lx1 = lx0 + url_chars * approx_char_w;
                            let ly0 = (base_y_pt - size_pt * 0.25).max(0.0);
                            let ly1 = base_y_pt + size_pt * 0.85;
                            out.push(PdfLinkAnnot::external_uri(
                                p_idx,
                                [lx0, ly0, lx1, ly1],
                                matched.to_string(),
                            ));
                        }
                        search_from = abs_start + url_end.max(prefix.len());
                    }
                }

                if text.contains(".....") || text.contains("…") {
                    let trimmed = text.trim_end();
                    let digits: String = trimmed
                        .chars()
                        .rev()
                        .take_while(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    if let Ok(target_1based) = digits.parse::<usize>() {
                        if target_1based >= 1 && target_1based <= total_pages {
                            let total_chars = text.chars().count() as f64;
                            let lx1 = start_x_pt + total_chars * approx_char_w;
                            let ly0 = (base_y_pt - size_pt * 0.25).max(0.0);
                            let ly1 = base_y_pt + size_pt * 0.85;
                            let dest_h = (pages[target_1based - 1].height_twip.0 as f64) * 0.05;
                            out.push(PdfLinkAnnot::internal_xyz(
                                p_idx,
                                [start_x_pt, ly0, lx1, ly1],
                                target_1based - 1,
                                dest_h,
                            ));
                        }
                    }
                }
            }
        }
    }
    out
}
