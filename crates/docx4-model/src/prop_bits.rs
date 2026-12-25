// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bit-packed `RunPropsBits(u64)` and `ParagraphPropsBits(u64)` override/diff bitmasks,
//! tri-state toggle cascade algebra, and compact property delta patching.

use crate::{
    FontSlots, FrameProps, Justification, LineRule, ParagraphBorders, ParagraphProps, RunProps,
    SectPr, TabStopSpec, UnderlineSpec, VertAlignRun,
};
use docx4_units::{HalfPt, Line240, ToggleBitset16, Twip};

/// Bit-packed 64-bit presence & tri-state override bitmask for `RunProps`.
///
/// Low 32 bits record property presence/override slots; high 16 bits record boolean toggle values
/// (`BOLD`, `ITALIC`, `CAPS`, `SMALL_CAPS`, `STRIKE`, `DSTRIKE`, `VANISH`) so two runs' formatting
/// differences can be screened in a single CPU instruction (`xor` + `popcnt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct RunPropsBits(pub u64);

impl RunPropsBits {
    pub const PRESENT: u64 = 1 << 0;
    pub const STYLE_ID: u64 = 1 << 1;
    pub const FONTS: u64 = 1 << 2;
    pub const BOLD_SET: u64 = 1 << 3;
    pub const ITALIC_SET: u64 = 1 << 4;
    pub const CAPS_SET: u64 = 1 << 5;
    pub const SMALL_CAPS_SET: u64 = 1 << 6;
    pub const STRIKE_SET: u64 = 1 << 7;
    pub const DSTRIKE_SET: u64 = 1 << 8;
    pub const VANISH_SET: u64 = 1 << 9;
    pub const SIZE_HPS: u64 = 1 << 10;
    pub const SIZE_CS_HPS: u64 = 1 << 11;
    pub const COLOR_HEX: u64 = 1 << 12;
    pub const THEME_COLOR: u64 = 1 << 13;
    pub const THEME_TINT: u64 = 1 << 14;
    pub const THEME_SHADE: u64 = 1 << 15;
    pub const UNDERLINE: u64 = 1 << 16;
    pub const VERT_ALIGN: u64 = 1 << 17;
    pub const HIGHLIGHT: u64 = 1 << 18;
    pub const SHADING: u64 = 1 << 19;
    pub const CHAR_SPACING: u64 = 1 << 20;
    pub const CHAR_SCALE: u64 = 1 << 21;
    pub const RESIDUAL: u64 = 1 << 22;
    pub const EXTRA_ATTRS: u64 = 1 << 23;

    pub const BOLD_VAL: u64 = 1 << 32;
    pub const ITALIC_VAL: u64 = 1 << 33;
    pub const CAPS_VAL: u64 = 1 << 34;
    pub const SMALL_CAPS_VAL: u64 = 1 << 35;
    pub const STRIKE_VAL: u64 = 1 << 36;
    pub const DSTRIKE_VAL: u64 = 1 << 37;
    pub const VANISH_VAL: u64 = 1 << 38;

    pub const PRESENCE_MASK: u64 = (1u64 << 24) - 1;
    pub const VALUE_MASK: u64 = 0x7F << 32;

    /// Empty mask with no properties set.
    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Returns the raw `u64` representation.
    #[inline]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Encodes all active fields and toggle values of `props` into a 64-bit mask.
    pub fn from_run_props(props: &RunProps) -> Self {
        let mut b = 0u64;
        if props.present {
            b |= Self::PRESENT;
        }
        if props.style_id.is_some() {
            b |= Self::STYLE_ID;
        }
        if props.fonts.is_some() {
            b |= Self::FONTS;
        }
        b |= encode_opt_bool(props.bold, Self::BOLD_SET, Self::BOLD_VAL);
        b |= encode_opt_bool(props.italic, Self::ITALIC_SET, Self::ITALIC_VAL);
        b |= encode_opt_bool(props.caps, Self::CAPS_SET, Self::CAPS_VAL);
        b |= encode_opt_bool(props.small_caps, Self::SMALL_CAPS_SET, Self::SMALL_CAPS_VAL);
        b |= encode_opt_bool(props.strike, Self::STRIKE_SET, Self::STRIKE_VAL);
        b |= encode_opt_bool(props.dstrike, Self::DSTRIKE_SET, Self::DSTRIKE_VAL);
        b |= encode_opt_bool(props.vanish, Self::VANISH_SET, Self::VANISH_VAL);
        if props.size_hps.is_some() {
            b |= Self::SIZE_HPS;
        }
        if props.size_cs_hps.is_some() {
            b |= Self::SIZE_CS_HPS;
        }
        if props.color_hex.is_some() {
            b |= Self::COLOR_HEX;
        }
        if props.theme_color.is_some() {
            b |= Self::THEME_COLOR;
        }
        if props.theme_tint.is_some() {
            b |= Self::THEME_TINT;
        }
        if props.theme_shade.is_some() {
            b |= Self::THEME_SHADE;
        }
        if props.underline.is_some() {
            b |= Self::UNDERLINE;
        }
        if props.vert_align.is_some() {
            b |= Self::VERT_ALIGN;
        }
        if props.highlight.is_some() {
            b |= Self::HIGHLIGHT;
        }
        if props.shading_fill_hex.is_some() {
            b |= Self::SHADING;
        }
        if props.char_spacing_twip.is_some() {
            b |= Self::CHAR_SPACING;
        }
        if props.char_scale_pct.is_some() {
            b |= Self::CHAR_SCALE;
        }
        if !props.residual_children.is_empty() {
            b |= Self::RESIDUAL;
        }
        if !props.attrs.is_empty() {
            b |= Self::EXTRA_ATTRS;
        }
        Self(b)
    }

