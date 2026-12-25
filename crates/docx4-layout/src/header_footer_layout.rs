// SPDX-License-Identifier: MIT OR Apache-2.0
//! Multi-section Header/Footer inheritance (`linkToPrevious`), mirror margins, gutter geometry,
//! and dynamic header/footer vertical body-box clearance calculation.

use std::collections::HashMap;

use docx4_model::{HeaderFooterSlot, HeaderFooterStory, SectPr};
use docx4_units::Twip;

/// Effective page margins resolved for a specific physical page index (0-based),
/// taking mirror margins and binding gutter placement into account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedPageMargins {
    pub left: Twip,
    pub right: Twip,
    pub top: Twip,
    pub bottom: Twip,
    pub header_y: Twip,
    pub footer_y: Twip,
    pub printable_width: Twip,
    pub printable_height: Twip,
}

/// Section-level margin modifiers parsed from `SectPr.raw` (`w:pgMar/@w:gutter`, `w:rtlGutter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageGutterSpec {
    pub gutter_twip: Twip,
    pub rtl_gutter: bool,
    pub mirror_margins: bool,
    pub gutter_at_top: bool,
}

/// Extracts gutter and mirror-margin flags from `SectPr.raw`.
pub fn parse_section_gutter_spec(sect: &SectPr, doc_mirror_margins: bool) -> PageGutterSpec {
    let mut spec = PageGutterSpec {
        mirror_margins: doc_mirror_margins,
        ..PageGutterSpec::default()
    };
    for c in sect.raw.child_elements() {
        match c.local_name() {
            "pgMar" => {
                if let Some(g) = c
                    .attr("w:gutter")
                    .or_else(|| c.attr("gutter"))
                    .and_then(|v| v.parse::<i32>().ok())
                {
                    spec.gutter_twip = Twip(g.max(0));
                }
            }
            "rtlGutter" => {
                spec.rtl_gutter = !matches!(
                    c.attr("w:val").or_else(|| c.attr("val")),
                    Some("0" | "false" | "off")
                );
            }
            _ => {}
        }
    }
    spec
}

/// Resolves exact physical margins for a 0-based `page_index` inside section `sect`,
/// applying mirror-margin swapping on even pages and gutter padding on the binding edge.
pub fn resolve_page_margins_for_index(
    sect: &SectPr,
    page_index_0based: usize,
    gutter: PageGutterSpec,
) -> ResolvedPageMargins {
    let is_even = page_index_0based % 2 == 1;
    let (mut left, mut right) = if gutter.mirror_margins && is_even {
        (sect.margin_right, sect.margin_left)
    } else {
        (sect.margin_left, sect.margin_right)
    };
    let mut top = sect.margin_top;
    let bottom = sect.margin_bottom;
    apply_gutter_padding(gutter, is_even, &mut left, &mut right, &mut top);
    ResolvedPageMargins {
        left,
        right,
        top,
        bottom,
        header_y: sect.header_margin,
        footer_y: sect.footer_margin,
        printable_width: Twip((sect.page_width.0 - left.0 - right.0).max(720)),
        printable_height: Twip((sect.page_height.0 - top.0 - bottom.0).max(720)),
    }
}

fn apply_gutter_padding(
    gutter: PageGutterSpec,
    is_even: bool,
    left: &mut Twip,
    right: &mut Twip,
    top: &mut Twip,
) {
    if gutter.gutter_twip.0 <= 0 {
        return;
    }
    if gutter.gutter_at_top {
        *top = Twip(top.0 + gutter.gutter_twip.0);
    } else if (gutter.mirror_margins && (is_even ^ gutter.rtl_gutter))
        || (!gutter.mirror_margins && gutter.rtl_gutter)
    {
        *right = Twip(right.0 + gutter.gutter_twip.0);
    } else {
        *left = Twip(left.0 + gutter.gutter_twip.0);
    }
}

