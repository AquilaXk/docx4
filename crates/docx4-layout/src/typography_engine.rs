// SPDX-License-Identifier: MIT OR Apache-2.0
//! Section typography directives (`w:textDirection`, `w:docGrid`, `w:bidi`), calibrated fallback
//! font metrics adapter, optical kerning, and CJK/Latin `autoSpaceDE`/`autoSpaceDN` micro-spacing.

use docx4_model::SectPr;
use docx4_units::{HalfPt, Twip};

use crate::calibrated_font_metrics::{
    calibrated_char_advance_twip, calibrated_kern_delta_twip, calibrated_line_metrics_twip,
};
use crate::vertical_tbrl::VerticalFlowMode;
use crate::OpenTypeVerticalMetrics;

/// OOXML `<w:docGrid w:type="..."/>` grid snapping mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DocGridType {
    /// Grid pitch is informational only; lines do not snap up to `linePitch`.
    #[default]
    Default,
    /// Snap line boxes up to integer multiples of `linePitch`.
    Lines,
    /// Snap both lines and East Asian characters to the document grid.
    LinesAndChars,
    /// Snap characters to grid without forcing line pitch snapping.
    SnapToChars,
}

impl DocGridType {
    /// Parses OOXML `w:docGrid` `w:type` attribute value.
    pub fn from_ooxml(val: Option<&str>) -> Self {
        match val {
            Some("lines") => Self::Lines,
            Some("linesAndChars") => Self::LinesAndChars,
            Some("snapToChars") => Self::SnapToChars,
            _ => Self::Default,
        }
    }

    /// Returns true if line heights should snap up to `w:linePitch`.
    #[inline]
    pub(crate) fn snaps_lines(self) -> bool {
        matches!(self, Self::Lines | Self::LinesAndChars)
    }
}

/// Complete section-level typography settings extracted from `SectPr.raw`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionTypographyProfile {
    pub vertical_mode: VerticalFlowMode,
    pub rtl_section: bool,
    pub doc_grid_type: DocGridType,
    pub effective_line_pitch: Option<Twip>,
}

impl Default for SectionTypographyProfile {
    fn default() -> Self {
        Self {
            vertical_mode: VerticalFlowMode::HorizontalLrTb,
            rtl_section: false,
            doc_grid_type: DocGridType::Default,
            effective_line_pitch: None,
        }
    }
}

/// Extracts `<w:textDirection>`, `<w:bidi>`, and `<w:docGrid>` from `SectPr.raw`.
pub fn extract_section_typography(sect: &SectPr) -> SectionTypographyProfile {
    let mut vertical_mode = VerticalFlowMode::HorizontalLrTb;
    let mut rtl_section = false;
    let mut doc_grid_type = DocGridType::Default;
    let mut raw_pitch = sect.line_pitch;

    for c in sect.raw.child_elements() {
        match c.local_name() {
            "textDirection" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr("val")) {
                    vertical_mode = VerticalFlowMode::from_ooxml_text_direction(v);
                }
            }
            "bidi" => {
                rtl_section = !matches!(
                    c.attr("w:val").or_else(|| c.attr("val")),
                    Some("0" | "false" | "off")
                );
            }
            "docGrid" => apply_doc_grid_element(c, &mut doc_grid_type, &mut raw_pitch),
            _ => {}
        }
    }

    SectionTypographyProfile {
        vertical_mode,
        rtl_section,
        doc_grid_type,
        effective_line_pitch: if doc_grid_type.snaps_lines() {
            raw_pitch
        } else {
            None
        },
    }
}

fn apply_doc_grid_element(
    c: &docx4_xml::XmlElement,
    doc_grid_type: &mut DocGridType,
    raw_pitch: &mut Option<Twip>,
) {
    *doc_grid_type = DocGridType::from_ooxml(c.attr("w:type").or_else(|| c.attr("type")));
    if let Some(lp) = c
        .attr("w:linePitch")
        .or_else(|| c.attr("linePitch"))
        .and_then(|v| v.parse::<i32>().ok())
    {
        if lp > 0 {
            *raw_pitch = Some(Twip(lp));
        }
    }
}

/// Synthesizes `OpenTypeVerticalMetrics` from `calibrated_font_metrics` when no physical
/// TTF/OTF file is loaded for the requested font family.
pub fn calibrated_vertical_metrics_for_family(family: &str) -> OpenTypeVerticalMetrics {
    let (asc, desc, line_h) = calibrated_line_metrics_twip(family, 22);
    let scale_to_2048 = |t: i32| -> i32 { ((t as i64) * 2048 / 220).clamp(0, 4096) as i32 };
    let asc_u = scale_to_2048(asc).max(1200) as i16;
    let desc_u = scale_to_2048(desc).max(300) as i16;
    let gap_u = scale_to_2048((line_h - asc - desc).max(0)) as i16;
    OpenTypeVerticalMetrics {
        units_per_em: 2048,
        use_typo_metrics: false,
        s_typo_ascender: asc_u,
        s_typo_descender: -desc_u,
        s_typo_line_gap: gap_u,
        us_win_ascent: asc_u as u16,
        us_win_descent: desc_u as u16,
    }
}

/// Computes calibrated fallback glyph advance in twips when no TTF is present.
#[inline]
pub fn calibrated_fallback_advance_twip(
    family: &str,
    bold: bool,
    ch: char,
    size_hps: HalfPt,
) -> Twip {
    Twip(calibrated_char_advance_twip(family, ch, size_hps.0, bold))
}

/// Computes pairwise optical kerning adjustment in twips via `calibrated_font_metrics`.
#[inline]
pub fn compute_optical_kern_twip(family: &str, left: char, right: char, size_hps: HalfPt) -> Twip {
    Twip(calibrated_kern_delta_twip(family, left, right, size_hps.0))
}

/// Computes OOXML `w:autoSpaceDE` (East Asian <-> Latin) and `w:autoSpaceDN` (East Asian <-> Digit)
/// extra inter-script micro-spacing in twips (~1/6 em when enabled).
#[inline]
pub fn compute_cjk_latin_autospace_twip(
    prev: char,
    cur: char,
    size_hps: HalfPt,
    auto_space_de: bool,
    auto_space_dn: bool,
) -> Twip {
    let p_ea = is_east_asian_script(prev);
    let c_ea = is_east_asian_script(cur);
    if p_ea == c_ea {
        return Twip::ZERO;
    }
    let other = if p_ea { cur } else { prev };
    let need_space =
        (auto_space_de && other.is_ascii_alphabetic()) || (auto_space_dn && other.is_ascii_digit());
    if need_space {
        Twip((size_hps.to_twip().0 / 7).max(12))
    } else {
        Twip::ZERO
    }
}

#[inline]
fn is_east_asian_script(ch: char) -> bool {
    let u = ch as u32;
    (0xAC00..=0xD7AF).contains(&u)
        || (0x4E00..=0x9FFF).contains(&u)
        || (0x3040..=0x30FF).contains(&u)
}