    /// Computes the exact field-difference bitmask between two `RunProps` instances.
    pub fn diff(a: &RunProps, b: &RunProps) -> Self {
        let ma = Self::from_run_props(a);
        let mb = Self::from_run_props(b);
        let mut diff = (ma.0 ^ mb.0) & (Self::PRESENCE_MASK | Self::VALUE_MASK);
        let shared = ma.0 & mb.0;
        if (shared & Self::STYLE_ID) != 0 && a.style_id != b.style_id {
            diff |= Self::STYLE_ID;
        }
        if (shared & Self::FONTS) != 0 && a.fonts != b.fonts {
            diff |= Self::FONTS;
        }
        if (shared & Self::SIZE_HPS) != 0 && a.size_hps != b.size_hps {
            diff |= Self::SIZE_HPS;
        }
        if (shared & Self::SIZE_CS_HPS) != 0 && a.size_cs_hps != b.size_cs_hps {
            diff |= Self::SIZE_CS_HPS;
        }
        if (shared & Self::COLOR_HEX) != 0 && a.color_hex != b.color_hex {
            diff |= Self::COLOR_HEX;
        }
        if (shared & Self::THEME_COLOR) != 0 && a.theme_color != b.theme_color {
            diff |= Self::THEME_COLOR;
        }
        if (shared & Self::THEME_TINT) != 0 && a.theme_tint != b.theme_tint {
            diff |= Self::THEME_TINT;
        }
        if (shared & Self::THEME_SHADE) != 0 && a.theme_shade != b.theme_shade {
            diff |= Self::THEME_SHADE;
        }
        if (shared & Self::UNDERLINE) != 0 && a.underline != b.underline {
            diff |= Self::UNDERLINE;
        }
        if (shared & Self::VERT_ALIGN) != 0 && a.vert_align != b.vert_align {
            diff |= Self::VERT_ALIGN;
        }
        if (shared & Self::HIGHLIGHT) != 0 && a.highlight != b.highlight {
            diff |= Self::HIGHLIGHT;
        }
        if (shared & Self::SHADING) != 0 && a.shading_fill_hex != b.shading_fill_hex {
            diff |= Self::SHADING;
        }
        if (shared & Self::CHAR_SPACING) != 0 && a.char_spacing_twip != b.char_spacing_twip {
            diff |= Self::CHAR_SPACING;
        }
        if (shared & Self::CHAR_SCALE) != 0 && a.char_scale_pct != b.char_scale_pct {
            diff |= Self::CHAR_SCALE;
        }
        if (shared & Self::RESIDUAL) != 0 && a.residual_children != b.residual_children {
            diff |= Self::RESIDUAL;
        }
        if (shared & Self::EXTRA_ATTRS) != 0 && a.attrs != b.attrs {
            diff |= Self::EXTRA_ATTRS;
        }
        Self(diff)
    }

    /// Merges `overlay` onto `self` following CSS/OOXML style override precedence.
    #[inline]
    pub const fn merge_override(self, overlay: Self) -> Self {
        let presence = (self.0 | overlay.0) & Self::PRESENCE_MASK;
        let overlay_val_mask = ((overlay.0 & (0x7F << 3)) >> 3) << 32;
        let values =
            (self.0 & Self::VALUE_MASK & !overlay_val_mask) | (overlay.0 & Self::VALUE_MASK);
        Self(presence | values)
    }

    /// Returns `true` if any bit in `mask` is set.
    #[inline]
    pub const fn intersects(self, mask: u64) -> bool {
        (self.0 & mask) != 0
    }

    /// Returns `true` if all bits in `mask` are set.
    #[inline]
    pub const fn contains_all(self, mask: u64) -> bool {
        (self.0 & mask) == mask
    }

    /// Returns the number of distinct property slots set or changed.
    #[inline]
    pub const fn changed_count(self) -> u32 {
        let collapsed_vals = ((self.0 & Self::VALUE_MASK) >> 32) << 3;
        ((self.0 & Self::PRESENCE_MASK) | collapsed_vals).count_ones()
    }

