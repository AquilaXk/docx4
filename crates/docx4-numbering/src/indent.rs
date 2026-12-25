// SPDX-License-Identifier: MIT OR Apache-2.0
//! List-depth indentation, suffix tab-stop snapping, and multi-level outline hierarchy tracking.

use docx4_units::Twip;

use crate::{LevelSuffix, NumLevel};

/// Default per-level step indentation in twips (`0.5 inch = 720 twips`).
pub const DEFAULT_LEVEL_INDENT_STEP_TWIP: i32 = 720;

/// Default hanging indent for list markers (`0.25 inch = 360 twips`).
pub const DEFAULT_HANGING_INDENT_TWIP: i32 = 360;

/// Default tab grid interval in twips when no explicit tab stop follows the marker (`0.5 inch = 720 twips`).
pub const DEFAULT_TAB_GRID_TWIP: i32 = 720;

/// Input parameters combining level defaults, paragraph style indents, and direct paragraph indents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListIndentInput {
    pub ilvl: u8,
    pub level_indent_left: Option<Twip>,
    pub level_indent_hanging: Option<Twip>,
    pub style_indent_left: Option<Twip>,
    pub style_indent_hanging: Option<Twip>,
    pub direct_indent_left: Option<Twip>,
    pub direct_indent_hanging: Option<Twip>,
    pub direct_indent_first_line: Option<Twip>,
    pub suffix: LevelSuffix,
    pub default_tab_stop: Option<Twip>,
}

impl ListIndentInput {
    /// Seeds a `ListIndentInput` from a parsed `NumLevel`.
    pub fn from_level(level: &NumLevel) -> Self {
        Self {
            ilvl: level.ilvl.min(8),
            level_indent_left: level.indent_left,
            level_indent_hanging: level.indent_hanging,
            suffix: level.suff,
            ..Self::default()
        }
    }
}

/// Resolved horizontal layout metrics for a numbered/bulleted paragraph line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedListIndent {
    pub effective_left: Twip,
    pub effective_hanging: Twip,
    pub marker_start_x: Twip,
    pub body_wrap_x: Twip,
    pub list_tab_stop_x: Twip,
    pub first_line_text_x: Twip,
    pub suffix_advance: Twip,
}

/// Resolves list-depth indentation and first-line text alignment given measured marker & space widths.
pub fn resolve_list_indent(
    input: ListIndentInput,
    marker_width_twip: Twip,
    space_width_twip: Twip,
    explicit_tab_stops: &[Twip],
) -> ResolvedListIndent {
    let (effective_left, effective_hanging) = effective_left_and_hanging(input);
    let marker_start_x = Twip((effective_left.0 - effective_hanging.0).max(0));
    let body_wrap_x = Twip(effective_left.0.max(0));
    let marker_end_x = Twip(marker_start_x.0 + marker_width_twip.0.max(0));
    let first_line_text_x = compute_first_line_text_x(
        input.suffix,
        marker_end_x,
        body_wrap_x,
        space_width_twip,
        input
            .default_tab_stop
            .unwrap_or(Twip(DEFAULT_TAB_GRID_TWIP)),
        explicit_tab_stops,
    );
    ResolvedListIndent {
        effective_left,
        effective_hanging,
        marker_start_x,
        body_wrap_x,
        list_tab_stop_x: body_wrap_x,
        first_line_text_x,
        suffix_advance: Twip((first_line_text_x.0 - marker_end_x.0).max(0)),
    }
}

fn effective_left_and_hanging(input: ListIndentInput) -> (Twip, Twip) {
    let clamped_lvl = (input.ilvl.min(8) as i32) + 1;
    let left = input
        .direct_indent_left
        .or(input.level_indent_left)
        .or(input.style_indent_left)
        .unwrap_or(Twip(clamped_lvl * DEFAULT_LEVEL_INDENT_STEP_TWIP));
    let hanging = if let Some(first_line) = input.direct_indent_first_line {
        Twip(-first_line.0)
    } else {
        input
            .direct_indent_hanging
            .or(input.level_indent_hanging)
            .or(input.style_indent_hanging)
            .unwrap_or(Twip(DEFAULT_HANGING_INDENT_TWIP))
    };
    (left, hanging)
}