/// Resolves the active header or footer story across a slice of document sections using
/// OOXML `linkToPrevious` inheritance: if section `sect_idx` does not define a reference
/// for the requested slot (`First`, `Even`, or `Default`), walks backward through prior
/// sections until a matching slot is found.
pub fn resolve_inherited_header_footer<'a>(
    sections: &[SectPr],
    sect_idx: usize,
    section_local_page_idx: usize,
    want_footer: bool,
    even_and_odd_headers: bool,
    stories: &'a HashMap<String, HeaderFooterStory>,
) -> Option<&'a HeaderFooterStory> {
    if sections.is_empty() {
        return None;
    }
    let clamped_s = sect_idx.min(sections.len() - 1);
    let cur = &sections[clamped_s];
    let target_slot =
        select_header_footer_slot(section_local_page_idx, cur.title_pg, even_and_odd_headers);

    if let Some(st) =
        lookup_slot_with_link_to_previous(sections, clamped_s, target_slot, want_footer, stories)
    {
        return Some(st);
    }
    if target_slot != HeaderFooterSlot::Default {
        return lookup_slot_with_link_to_previous(
            sections,
            clamped_s,
            HeaderFooterSlot::Default,
            want_footer,
            stories,
        );
    }
    None
}

/// Selects which OOXML header/footer slot applies to a page within a section.
#[inline]
pub(crate) fn select_header_footer_slot(
    section_local_page_idx: usize,
    title_pg: bool,
    even_and_odd: bool,
) -> HeaderFooterSlot {
    if section_local_page_idx == 0 && title_pg {
        HeaderFooterSlot::First
    } else if even_and_odd && (section_local_page_idx % 2 == 1) {
        HeaderFooterSlot::Even
    } else {
        HeaderFooterSlot::Default
    }
}

fn lookup_slot_with_link_to_previous<'a>(
    sections: &[SectPr],
    start_sect: usize,
    slot: HeaderFooterSlot,
    want_footer: bool,
    stories: &'a HashMap<String, HeaderFooterStory>,
) -> Option<&'a HeaderFooterStory> {
    for sect in sections[..=start_sect].iter().rev() {
        for r in &sect.header_footer_refs {
            if r.is_footer == want_footer && r.slot == slot {
                if let Some(st) = stories.get(&r.rel_id) {
                    return Some(st);
                }
            }
        }
    }
    None
}

/// Computes the vertical body-top and body-bottom boundaries after accounting for
/// dynamically expanded header and footer heights. When `margin_top < 0` (exact margin
/// in OOXML), the header does not push the body down; otherwise body clears the header.
pub fn compute_body_vertical_bounds(
    page_height: Twip,
    margin_top: Twip,
    margin_bottom: Twip,
    header_margin: Twip,
    footer_margin: Twip,
    measured_header_h: Twip,
    measured_footer_h: Twip,
) -> (Twip, Twip) {
    let abs_top = Twip(margin_top.0.abs());
    let abs_bottom = Twip(margin_bottom.0.abs());
    let mut eff_top = abs_top;
    if margin_top.0 >= 0 && measured_header_h.0 > 0 {
        let header_bottom = header_margin.0 + measured_header_h.0 + 120;
        if header_bottom > eff_top.0 {
            eff_top = Twip(header_bottom.min((page_height.0 / 2).max(abs_top.0)));
        }
    }
    let mut eff_bottom = Twip((page_height.0 - abs_bottom.0).max(eff_top.0 + 720));
    if margin_bottom.0 >= 0 && measured_footer_h.0 > 0 {
        let footer_top = page_height.0 - footer_margin.0 - measured_footer_h.0 - 120;
        if footer_top < eff_bottom.0 {
            eff_bottom = Twip(footer_top.max(eff_top.0 + 720));
        }
    }
    (eff_top, eff_bottom)
}

/// Computes the starting Y coordinate for footer content so its bottom aligns with
/// `page_height - footer_margin`.
#[inline]
pub fn compute_footer_origin_y(
    page_height: Twip,
    footer_margin: Twip,
    measured_footer_h: Twip,
    body_top: Twip,
) -> Twip {
    Twip((page_height.0 - footer_margin.0 - measured_footer_h.0).max(body_top.0 + 720))
}