    /// Returns `true` if zero bits are set.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Bit-packed 64-bit presence & boolean override bitmask for `ParagraphProps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ParagraphPropsBits(pub u64);

impl ParagraphPropsBits {
    pub const PRESENT: u64 = 1 << 0;
    pub const STYLE_ID: u64 = 1 << 1;
    pub const KEEP_NEXT_SET: u64 = 1 << 2;
    pub const KEEP_LINES_SET: u64 = 1 << 3;
    pub const PAGE_BREAK_BEFORE_SET: u64 = 1 << 4;
    pub const WIDOW_CONTROL_SET: u64 = 1 << 5;
    pub const WORD_WRAP_SET: u64 = 1 << 6;
    pub const SNAP_TO_GRID_SET: u64 = 1 << 7;
    pub const CONTEXTUAL_SPACING_SET: u64 = 1 << 8;
    pub const NUMBERING: u64 = 1 << 9;
    pub const OUTLINE_LVL: u64 = 1 << 10;
    pub const SPACE_BEFORE: u64 = 1 << 11;
    pub const SPACE_AFTER: u64 = 1 << 12;
    pub const LINE_SPACING: u64 = 1 << 13;
    pub const INDENT_LEFT: u64 = 1 << 14;
    pub const INDENT_RIGHT: u64 = 1 << 15;
    pub const INDENT_FIRST_LINE: u64 = 1 << 16;
    pub const INDENT_HANGING: u64 = 1 << 17;
    pub const JUSTIFICATION: u64 = 1 << 18;
    pub const BORDERS: u64 = 1 << 19;
    pub const SHADING: u64 = 1 << 20;
    pub const TABS: u64 = 1 << 21;
    pub const FRAME_PR: u64 = 1 << 22;
    pub const SUPPRESS_LINE_NUM_SET: u64 = 1 << 23;
    pub const SUPPRESS_HYPHENS_SET: u64 = 1 << 24;
    pub const BIDI_SET: u64 = 1 << 25;
    pub const KINSOKU_SET: u64 = 1 << 26;
    pub const OVERFLOW_PUNCT_SET: u64 = 1 << 27;
    pub const TOP_LINE_PUNCT_SET: u64 = 1 << 28;
    pub const AUTO_SPACE_DE_SET: u64 = 1 << 29;
    pub const AUTO_SPACE_DN_SET: u64 = 1 << 30;
    pub const SECT_PR: u64 = 1 << 31;
    pub const RESIDUAL: u64 = 1 << 32;
    pub const EXTRA_ATTRS: u64 = 1 << 33;

    pub const KEEP_NEXT_VAL: u64 = 1 << 40;
    pub const KEEP_LINES_VAL: u64 = 1 << 41;
    pub const PAGE_BREAK_BEFORE_VAL: u64 = 1 << 42;
    pub const WIDOW_CONTROL_VAL: u64 = 1 << 43;
    pub const WORD_WRAP_VAL: u64 = 1 << 44;
    pub const SNAP_TO_GRID_VAL: u64 = 1 << 45;
    pub const CONTEXTUAL_SPACING_VAL: u64 = 1 << 46;
    pub const SUPPRESS_LINE_NUM_VAL: u64 = 1 << 47;
    pub const SUPPRESS_HYPHENS_VAL: u64 = 1 << 48;
    pub const BIDI_VAL: u64 = 1 << 49;
    pub const KINSOKU_VAL: u64 = 1 << 50;
    pub const OVERFLOW_PUNCT_VAL: u64 = 1 << 51;
    pub const TOP_LINE_PUNCT_VAL: u64 = 1 << 52;
    pub const AUTO_SPACE_DE_VAL: u64 = 1 << 53;
    pub const AUTO_SPACE_DN_VAL: u64 = 1 << 54;

    pub const PRESENCE_MASK: u64 = (1u64 << 34) - 1;
    pub const VALUE_MASK: u64 = 0x7FFF << 40;

    /// Empty mask.
    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Raw `u64` value.
    #[inline]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Encodes all active fields and boolean flag values of `props` into a 64-bit mask.
    pub fn from_para_props(props: &ParagraphProps) -> Self {
        let mut b = encode_para_booleans(props);
        if props.present {
            b |= Self::PRESENT;
        }
        if props.style_id.is_some() {
            b |= Self::STYLE_ID;
        }
        if props.num_id.is_some() || props.num_ilvl.is_some() {
            b |= Self::NUMBERING;
        }
        if props.outline_lvl.is_some() {
            b |= Self::OUTLINE_LVL;
        }
        if props.space_before.is_some() {
            b |= Self::SPACE_BEFORE;
        }
        if props.space_after.is_some() {
            b |= Self::SPACE_AFTER;
        }
        if props.line_spacing_twip.is_some()
            || props.line_spacing_auto.is_some()
            || props.line_rule.is_some()
        {
            b |= Self::LINE_SPACING;
        }
        if props.indent_left.is_some() {
            b |= Self::INDENT_LEFT;
        }
        if props.indent_right.is_some() {
            b |= Self::INDENT_RIGHT;
        }
        if props.indent_first_line.is_some() {
            b |= Self::INDENT_FIRST_LINE;
        }
        if props.indent_hanging.is_some() {
            b |= Self::INDENT_HANGING;
        }
        if props.justification.is_some() {
            b |= Self::JUSTIFICATION;
        }
        if props.borders.is_some() {
            b |= Self::BORDERS;
        }
        if props.shading_fill_hex.is_some() {
            b |= Self::SHADING;
        }
        if !props.tabs.is_empty() {
            b |= Self::TABS;
        }
        if props.frame_pr.is_some() {
            b |= Self::FRAME_PR;
        }
        if props.sect_pr.is_some() {
            b |= Self::SECT_PR;
        }
        if !props.residual_children.is_empty() {
            b |= Self::RESIDUAL;
        }
        if !props.attrs.is_empty() {
            b |= Self::EXTRA_ATTRS;
        }
        Self(b)
    }