fn compute_first_line_text_x(
    suffix: LevelSuffix,
    marker_end_x: Twip,
    list_tab_stop_x: Twip,
    space_width_twip: Twip,
    tab_grid: Twip,
    explicit_tab_stops: &[Twip],
) -> Twip {
    match suffix {
        LevelSuffix::Nothing => marker_end_x,
        LevelSuffix::Space => Twip(marker_end_x.0 + space_width_twip.0.max(0)),
        LevelSuffix::Tab => {
            if marker_end_x.0 < list_tab_stop_x.0 {
                return list_tab_stop_x;
            }
            if let Some(&next_explicit) = explicit_tab_stops
                .iter()
                .filter(|t| t.0 > marker_end_x.0)
                .min_by_key(|t| t.0)
            {
                return next_explicit;
            }
            let step = tab_grid.0.max(1);
            let next_grid = ((marker_end_x.0 / step) + 1) * step;
            Twip(next_grid)
        }
    }
}

/// Diagnostic transition produced when advancing a multi-level outline hierarchy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineStep {
    pub num_id: i32,
    pub ilvl: u8,
    pub depth_delta: i8,
    pub skipped_levels: Vec<u8>,
    pub active_depth: usize,
    pub sibling_index: u32,
}

/// Tracks active nesting depth, sibling counts, and skipped-level anomalies across list items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListOutlineTracker {
    active_num_id: Option<i32>,
    active_ilvl: Option<u8>,
    sibling_counts: [u32; 9],
    active_mask: u16,
}

impl ListOutlineTracker {
    /// Creates an empty outline hierarchy tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets the tracker (for example when encountering a non-list paragraph break).
    pub fn reset(&mut self) {
        self.active_num_id = None;
        self.active_ilvl = None;
        self.sibling_counts = [0; 9];
        self.active_mask = 0;
    }

    /// Records the next list item `(num_id, ilvl)` and returns its structural outline transition.
    pub fn push_item(&mut self, num_id: i32, ilvl: u8) -> OutlineStep {
        let lvl = ilvl.min(8);
        if self.active_num_id != Some(num_id) {
            self.reset();
            self.active_num_id = Some(num_id);
        }
        let prev_lvl = self.active_ilvl;
        let depth_delta = prev_lvl
            .map(|p| (lvl as i8) - (p as i8))
            .unwrap_or((lvl as i8) + 1);
        let skipped_levels = self.collect_skipped_levels(prev_lvl, lvl);

        let start = (lvl as usize) + 1;
        for (offset, slot) in self.sibling_counts[start..9].iter_mut().enumerate() {
            let deeper = start + offset;
            *slot = 0;
            self.active_mask &= !(1u16 << deeper);
        }
        self.sibling_counts[lvl as usize] += 1;
        self.active_mask |= 1u16 << lvl;
        self.active_ilvl = Some(lvl);

        OutlineStep {
            num_id,
            ilvl: lvl,
            depth_delta,
            skipped_levels,
            active_depth: self.active_mask.count_ones() as usize,
            sibling_index: self.sibling_counts[lvl as usize],
        }
    }

    fn collect_skipped_levels(&self, prev_lvl: Option<u8>, lvl: u8) -> Vec<u8> {
        let start = prev_lvl.map(|p| p + 1).unwrap_or(0);
        (start..lvl)
            .filter(|&m| (self.active_mask & (1u16 << m)) == 0)
            .collect()
    }

    /// Returns the bitmask of currently open outline levels (`bits 0..9`).
    #[inline]
    pub const fn active_mask(&self) -> u16 {
        self.active_mask
    }
}
