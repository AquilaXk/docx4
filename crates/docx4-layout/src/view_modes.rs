// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_units::Twip;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutViewMode {
    PrintLayout,
    WebLayout {
        viewport_width_twip: Twip,
    },
    DraftLayout {
        wrap_to_window_width_twip: Option<Twip>,
    },
    OutlineLayout {
        max_heading_level: u8,
        first_line_only: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewModeGeometry {
    pub continuous_single_canvas: bool,
    pub effective_text_width: Twip,
    pub render_headers_footers: bool,
    pub render_floating_anchors: bool,
    pub indent_per_outline_level_twip: Twip,
}

pub fn resolve_view_mode_geometry(
    mode: LayoutViewMode,
    section_page_width: Twip,
    section_left_margin: Twip,
    section_right_margin: Twip,
) -> ViewModeGeometry {
    let print_w =
        Twip((section_page_width.0 - section_left_margin.0 - section_right_margin.0).max(720));
    match mode {
        LayoutViewMode::PrintLayout => ViewModeGeometry {
            continuous_single_canvas: false,
            effective_text_width: print_w,
            render_headers_footers: true,
            render_floating_anchors: true,
            indent_per_outline_level_twip: Twip(0),
        },
        LayoutViewMode::WebLayout {
            viewport_width_twip,
        } => ViewModeGeometry {
            continuous_single_canvas: true,
            effective_text_width: Twip((viewport_width_twip.0 - 720).max(1440)),
            render_headers_footers: false,
            render_floating_anchors: true,
            indent_per_outline_level_twip: Twip(0),
        },
        LayoutViewMode::DraftLayout {
            wrap_to_window_width_twip,
        } => ViewModeGeometry {
            continuous_single_canvas: true,
            effective_text_width: wrap_to_window_width_twip.unwrap_or(print_w).max(Twip(1440)),
            render_headers_footers: false,
            render_floating_anchors: false,
            indent_per_outline_level_twip: Twip(0),
        },
        LayoutViewMode::OutlineLayout { .. } => ViewModeGeometry {
            continuous_single_canvas: true,
            effective_text_width: print_w,
            render_headers_footers: false,
            render_floating_anchors: false,
            indent_per_outline_level_twip: Twip(360),
        },
    }
}

pub fn filter_outline_paragraph_visibility(
    paragraph_outline_level: Option<u8>,
    mode: LayoutViewMode,
) -> (bool, bool, Twip) {
    match mode {
        LayoutViewMode::OutlineLayout {
            max_heading_level,
            first_line_only,
        } => match paragraph_outline_level {
            Some(lvl) => {
                let visible = lvl <= max_heading_level;
                let indent = Twip((lvl.min(9) as i32) * 360);
                (visible, false, indent)
            }
            None => {
                let visible = max_heading_level >= 9;
                (visible, first_line_only, Twip(9 * 360))
            }
        },
        _ => (true, false, Twip(0)),
    }
}