    /// Computes the exact field-difference bitmask between two `ParagraphProps` instances.
    pub fn diff(a: &ParagraphProps, b: &ParagraphProps) -> Self {
        let ma = Self::from_para_props(a);
        let mb = Self::from_para_props(b);
        let mut diff = (ma.0 ^ mb.0) & (Self::PRESENCE_MASK | Self::VALUE_MASK);
        let shared = ma.0 & mb.0;
        if (shared & Self::STYLE_ID) != 0 && a.style_id != b.style_id {
            diff |= Self::STYLE_ID;
        }
        if (shared & Self::NUMBERING) != 0 && (a.num_id != b.num_id || a.num_ilvl != b.num_ilvl) {
            diff |= Self::NUMBERING;
        }
        if (shared & Self::OUTLINE_LVL) != 0 && a.outline_lvl != b.outline_lvl {
            diff |= Self::OUTLINE_LVL;
        }
        if (shared & Self::SPACE_BEFORE) != 0 && a.space_before != b.space_before {
            diff |= Self::SPACE_BEFORE;
        }
        if (shared & Self::SPACE_AFTER) != 0 && a.space_after != b.space_after {
            diff |= Self::SPACE_AFTER;
        }
        if (shared & Self::LINE_SPACING) != 0
            && (a.line_spacing_twip != b.line_spacing_twip
                || a.line_spacing_auto != b.line_spacing_auto
                || a.line_rule != b.line_rule)
        {
            diff |= Self::LINE_SPACING;
        }
        diff |= diff_para_geom_fields(a, b, shared);
        Self(diff)
    }

    /// Returns `true` if any bit in `mask` is set.
    #[inline]
    pub const fn intersects(self, mask: u64) -> bool {
        (self.0 & mask) != 0
    }

    /// Returns `true` if all bits in `mask` are set.
    #[inline]
    pub const fn contains_all(self, mask: u64) -> bool {
        (self.0 & mask) == mask
    }

    /// Returns `true` if a layout-affecting metric (spacing, indents, justification, breaks, tabs, sectPr) changed.
    #[inline]
    pub const fn affects_line_layout(self) -> bool {
        let layout_bits: u64 = Self::STYLE_ID
            | Self::KEEP_NEXT_SET
            | Self::KEEP_LINES_SET
            | Self::PAGE_BREAK_BEFORE_SET
            | Self::WORD_WRAP_SET
            | Self::NUMBERING
            | Self::SPACE_BEFORE
            | Self::SPACE_AFTER
            | Self::LINE_SPACING
            | Self::INDENT_LEFT
            | Self::INDENT_RIGHT
            | Self::INDENT_FIRST_LINE
            | Self::INDENT_HANGING
            | Self::JUSTIFICATION
            | Self::TABS
            | Self::FRAME_PR
            | Self::BIDI_SET
            | Self::SECT_PR;
        (self.0 & layout_bits) != 0
    }

    /// Returns the number of distinct property slots set or changed.
    #[inline]
    pub const fn changed_count(self) -> u32 {
        let low_bools = ((self.0 >> 40) & 0x7F) << 2;
        let hi_bools = ((self.0 >> 47) & 0xFF) << 23;
        ((self.0 & Self::PRESENCE_MASK) | low_bools | hi_bools).count_ones()
    }

    /// Returns `true` if zero bits are set.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

fn encode_para_booleans(p: &ParagraphProps) -> u64 {
    let mut b = 0u64;
    b |= encode_opt_bool(
        p.keep_next,
        ParagraphPropsBits::KEEP_NEXT_SET,
        ParagraphPropsBits::KEEP_NEXT_VAL,
    );
    b |= encode_opt_bool(
        p.keep_lines,
        ParagraphPropsBits::KEEP_LINES_SET,
        ParagraphPropsBits::KEEP_LINES_VAL,
    );
    b |= encode_opt_bool(
        p.page_break_before,
        ParagraphPropsBits::PAGE_BREAK_BEFORE_SET,
        ParagraphPropsBits::PAGE_BREAK_BEFORE_VAL,
    );
    b |= encode_opt_bool(
        p.widow_control,
        ParagraphPropsBits::WIDOW_CONTROL_SET,
        ParagraphPropsBits::WIDOW_CONTROL_VAL,
    );
    b |= encode_opt_bool(
        p.word_wrap,
        ParagraphPropsBits::WORD_WRAP_SET,
        ParagraphPropsBits::WORD_WRAP_VAL,
    );
    b |= encode_opt_bool(
        p.snap_to_grid,
        ParagraphPropsBits::SNAP_TO_GRID_SET,
        ParagraphPropsBits::SNAP_TO_GRID_VAL,
    );
    b |= encode_opt_bool(
        p.contextual_spacing,
        ParagraphPropsBits::CONTEXTUAL_SPACING_SET,
        ParagraphPropsBits::CONTEXTUAL_SPACING_VAL,
    );
    b |= encode_opt_bool(
        p.suppress_line_numbers,
        ParagraphPropsBits::SUPPRESS_LINE_NUM_SET,
        ParagraphPropsBits::SUPPRESS_LINE_NUM_VAL,
    );
    b |= encode_opt_bool(
        p.suppress_auto_hyphens,
        ParagraphPropsBits::SUPPRESS_HYPHENS_SET,
        ParagraphPropsBits::SUPPRESS_HYPHENS_VAL,
    );
    b |= encode_opt_bool(
        p.bidi,
        ParagraphPropsBits::BIDI_SET,
        ParagraphPropsBits::BIDI_VAL,
    );
    b |= encode_opt_bool(
        p.kinsoku,
        ParagraphPropsBits::KINSOKU_SET,
        ParagraphPropsBits::KINSOKU_VAL,
    );
    b |= encode_opt_bool(
        p.overflow_punct,
        ParagraphPropsBits::OVERFLOW_PUNCT_SET,
        ParagraphPropsBits::OVERFLOW_PUNCT_VAL,
    );
    b |= encode_opt_bool(
        p.top_line_punct,
        ParagraphPropsBits::TOP_LINE_PUNCT_SET,
        ParagraphPropsBits::TOP_LINE_PUNCT_VAL,
    );
    b |= encode_opt_bool(
        p.auto_space_de,
        ParagraphPropsBits::AUTO_SPACE_DE_SET,
        ParagraphPropsBits::AUTO_SPACE_DE_VAL,
    );
    b |= encode_opt_bool(
        p.auto_space_dn,
        ParagraphPropsBits::AUTO_SPACE_DN_SET,
        ParagraphPropsBits::AUTO_SPACE_DN_VAL,
    );
    b
}

fn diff_para_geom_fields(a: &ParagraphProps, b: &ParagraphProps, shared: u64) -> u64 {
    let mut diff = 0u64;
    if (shared & ParagraphPropsBits::INDENT_LEFT) != 0 && a.indent_left != b.indent_left {
        diff |= ParagraphPropsBits::INDENT_LEFT;
    }
    if (shared & ParagraphPropsBits::INDENT_RIGHT) != 0 && a.indent_right != b.indent_right {
        diff |= ParagraphPropsBits::INDENT_RIGHT;
    }
    if (shared & ParagraphPropsBits::INDENT_FIRST_LINE) != 0
        && a.indent_first_line != b.indent_first_line
    {
        diff |= ParagraphPropsBits::INDENT_FIRST_LINE;
    }
    if (shared & ParagraphPropsBits::INDENT_HANGING) != 0 && a.indent_hanging != b.indent_hanging {
        diff |= ParagraphPropsBits::INDENT_HANGING;
    }
    if (shared & ParagraphPropsBits::JUSTIFICATION) != 0 && a.justification != b.justification {
        diff |= ParagraphPropsBits::JUSTIFICATION;
    }
    if (shared & ParagraphPropsBits::BORDERS) != 0 && a.borders != b.borders {
        diff |= ParagraphPropsBits::BORDERS;
    }
    if (shared & ParagraphPropsBits::SHADING) != 0 && a.shading_fill_hex != b.shading_fill_hex {
        diff |= ParagraphPropsBits::SHADING;
    }
    if (shared & ParagraphPropsBits::TABS) != 0 && a.tabs != b.tabs {
        diff |= ParagraphPropsBits::TABS;
    }
    if (shared & ParagraphPropsBits::FRAME_PR) != 0 && a.frame_pr != b.frame_pr {
        diff |= ParagraphPropsBits::FRAME_PR;
    }
    if (shared & ParagraphPropsBits::SECT_PR) != 0 && a.sect_pr != b.sect_pr {
        diff |= ParagraphPropsBits::SECT_PR;
    }
    if (shared & ParagraphPropsBits::RESIDUAL) != 0 && a.residual_children != b.residual_children {
        diff |= ParagraphPropsBits::RESIDUAL;
    }
    if (shared & ParagraphPropsBits::EXTRA_ATTRS) != 0 && a.attrs != b.attrs {
        diff |= ParagraphPropsBits::EXTRA_ATTRS;
    }
    diff
}

#[inline]
const fn encode_opt_bool(opt: Option<bool>, set_bit: u64, val_bit: u64) -> u64 {
    match opt {
        Some(true) => set_bit | val_bit,
        Some(false) => set_bit,
        None => 0,
    }
}

/// Compact property delta capturing only the fields changed between a base and target `RunProps`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunPropsDelta {
    pub mask: RunPropsBits,
    pub style_id: Option<Option<String>>,
    pub fonts: Option<Option<FontSlots>>,
    pub bold: Option<Option<bool>>,
    pub italic: Option<Option<bool>>,
    pub caps: Option<Option<bool>>,
    pub small_caps: Option<Option<bool>>,
    pub strike: Option<Option<bool>>,
    pub dstrike: Option<Option<bool>>,
    pub vanish: Option<Option<bool>>,
    pub size_hps: Option<Option<HalfPt>>,
    pub size_cs_hps: Option<Option<HalfPt>>,
    pub color_hex: Option<Option<String>>,
    pub underline: Option<Option<UnderlineSpec>>,
    pub vert_align: Option<Option<VertAlignRun>>,
    pub highlight: Option<Option<String>>,
    pub shading_fill_hex: Option<Option<String>>,
    pub char_spacing_twip: Option<Option<Twip>>,
    pub char_scale_pct: Option<Option<u16>>,
}

impl RunPropsDelta {
    /// Computes the minimal delta transforming `base` into `target`.
    pub fn compute(base: &RunProps, target: &RunProps) -> Self {
        let mask = RunPropsBits::diff(base, target);
        let mut d = Self {
            mask,
            ..Self::default()
        };
        if mask.intersects(RunPropsBits::STYLE_ID) {
            d.style_id = Some(target.style_id.clone());
        }
        if mask.intersects(RunPropsBits::FONTS) {
            d.fonts = Some(target.fonts.clone());
        }
        if mask.intersects(RunPropsBits::BOLD_SET | RunPropsBits::BOLD_VAL) {
            d.bold = Some(target.bold);
        }
        if mask.intersects(RunPropsBits::ITALIC_SET | RunPropsBits::ITALIC_VAL) {
            d.italic = Some(target.italic);
        }
        if mask.intersects(RunPropsBits::CAPS_SET | RunPropsBits::CAPS_VAL) {
            d.caps = Some(target.caps);
        }
        if mask.intersects(RunPropsBits::SMALL_CAPS_SET | RunPropsBits::SMALL_CAPS_VAL) {
            d.small_caps = Some(target.small_caps);
        }
        if mask.intersects(RunPropsBits::STRIKE_SET | RunPropsBits::STRIKE_VAL) {
            d.strike = Some(target.strike);
        }
        if mask.intersects(RunPropsBits::DSTRIKE_SET | RunPropsBits::DSTRIKE_VAL) {
            d.dstrike = Some(target.dstrike);
        }
        if mask.intersects(RunPropsBits::VANISH_SET | RunPropsBits::VANISH_VAL) {
            d.vanish = Some(target.vanish);
        }
        if mask.intersects(RunPropsBits::SIZE_HPS) {
            d.size_hps = Some(target.size_hps);
        }
        if mask.intersects(RunPropsBits::SIZE_CS_HPS) {
            d.size_cs_hps = Some(target.size_cs_hps);
        }
        if mask.intersects(RunPropsBits::COLOR_HEX) {
            d.color_hex = Some(target.color_hex.clone());
        }
        if mask.intersects(RunPropsBits::UNDERLINE) {
            d.underline = Some(target.underline.clone());
        }
        if mask.intersects(RunPropsBits::VERT_ALIGN) {
            d.vert_align = Some(target.vert_align);
        }
        if mask.intersects(RunPropsBits::HIGHLIGHT) {
            d.highlight = Some(target.highlight.clone());
        }
        if mask.intersects(RunPropsBits::SHADING) {
            d.shading_fill_hex = Some(target.shading_fill_hex.clone());
        }
        if mask.intersects(RunPropsBits::CHAR_SPACING) {
            d.char_spacing_twip = Some(target.char_spacing_twip);
        }
        if mask.intersects(RunPropsBits::CHAR_SCALE) {
            d.char_scale_pct = Some(target.char_scale_pct);
        }
        d
    }

    /// Applies this delta in place to `dst` and synchronizes its `ToggleBitset16`.
    pub fn apply_to(&self, dst: &mut RunProps) {
        if self.mask.is_empty() {
            return;
        }
        dst.present = true;
        if let Some(v) = &self.style_id {
            dst.style_id = v.clone();
        }
        if let Some(v) = &self.fonts {
            dst.fonts = v.clone();
        }
        if let Some(v) = self.bold {
            dst.bold = v;
            dst.toggles.set(ToggleBitset16::BOLD, v);
        }
        if let Some(v) = self.italic {
            dst.italic = v;
            dst.toggles.set(ToggleBitset16::ITALIC, v);
        }
        if let Some(v) = self.caps {
            dst.caps = v;
            dst.toggles.set(ToggleBitset16::CAPS, v);
        }
        if let Some(v) = self.small_caps {
            dst.small_caps = v;
            dst.toggles.set(ToggleBitset16::SMALL_CAPS, v);
        }
        if let Some(v) = self.strike {
            dst.strike = v;
            dst.toggles.set(ToggleBitset16::STRIKE, v);
        }
        if let Some(v) = self.dstrike {
            dst.dstrike = v;
        }
        if let Some(v) = self.vanish {
            dst.vanish = v;
            dst.toggles.set(ToggleBitset16::VANISH, v);
        }
        if let Some(v) = self.size_hps {
            dst.size_hps = v;
        }
        if let Some(v) = self.size_cs_hps {
            dst.size_cs_hps = v;
        }
        if let Some(v) = &self.color_hex {
            dst.color_hex = v.clone();
        }
        if let Some(v) = &self.underline {
            dst.underline = v.clone();
        }
        if let Some(v) = self.vert_align {
            dst.vert_align = v;
        }
        if let Some(v) = &self.highlight {
            dst.highlight = v.clone();
        }
        if let Some(v) = &self.shading_fill_hex {
            dst.shading_fill_hex = v.clone();
        }
        if let Some(v) = self.char_spacing_twip {
            dst.char_spacing_twip = v;
        }
        if let Some(v) = self.char_scale_pct {
            dst.char_scale_pct = v;
        }
    }
}

/// Compact property delta capturing only the fields changed between two `ParagraphProps` instances.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParagraphPropsDelta {
    pub mask: ParagraphPropsBits,
    pub style_id: Option<Option<String>>,
    pub keep_next: Option<Option<bool>>,
    pub keep_lines: Option<Option<bool>>,
    pub page_break_before: Option<Option<bool>>,
    pub num_id: Option<Option<i32>>,
    pub num_ilvl: Option<Option<u8>>,
    pub outline_lvl: Option<Option<u8>>,
    pub space_before: Option<Option<Twip>>,
    pub space_after: Option<Option<Twip>>,
    pub line_spacing_twip: Option<Option<Twip>>,
    pub line_spacing_auto: Option<Option<Line240>>,
    pub line_rule: Option<Option<LineRule>>,
    pub indent_left: Option<Option<Twip>>,
    pub indent_right: Option<Option<Twip>>,
    pub indent_first_line: Option<Option<Twip>>,
    pub indent_hanging: Option<Option<Twip>>,
    pub justification: Option<Option<Justification>>,
    pub borders: Option<Option<ParagraphBorders>>,
    pub shading_fill_hex: Option<Option<String>>,
    pub tabs: Option<Vec<TabStopSpec>>,
    pub frame_pr: Option<Option<FrameProps>>,
    pub sect_pr: Option<Option<SectPr>>,
}

impl ParagraphPropsDelta {
    /// Computes the minimal delta transforming `base` into `target`.
    pub fn compute(base: &ParagraphProps, target: &ParagraphProps) -> Self {
        let mask = ParagraphPropsBits::diff(base, target);
        let mut d = Self {
            mask,
            ..Self::default()
        };
        if mask.intersects(ParagraphPropsBits::STYLE_ID) {
            d.style_id = Some(target.style_id.clone());
        }
        if mask.intersects(ParagraphPropsBits::KEEP_NEXT_SET | ParagraphPropsBits::KEEP_NEXT_VAL) {
            d.keep_next = Some(target.keep_next);
        }
        if mask.intersects(ParagraphPropsBits::KEEP_LINES_SET | ParagraphPropsBits::KEEP_LINES_VAL)
        {
            d.keep_lines = Some(target.keep_lines);
        }
        if mask.intersects(
            ParagraphPropsBits::PAGE_BREAK_BEFORE_SET | ParagraphPropsBits::PAGE_BREAK_BEFORE_VAL,
        ) {
            d.page_break_before = Some(target.page_break_before);
        }
        if mask.intersects(ParagraphPropsBits::NUMBERING) {
            d.num_id = Some(target.num_id);
            d.num_ilvl = Some(target.num_ilvl);
        }
        if mask.intersects(ParagraphPropsBits::OUTLINE_LVL) {
            d.outline_lvl = Some(target.outline_lvl);
        }
        if mask.intersects(ParagraphPropsBits::SPACE_BEFORE) {
            d.space_before = Some(target.space_before);
        }
        if mask.intersects(ParagraphPropsBits::SPACE_AFTER) {
            d.space_after = Some(target.space_after);
        }
        if mask.intersects(ParagraphPropsBits::LINE_SPACING) {
            d.line_spacing_twip = Some(target.line_spacing_twip);
            d.line_spacing_auto = Some(target.line_spacing_auto);
            d.line_rule = Some(target.line_rule);
        }
        populate_para_delta_geom(&mut d, mask, target);
        d
    }

    /// Applies this delta in place to `dst`.
    pub fn apply_to(&self, dst: &mut ParagraphProps) {
        if self.mask.is_empty() {
            return;
        }
        dst.present = true;
        if let Some(v) = &self.style_id {
            dst.style_id = v.clone();
        }
        if let Some(v) = self.keep_next {
            dst.keep_next = v;
        }
        if let Some(v) = self.keep_lines {
            dst.keep_lines = v;
        }
        if let Some(v) = self.page_break_before {
            dst.page_break_before = v;
        }
        if let Some(v) = self.num_id {
            dst.num_id = v;
        }
        if let Some(v) = self.num_ilvl {
            dst.num_ilvl = v;
        }
        if let Some(v) = self.outline_lvl {
            dst.outline_lvl = v;
        }
        if let Some(v) = self.space_before {
            dst.space_before = v;
        }
        if let Some(v) = self.space_after {
            dst.space_after = v;
        }
        if let Some(v) = self.line_spacing_twip {
            dst.line_spacing_twip = v;
        }
        if let Some(v) = self.line_spacing_auto {
            dst.line_spacing_auto = v;
        }
        if let Some(v) = self.line_rule {
            dst.line_rule = v;
        }
        apply_para_delta_geom(self, dst);
    }
}

fn populate_para_delta_geom(
    d: &mut ParagraphPropsDelta,
    mask: ParagraphPropsBits,
    target: &ParagraphProps,
) {
    if mask.intersects(ParagraphPropsBits::INDENT_LEFT) {
        d.indent_left = Some(target.indent_left);
    }
    if mask.intersects(ParagraphPropsBits::INDENT_RIGHT) {
        d.indent_right = Some(target.indent_right);
    }
    if mask.intersects(ParagraphPropsBits::INDENT_FIRST_LINE) {
        d.indent_first_line = Some(target.indent_first_line);
    }
    if mask.intersects(ParagraphPropsBits::INDENT_HANGING) {
        d.indent_hanging = Some(target.indent_hanging);
    }
    if mask.intersects(ParagraphPropsBits::JUSTIFICATION) {
        d.justification = Some(target.justification);
    }
    if mask.intersects(ParagraphPropsBits::BORDERS) {
        d.borders = Some(target.borders.clone());
    }
    if mask.intersects(ParagraphPropsBits::SHADING) {
        d.shading_fill_hex = Some(target.shading_fill_hex.clone());
    }
    if mask.intersects(ParagraphPropsBits::TABS) {
        d.tabs = Some(target.tabs.clone());
    }
    if mask.intersects(ParagraphPropsBits::FRAME_PR) {
        d.frame_pr = Some(target.frame_pr.clone());
    }
    if mask.intersects(ParagraphPropsBits::SECT_PR) {
        d.sect_pr = Some(target.sect_pr.clone());
    }
}

fn apply_para_delta_geom(d: &ParagraphPropsDelta, dst: &mut ParagraphProps) {
    if let Some(v) = d.indent_left {
        dst.indent_left = v;
    }
    if let Some(v) = d.indent_right {
        dst.indent_right = v;
    }
    if let Some(v) = d.indent_first_line {
        dst.indent_first_line = v;
    }
    if let Some(v) = d.indent_hanging {
        dst.indent_hanging = v;
    }
    if let Some(v) = d.justification {
        dst.justification = v;
    }
    if let Some(v) = &d.borders {
        dst.borders = v.clone();
    }
    if let Some(v) = &d.shading_fill_hex {
        dst.shading_fill_hex = v.clone();
    }
    if let Some(v) = &d.tabs {
        dst.tabs = v.clone();
    }
    if let Some(v) = &d.frame_pr {
        dst.frame_pr = v.clone();
    }
    if let Some(v) = &d.sect_pr {
        dst.sect_pr = v.clone();
    }
}

/// Applies `overlay` run properties over `base` in accordance with OOXML style inheritance.
pub fn cascade_run_props(base: &RunProps, overlay: &RunProps) -> RunProps {
    let mut out = base.clone();
    out.present = base.present || overlay.present;
    if overlay.style_id.is_some() {
        out.style_id = overlay.style_id.clone();
    }
    if overlay.fonts.is_some() {
        out.fonts = overlay.fonts.clone();
    }
    if overlay.bold.is_some() {
        out.bold = overlay.bold;
        out.toggles.set(ToggleBitset16::BOLD, overlay.bold);
    }
    if overlay.italic.is_some() {
        out.italic = overlay.italic;
        out.toggles.set(ToggleBitset16::ITALIC, overlay.italic);
    }
    if overlay.caps.is_some() {
        out.caps = overlay.caps;
        out.toggles.set(ToggleBitset16::CAPS, overlay.caps);
    }
    if overlay.small_caps.is_some() {
        out.small_caps = overlay.small_caps;
        out.toggles
            .set(ToggleBitset16::SMALL_CAPS, overlay.small_caps);
    }
    if overlay.strike.is_some() {
        out.strike = overlay.strike;
        out.toggles.set(ToggleBitset16::STRIKE, overlay.strike);
    }
    if overlay.dstrike.is_some() {
        out.dstrike = overlay.dstrike;
    }
    if overlay.vanish.is_some() {
        out.vanish = overlay.vanish;
        out.toggles.set(ToggleBitset16::VANISH, overlay.vanish);
    }
    if overlay.size_hps.is_some() {
        out.size_hps = overlay.size_hps;
    }
    if overlay.size_cs_hps.is_some() {
        out.size_cs_hps = overlay.size_cs_hps;
    }
    if overlay.color_hex.is_some() {
        out.color_hex = overlay.color_hex.clone();
    }
    if overlay.theme_color.is_some() {
        out.theme_color = overlay.theme_color.clone();
    }
    if overlay.underline.is_some() {
        out.underline = overlay.underline.clone();
    }
    if overlay.vert_align.is_some() {
        out.vert_align = overlay.vert_align;
    }
    if overlay.highlight.is_some() {
        out.highlight = overlay.highlight.clone();
    }
    if overlay.shading_fill_hex.is_some() {
        out.shading_fill_hex = overlay.shading_fill_hex.clone();
    }
    if overlay.char_spacing_twip.is_some() {
        out.char_spacing_twip = overlay.char_spacing_twip;
    }
    if overlay.char_scale_pct.is_some() {
        out.char_scale_pct = overlay.char_scale_pct;
    }
    out
}
