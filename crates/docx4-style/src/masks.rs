// SPDX-License-Identifier: MIT OR Apache-2.0
//! 64-bit bit-packed property override masks for `O(1)` style inheritance resolution.

use std::ops::{BitAnd, BitOr, BitXor, Not, Sub};

use docx4_model::{FontSlots, ParagraphBorders, ParagraphProps, RunProps, TabStopKind};
use docx4_units::ToggleBitset16;

/// 64-bit override bitmask representing which properties are explicitly specified on a `RunProps`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct RunPropsMask(pub u64);

impl RunPropsMask {
    pub const STYLE_ID: u64 = 1 << 0;
    pub const FONT_ASCII: u64 = 1 << 1;
    pub const FONT_H_ANSI: u64 = 1 << 2;
    pub const FONT_EAST_ASIA: u64 = 1 << 3;
    pub const FONT_CS: u64 = 1 << 4;
    pub const FONT_HINT: u64 = 1 << 5;
    pub const TOGGLE_BOLD: u64 = 1 << 6;
    pub const TOGGLE_BOLD_CS: u64 = 1 << 7;
    pub const TOGGLE_ITALIC: u64 = 1 << 8;
    pub const TOGGLE_ITALIC_CS: u64 = 1 << 9;
    pub const TOGGLE_CAPS: u64 = 1 << 10;
    pub const TOGGLE_SMALL_CAPS: u64 = 1 << 11;
    pub const TOGGLE_STRIKE: u64 = 1 << 12;
    pub const TOGGLE_DSTRIKE: u64 = 1 << 13;
    pub const TOGGLE_OUTLINE: u64 = 1 << 14;
    pub const TOGGLE_SHADOW: u64 = 1 << 15;
    pub const TOGGLE_EMBOSS: u64 = 1 << 16;
    pub const TOGGLE_IMPRINT: u64 = 1 << 17;
    pub const TOGGLE_NO_PROOF: u64 = 1 << 18;
    pub const TOGGLE_SNAP_TO_GRID: u64 = 1 << 19;
    pub const TOGGLE_VANISH: u64 = 1 << 20;
    pub const TOGGLE_WEB_HIDDEN: u64 = 1 << 21;
    pub const SIZE_HPS: u64 = 1 << 22;
    pub const SIZE_CS_HPS: u64 = 1 << 23;
    pub const COLOR: u64 = 1 << 24;
    pub const UNDERLINE: u64 = 1 << 25;
    pub const VERT_ALIGN: u64 = 1 << 26;
    pub const HIGHLIGHT: u64 = 1 << 27;
    pub const SHADING: u64 = 1 << 28;
    pub const CHAR_SPACING: u64 = 1 << 29;
    pub const CHAR_SCALE: u64 = 1 << 30;
    pub const FONT_ASCII_THEME: u64 = 1 << 31;
    pub const FONT_H_ANSI_THEME: u64 = 1 << 32;
    pub const FONT_EAST_ASIA_THEME: u64 = 1 << 33;
    pub const FONT_CS_THEME: u64 = 1 << 34;
    pub const THEME_COLOR: u64 = 1 << 35;
    pub const THEME_TINT: u64 = 1 << 36;
    pub const THEME_SHADE: u64 = 1 << 37;

    /// Bitmask covering all 16 ECMA-376 toggle property bits.
    pub const ALL_TOGGLES: u64 = 0xFFFF << 6;

    /// Bitmask covering all non-toggle inheritable run properties.
    pub const ALL_NON_TOGGLE_CASCADE: u64 = Self::FONT_ASCII
        | Self::FONT_H_ANSI
        | Self::FONT_EAST_ASIA
        | Self::FONT_CS
        | Self::FONT_HINT
        | Self::SIZE_HPS
        | Self::SIZE_CS_HPS
        | Self::COLOR
        | Self::UNDERLINE
        | Self::VERT_ALIGN
        | Self::HIGHLIGHT
        | Self::SHADING
        | Self::CHAR_SPACING
        | Self::CHAR_SCALE;

    /// Bitmask covering all defined run property bits.
    pub const ALL_DEFINED: u64 = (1u64 << 38) - 1;

    /// Returns an empty mask with no bits set.
    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Returns a mask with all defined run property bits set.
    #[inline]
    pub const fn all() -> Self {
        Self(Self::ALL_DEFINED)
    }

    /// Creates a mask from raw 64-bit integer bits.
    #[inline]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// Returns the underlying raw 64-bit mask.
    #[inline]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Returns `true` when no bits are set.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when every bit in `other` is set in `self`.
    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns `true` when `self` and `other` share at least one bit.
    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// Returns the bitwise OR union of two masks.
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns the bitwise AND intersection of two masks.
    #[inline]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Returns bits present in `self` that are absent from `other`.
    #[inline]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Returns bits present in exactly one of `self` or `other`.
    #[inline]
    pub const fn symmetric_difference(self, other: Self) -> Self {
        Self(self.0 ^ other.0)
    }

    /// Returns the bitwise complement masked to defined run property bits.
    #[inline]
    pub const fn complement(self) -> Self {
        Self(!self.0 & Self::ALL_DEFINED)
    }

    /// Sets all bits in `bits` on `self`.
    #[inline]
    pub fn insert(&mut self, bits: u64) {
        self.0 |= bits;
    }

    /// Clears all bits in `bits` on `self`.
    #[inline]
    pub fn remove(&mut self, bits: u64) {
        self.0 &= !bits;
    }

    /// Conditionally sets or clears `bits` according to `enabled`.
    #[inline]
    pub fn set(&mut self, bits: u64, enabled: bool) {
        if enabled {
            self.0 |= bits;
        } else {
            self.0 &= !bits;
        }
    }

    /// Returns the number of overridden run properties set in this mask.
    #[inline]
    pub const fn count_overrides(self) -> u32 {
        self.0.count_ones()
    }

    /// Extracts the 16-bit toggle presence mask encoded in bits 6..22.
    #[inline]
    pub const fn toggle_presence_bits(self) -> u16 {
        ((self.0 >> 6) & 0xFFFF) as u16
    }

    /// Returns an iterator yielding individual single-bit masks in ascending bit order.
    #[inline]
    pub const fn iter_bits(self) -> BitIter64 {
        BitIter64 { remaining: self.0 }
    }

    /// Computes the exact 64-bit override mask for a `RunProps` struct.
    pub fn from_run_props(r: &RunProps) -> Self {
        let mut bits = Self::font_slot_bits(r.fonts.as_ref());
        let tb = sync_legacy_toggles_mask(r);
        bits |= (tb.present() as u64) << 6;
        if r.style_id.is_some() {
            bits |= Self::STYLE_ID;
        }
        if r.size_hps.is_some() {
            bits |= Self::SIZE_HPS;
        }
        if r.size_cs_hps.is_some() {
            bits |= Self::SIZE_CS_HPS;
        }
        if r.color_hex.is_some() || r.theme_color.is_some() {
            bits |= Self::COLOR;
        }
        if r.theme_color.is_some() {
            bits |= Self::THEME_COLOR;
        }
        if r.theme_tint.is_some() {
            bits |= Self::THEME_TINT;
        }
        if r.theme_shade.is_some() {
            bits |= Self::THEME_SHADE;
        }
        bits |= Self::extra_run_bits(r);
        Self(bits)
    }

    fn font_slot_bits(fonts: Option<&FontSlots>) -> u64 {
        let Some(f) = fonts else {
            return 0;
        };
        let mut bits = 0u64;
        if f.ascii.is_some() || f.ascii_theme.is_some() {
            bits |= Self::FONT_ASCII;
        }
        if f.ascii_theme.is_some() {
            bits |= Self::FONT_ASCII_THEME;
        }
        if f.h_ansi.is_some() || f.h_ansi_theme.is_some() {
            bits |= Self::FONT_H_ANSI;
        }
        if f.h_ansi_theme.is_some() {
            bits |= Self::FONT_H_ANSI_THEME;
        }
        if f.east_asia.is_some() || f.east_asia_theme.is_some() {
            bits |= Self::FONT_EAST_ASIA;
        }
        if f.east_asia_theme.is_some() {
            bits |= Self::FONT_EAST_ASIA_THEME;
        }
        if f.cs.is_some() || f.cs_theme.is_some() {
            bits |= Self::FONT_CS;
        }
        if f.cs_theme.is_some() {
            bits |= Self::FONT_CS_THEME;
        }
        if f.hint.is_some() {
            bits |= Self::FONT_HINT;
        }
        bits
    }

    fn extra_run_bits(r: &RunProps) -> u64 {
        let mut bits = 0u64;
        if r.underline.is_some() {
            bits |= Self::UNDERLINE;
        }
        if r.vert_align.is_some() {
            bits |= Self::VERT_ALIGN;
        }
        if r.highlight.is_some() {
            bits |= Self::HIGHLIGHT;
        }
        if r.shading_fill_hex.is_some() {
            bits |= Self::SHADING;
        }
        if r.char_spacing_twip.is_some() {
            bits |= Self::CHAR_SPACING;
        }
        if r.char_scale_pct.is_some() {
            bits |= Self::CHAR_SCALE;
        }
        bits
    }
}

impl BitOr for RunPropsMask {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

impl BitAnd for RunPropsMask {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self::Output {
        self.intersection(rhs)
    }
}

impl BitXor for RunPropsMask {
    type Output = Self;
    #[inline]
    fn bitxor(self, rhs: Self) -> Self::Output {
        self.symmetric_difference(rhs)
    }
}

impl Sub for RunPropsMask {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self::Output {
        self.difference(rhs)
    }
}

impl Not for RunPropsMask {
    type Output = Self;
    #[inline]
    fn not(self) -> Self::Output {
        self.complement()
    }
}

/// 64-bit override bitmask representing which properties are explicitly specified on a `ParagraphProps`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ParagraphPropsMask(pub u64);

impl ParagraphPropsMask {
    pub const STYLE_ID: u64 = 1 << 0;
    pub const KEEP_NEXT: u64 = 1 << 1;
    pub const KEEP_LINES: u64 = 1 << 2;
    pub const PAGE_BREAK_BEFORE: u64 = 1 << 3;
    pub const WIDOW_CONTROL: u64 = 1 << 4;
    pub const WORD_WRAP: u64 = 1 << 5;
    pub const SNAP_TO_GRID: u64 = 1 << 6;
    pub const CONTEXTUAL_SPACING: u64 = 1 << 7;
    pub const NUM_ID: u64 = 1 << 8;
    pub const NUM_ILVL: u64 = 1 << 9;
    pub const OUTLINE_LVL: u64 = 1 << 10;
    pub const SPACE_BEFORE: u64 = 1 << 11;
    pub const SPACE_AFTER: u64 = 1 << 12;
    pub const LINE_RULE: u64 = 1 << 13;
    pub const LINE_SPACING_AUTO: u64 = 1 << 14;
    pub const LINE_SPACING_TWIP: u64 = 1 << 15;
    pub const INDENT_LEFT: u64 = 1 << 16;
    pub const INDENT_RIGHT: u64 = 1 << 17;
    pub const INDENT_FIRST_LINE: u64 = 1 << 18;
    pub const INDENT_HANGING: u64 = 1 << 19;
    pub const JUSTIFICATION: u64 = 1 << 20;
    pub const BORDER_TOP: u64 = 1 << 21;
    pub const BORDER_BOTTOM: u64 = 1 << 22;
    pub const BORDER_LEFT: u64 = 1 << 23;
    pub const BORDER_RIGHT: u64 = 1 << 24;
    pub const BORDER_BETWEEN: u64 = 1 << 25;
    pub const BORDER_BAR: u64 = 1 << 26;
    pub const SHADING: u64 = 1 << 27;
    pub const TABS: u64 = 1 << 28;
    pub const FRAME_PR: u64 = 1 << 29;
    pub const SUPPRESS_LINE_NUMBERS: u64 = 1 << 30;
    pub const SUPPRESS_AUTO_HYPHENS: u64 = 1 << 31;
    pub const BIDI: u64 = 1 << 32;
    pub const KINSOKU: u64 = 1 << 33;
    pub const OVERFLOW_PUNCT: u64 = 1 << 34;
    pub const TOP_LINE_PUNCT: u64 = 1 << 35;
    pub const AUTO_SPACE_DE: u64 = 1 << 36;
    pub const AUTO_SPACE_DN: u64 = 1 << 37;

    /// Bitmask covering all six paragraph border edges.
    pub const ALL_BORDERS: u64 = Self::BORDER_TOP
        | Self::BORDER_BOTTOM
        | Self::BORDER_LEFT
        | Self::BORDER_RIGHT
        | Self::BORDER_BETWEEN
        | Self::BORDER_BAR;

    /// Bitmask covering all scalar paragraph properties resolved by top-down cascade (tabs merge cumulatively).
    pub const ALL_SCALAR_CASCADE: u64 = ((1u64 << 38) - 1) & !Self::STYLE_ID & !Self::TABS;

    /// Bitmask covering all defined paragraph property bits.
    pub const ALL_DEFINED: u64 = (1u64 << 38) - 1;

    /// Returns an empty mask.
    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Returns a mask with all defined paragraph property bits set.
    #[inline]
    pub const fn all() -> Self {
        Self(Self::ALL_DEFINED)
    }

    /// Creates a mask from raw bits.
    #[inline]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// Returns the raw 64-bit mask.
    #[inline]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Returns `true` when no bits are set.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when every bit in `other` is present in `self`.
    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns `true` when `self` shares at least one bit with `other`.
    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// Returns bitwise OR union.
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns bitwise AND intersection.
    #[inline]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Returns bits set in `self` and not in `other`.
    #[inline]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Returns bits set in exactly one mask.
    #[inline]
    pub const fn symmetric_difference(self, other: Self) -> Self {
        Self(self.0 ^ other.0)
    }

    /// Returns bitwise complement within defined paragraph property bits.
    #[inline]
    pub const fn complement(self) -> Self {
        Self(!self.0 & Self::ALL_DEFINED)
    }

    /// Sets `bits` in `self`.
    #[inline]
    pub fn insert(&mut self, bits: u64) {
        self.0 |= bits;
    }

    /// Clears `bits` in `self`.
    #[inline]
    pub fn remove(&mut self, bits: u64) {
        self.0 &= !bits;
    }

    /// Conditionally sets or clears `bits`.
    #[inline]
    pub fn set(&mut self, bits: u64, enabled: bool) {
        if enabled {
            self.0 |= bits;
        } else {
            self.0 &= !bits;
        }
    }

    /// Returns the number of overridden paragraph properties.
    #[inline]
    pub const fn count_overrides(self) -> u32 {
        self.0.count_ones()
    }

    /// Iterates individual set bits in ascending order.
    #[inline]
    pub const fn iter_bits(self) -> BitIter64 {
        BitIter64 { remaining: self.0 }
    }

    /// Computes the exact 64-bit override mask for a `ParagraphProps` struct.
    pub fn from_para_props(p: &ParagraphProps) -> Self {
        let mut bits = Self::flow_bits(p);
        bits |= Self::spacing_indent_bits(p);
        bits |= Self::border_bits(p.borders.as_ref());
        bits |= Self::typography_bits(p);
        Self(bits)
    }

    fn flow_bits(p: &ParagraphProps) -> u64 {
        let mut bits = 0u64;
        if p.style_id.is_some() {
            bits |= Self::STYLE_ID;
        }
        if p.keep_next.is_some() {
            bits |= Self::KEEP_NEXT;
        }
        if p.keep_lines.is_some() {
            bits |= Self::KEEP_LINES;
        }
        if p.page_break_before.is_some() {
            bits |= Self::PAGE_BREAK_BEFORE;
        }
        if p.widow_control.is_some() {
            bits |= Self::WIDOW_CONTROL;
        }
        if p.word_wrap.is_some() {
            bits |= Self::WORD_WRAP;
        }
        if p.snap_to_grid.is_some() {
            bits |= Self::SNAP_TO_GRID;
        }
        if p.contextual_spacing.is_some() {
            bits |= Self::CONTEXTUAL_SPACING;
        }
        if p.num_id.is_some() {
            bits |= Self::NUM_ID;
        }
        if p.num_ilvl.is_some() {
            bits |= Self::NUM_ILVL;
        }
        if p.outline_lvl.is_some() {
            bits |= Self::OUTLINE_LVL;
        }
        bits
    }

    fn spacing_indent_bits(p: &ParagraphProps) -> u64 {
        let mut bits = 0u64;
        if p.space_before.is_some() {
            bits |= Self::SPACE_BEFORE;
        }
        if p.space_after.is_some() {
            bits |= Self::SPACE_AFTER;
        }
        if p.line_rule.is_some() {
            bits |= Self::LINE_RULE;
        }
        if p.line_spacing_auto.is_some() {
            bits |= Self::LINE_SPACING_AUTO;
        }
        if p.line_spacing_twip.is_some() {
            bits |= Self::LINE_SPACING_TWIP;
        }
        if p.indent_left.is_some() {
            bits |= Self::INDENT_LEFT;
        }
        if p.indent_right.is_some() {
            bits |= Self::INDENT_RIGHT;
        }
        if p.indent_first_line.is_some() {
            bits |= Self::INDENT_FIRST_LINE;
        }
        if p.indent_hanging.is_some() {
            bits |= Self::INDENT_HANGING;
        }
        if p.justification.is_some() {
            bits |= Self::JUSTIFICATION;
        }
        bits
    }

    fn border_bits(borders: Option<&ParagraphBorders>) -> u64 {
        let Some(b) = borders else {
            return 0;
        };
        let mut bits = 0u64;
        if b.top.is_some() {
            bits |= Self::BORDER_TOP;
        }
        if b.bottom.is_some() {
            bits |= Self::BORDER_BOTTOM;
        }
        if b.left.is_some() {
            bits |= Self::BORDER_LEFT;
        }
        if b.right.is_some() {
            bits |= Self::BORDER_RIGHT;
        }
        if b.between.is_some() {
            bits |= Self::BORDER_BETWEEN;
        }
        if b.bar.is_some() {
            bits |= Self::BORDER_BAR;
        }
        bits
    }

    fn typography_bits(p: &ParagraphProps) -> u64 {
        let mut bits = 0u64;
        if p.shading_fill_hex.is_some() {
            bits |= Self::SHADING;
        }
        if !p.tabs.is_empty() {
            bits |= Self::TABS;
        }
        if p.frame_pr.is_some() {
            bits |= Self::FRAME_PR;
        }
        if p.suppress_line_numbers.is_some() {
            bits |= Self::SUPPRESS_LINE_NUMBERS;
        }
        if p.suppress_auto_hyphens.is_some() {
            bits |= Self::SUPPRESS_AUTO_HYPHENS;
        }
        if p.bidi.is_some() {
            bits |= Self::BIDI;
        }
        if p.kinsoku.is_some() {
            bits |= Self::KINSOKU;
        }
        if p.overflow_punct.is_some() {
            bits |= Self::OVERFLOW_PUNCT;
        }
        if p.top_line_punct.is_some() {
            bits |= Self::TOP_LINE_PUNCT;
        }
        if p.auto_space_de.is_some() {
            bits |= Self::AUTO_SPACE_DE;
        }
        if p.auto_space_dn.is_some() {
            bits |= Self::AUTO_SPACE_DN;
        }
        bits
    }
}

impl BitOr for ParagraphPropsMask {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

impl BitAnd for ParagraphPropsMask {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self::Output {
        self.intersection(rhs)
    }
}

impl BitXor for ParagraphPropsMask {
    type Output = Self;
    #[inline]
    fn bitxor(self, rhs: Self) -> Self::Output {
        self.symmetric_difference(rhs)
    }
}

impl Sub for ParagraphPropsMask {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self::Output {
        self.difference(rhs)
    }
}

impl Not for ParagraphPropsMask {
    type Output = Self;
    #[inline]
    fn not(self) -> Self::Output {
        self.complement()
    }
}

/// Zero-allocation trailing-zeros iterator over individual set bits of a 64-bit mask.
#[derive(Debug, Clone, Copy)]
pub struct BitIter64 {
    remaining: u64,
}

impl Iterator for BitIter64 {
    type Item = u64;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let tz = self.remaining.trailing_zeros();
        let bit = 1u64 << tz;
        self.remaining &= self.remaining - 1;
        Some(bit)
    }
}

/// Top-down `O(1)` bitmask-pruned accumulator for non-toggle `RunProps` cascade resolution.
#[derive(Debug, Clone)]
pub struct MaskedRunAccumulator {
    acc: RunProps,
    remaining: RunPropsMask,
    resolved: RunPropsMask,
    skipped_layers: u32,
}

impl Default for MaskedRunAccumulator {
    fn default() -> Self {
        Self::new()
    }
}

impl MaskedRunAccumulator {
    /// Creates an empty accumulator with all non-toggle cascade bits unresolved.
    pub fn new() -> Self {
        Self {
            acc: RunProps::default(),
            remaining: RunPropsMask::from_bits(RunPropsMask::ALL_NON_TOGGLE_CASCADE),
            resolved: RunPropsMask::empty(),
            skipped_layers: 0,
        }
    }

    /// Returns the bitmask of run properties still waiting to be filled by lower layers.
    #[inline]
    pub const fn remaining(&self) -> RunPropsMask {
        self.remaining
    }

    /// Returns the bitmask of run properties already resolved by higher-precedence layers.
    #[inline]
    pub const fn resolved(&self) -> RunPropsMask {
        self.resolved
    }

    /// Returns the number of lower-precedence layers skipped in `O(1)` due to empty bit intersection.
    #[inline]
    pub const fn skipped_layers(&self) -> u32 {
        self.skipped_layers
    }

    /// Applies a lower-precedence layer strictly for bits still present in `remaining`.
    pub fn apply_fallback_layer(&mut self, src: &RunProps, src_mask: RunPropsMask) {
        let needed = src_mask.intersection(self.remaining);
        if needed.is_empty() {
            self.skipped_layers += 1;
            return;
        }
        let bits = needed.bits();
        self.apply_font_bits(src, bits);
        self.apply_scalar_bits(src, bits);
        self.remaining = self.remaining.difference(needed);
        self.resolved = self.resolved.union(needed);
    }

    /// Finishes accumulation and returns the merged `RunProps`.
    pub fn into_props(self) -> RunProps {
        self.acc
    }

    fn apply_font_bits(&mut self, src: &RunProps, bits: u64) {
        const ANY_FONT: u64 = RunPropsMask::FONT_ASCII
            | RunPropsMask::FONT_H_ANSI
            | RunPropsMask::FONT_EAST_ASIA
            | RunPropsMask::FONT_CS
            | RunPropsMask::FONT_HINT;
        if (bits & ANY_FONT) == 0 {
            return;
        }
        let Some(sf) = &src.fonts else {
            return;
        };
        let df = self.acc.fonts.get_or_insert_with(FontSlots::default);
        if (bits & RunPropsMask::FONT_ASCII) != 0 {
            df.ascii = sf.ascii.clone();
            df.ascii_theme = sf.ascii_theme.clone();
        }
        if (bits & RunPropsMask::FONT_H_ANSI) != 0 {
            df.h_ansi = sf.h_ansi.clone();
            df.h_ansi_theme = sf.h_ansi_theme.clone();
        }
        if (bits & RunPropsMask::FONT_EAST_ASIA) != 0 {
            df.east_asia = sf.east_asia.clone();
            df.east_asia_theme = sf.east_asia_theme.clone();
        }
        if (bits & RunPropsMask::FONT_CS) != 0 {
            df.cs = sf.cs.clone();
            df.cs_theme = sf.cs_theme.clone();
        }
        if (bits & RunPropsMask::FONT_HINT) != 0 {
            df.hint = sf.hint.clone();
        }
    }

    fn apply_scalar_bits(&mut self, src: &RunProps, bits: u64) {
        if (bits & RunPropsMask::SIZE_HPS) != 0 {
            self.acc.size_hps = src.size_hps;
        }
        if (bits & RunPropsMask::SIZE_CS_HPS) != 0 {
            self.acc.size_cs_hps = src.size_cs_hps;
        }
        if (bits & RunPropsMask::COLOR) != 0 {
            self.acc.color_hex = src.color_hex.clone();
            self.acc.theme_color = src.theme_color.clone();
            self.acc.theme_tint = src.theme_tint;
            self.acc.theme_shade = src.theme_shade;
        }
        if (bits & RunPropsMask::UNDERLINE) != 0 {
            self.acc.underline = src.underline.clone();
        }
        if (bits & RunPropsMask::VERT_ALIGN) != 0 {
            self.acc.vert_align = src.vert_align;
        }
        if (bits & RunPropsMask::HIGHLIGHT) != 0 {
            self.acc.highlight = src.highlight.clone();
        }
        if (bits & RunPropsMask::SHADING) != 0 {
            self.acc.shading_fill_hex = src.shading_fill_hex.clone();
        }
        if (bits & RunPropsMask::CHAR_SPACING) != 0 {
            self.acc.char_spacing_twip = src.char_spacing_twip;
        }
        if (bits & RunPropsMask::CHAR_SCALE) != 0 {
            self.acc.char_scale_pct = src.char_scale_pct;
        }
    }
}

/// Top-down `O(1)` bitmask-pruned accumulator for `ParagraphProps` cascade resolution.
#[derive(Debug, Clone)]
pub struct MaskedParagraphAccumulator {
    acc: ParagraphProps,
    remaining: ParagraphPropsMask,
    resolved: ParagraphPropsMask,
    skipped_layers: u32,
    tab_layers: Vec<Vec<docx4_model::TabStopSpec>>,
}

impl Default for MaskedParagraphAccumulator {
    fn default() -> Self {
        Self::new()
    }
}

impl MaskedParagraphAccumulator {
    /// Creates an empty paragraph accumulator with all scalar cascade bits unresolved.
    pub fn new() -> Self {
        Self {
            acc: ParagraphProps::default(),
            remaining: ParagraphPropsMask::from_bits(ParagraphPropsMask::ALL_SCALAR_CASCADE),
            resolved: ParagraphPropsMask::empty(),
            skipped_layers: 0,
            tab_layers: Vec::new(),
        }
    }

    /// Returns remaining unresolved scalar paragraph property bits.
    #[inline]
    pub const fn remaining(&self) -> ParagraphPropsMask {
        self.remaining
    }

    /// Returns resolved paragraph property bits.
    #[inline]
    pub const fn resolved(&self) -> ParagraphPropsMask {
        self.resolved
    }

    /// Returns the count of layers skipped in `O(1)`.
    #[inline]
    pub const fn skipped_layers(&self) -> u32 {
        self.skipped_layers
    }

    /// Applies a lower-precedence paragraph layer strictly for unresolved bits and records tabs.
    pub fn apply_fallback_layer(&mut self, src: &ParagraphProps, src_mask: ParagraphPropsMask) {
        let has_tabs = src_mask.intersects(ParagraphPropsMask::from_bits(ParagraphPropsMask::TABS));
        let needed = src_mask.intersection(self.remaining);
        if needed.is_empty() && !has_tabs {
            self.skipped_layers += 1;
            return;
        }
        if has_tabs {
            self.tab_layers.push(src.tabs.clone());
            self.resolved.insert(ParagraphPropsMask::TABS);
        }
        let bits = needed.bits();
        if bits != 0 {
            self.apply_flow_bits(src, bits);
            self.apply_spacing_bits(src, bits);
            self.apply_border_bits(src, bits);
            self.apply_typography_bits(src, bits);
            self.remaining = self.remaining.difference(needed);
            self.resolved = self.resolved.union(needed);
        }
    }

    /// Finalizes tab-stop inheritance from lowest-to-highest layer and returns merged `ParagraphProps`.
    pub fn into_props(mut self) -> ParagraphProps {
        for layer_tabs in self.tab_layers.into_iter().rev() {
            for st in layer_tabs {
                self.acc.tabs.retain(|t| t.pos != st.pos);
                if st.kind != TabStopKind::Clear {
                    self.acc.tabs.push(st);
                }
            }
        }
        self.acc.tabs.sort_by_key(|t| t.pos.0);
        self.acc
    }

    fn apply_flow_bits(&mut self, src: &ParagraphProps, bits: u64) {
        if (bits & ParagraphPropsMask::KEEP_NEXT) != 0 {
            self.acc.keep_next = src.keep_next;
        }
        if (bits & ParagraphPropsMask::KEEP_LINES) != 0 {
            self.acc.keep_lines = src.keep_lines;
        }
        if (bits & ParagraphPropsMask::PAGE_BREAK_BEFORE) != 0 {
            self.acc.page_break_before = src.page_break_before;
        }
        if (bits & ParagraphPropsMask::WIDOW_CONTROL) != 0 {
            self.acc.widow_control = src.widow_control;
        }
        if (bits & ParagraphPropsMask::WORD_WRAP) != 0 {
            self.acc.word_wrap = src.word_wrap;
        }
        if (bits & ParagraphPropsMask::SNAP_TO_GRID) != 0 {
            self.acc.snap_to_grid = src.snap_to_grid;
        }
        if (bits & ParagraphPropsMask::CONTEXTUAL_SPACING) != 0 {
            self.acc.contextual_spacing = src.contextual_spacing;
        }
        if (bits & ParagraphPropsMask::NUM_ID) != 0 {
            self.acc.num_id = src.num_id;
        }
        if (bits & ParagraphPropsMask::NUM_ILVL) != 0 {
            self.acc.num_ilvl = src.num_ilvl;
        }
        if (bits & ParagraphPropsMask::OUTLINE_LVL) != 0 {
            self.acc.outline_lvl = src.outline_lvl;
        }
    }

    fn apply_spacing_bits(&mut self, src: &ParagraphProps, bits: u64) {
        if (bits & ParagraphPropsMask::SPACE_BEFORE) != 0 {
            self.acc.space_before = src.space_before;
        }
        if (bits & ParagraphPropsMask::SPACE_AFTER) != 0 {
            self.acc.space_after = src.space_after;
        }
        if (bits & ParagraphPropsMask::LINE_RULE) != 0 {
            self.acc.line_rule = src.line_rule;
        }
        if (bits & ParagraphPropsMask::LINE_SPACING_AUTO) != 0 {
            self.acc.line_spacing_auto = src.line_spacing_auto;
        }
        if (bits & ParagraphPropsMask::LINE_SPACING_TWIP) != 0 {
            self.acc.line_spacing_twip = src.line_spacing_twip;
        }
        if (bits & ParagraphPropsMask::INDENT_LEFT) != 0 {
            self.acc.indent_left = src.indent_left;
        }
        if (bits & ParagraphPropsMask::INDENT_RIGHT) != 0 {
            self.acc.indent_right = src.indent_right;
        }
        if (bits & ParagraphPropsMask::INDENT_FIRST_LINE) != 0 {
            self.acc.indent_first_line = src.indent_first_line;
        }
        if (bits & ParagraphPropsMask::INDENT_HANGING) != 0 {
            self.acc.indent_hanging = src.indent_hanging;
        }
        if (bits & ParagraphPropsMask::JUSTIFICATION) != 0 {
            self.acc.justification = src.justification;
        }
    }

    fn apply_border_bits(&mut self, src: &ParagraphProps, bits: u64) {
        if (bits & ParagraphPropsMask::ALL_BORDERS) == 0 {
            return;
        }
        let Some(sb) = &src.borders else {
            return;
        };
        let db = self
            .acc
            .borders
            .get_or_insert_with(ParagraphBorders::default);
        if (bits & ParagraphPropsMask::BORDER_TOP) != 0 {
            db.top = sb.top.clone();
        }
        if (bits & ParagraphPropsMask::BORDER_BOTTOM) != 0 {
            db.bottom = sb.bottom.clone();
        }
        if (bits & ParagraphPropsMask::BORDER_LEFT) != 0 {
            db.left = sb.left.clone();
        }
        if (bits & ParagraphPropsMask::BORDER_RIGHT) != 0 {
            db.right = sb.right.clone();
        }
        if (bits & ParagraphPropsMask::BORDER_BETWEEN) != 0 {
            db.between = sb.between.clone();
        }
        if (bits & ParagraphPropsMask::BORDER_BAR) != 0 {
            db.bar = sb.bar.clone();
        }
    }

    fn apply_typography_bits(&mut self, src: &ParagraphProps, bits: u64) {
        if (bits & ParagraphPropsMask::SHADING) != 0 {
            self.acc.shading_fill_hex = src.shading_fill_hex.clone();
        }
        if (bits & ParagraphPropsMask::FRAME_PR) != 0 {
            self.acc.frame_pr = src.frame_pr.clone();
        }
        if (bits & ParagraphPropsMask::SUPPRESS_LINE_NUMBERS) != 0 {
            self.acc.suppress_line_numbers = src.suppress_line_numbers;
        }
        if (bits & ParagraphPropsMask::SUPPRESS_AUTO_HYPHENS) != 0 {
            self.acc.suppress_auto_hyphens = src.suppress_auto_hyphens;
        }
        if (bits & ParagraphPropsMask::BIDI) != 0 {
            self.acc.bidi = src.bidi;
        }
        if (bits & ParagraphPropsMask::KINSOKU) != 0 {
            self.acc.kinsoku = src.kinsoku;
        }
        if (bits & ParagraphPropsMask::OVERFLOW_PUNCT) != 0 {
            self.acc.overflow_punct = src.overflow_punct;
        }
        if (bits & ParagraphPropsMask::TOP_LINE_PUNCT) != 0 {
            self.acc.top_line_punct = src.top_line_punct;
        }
        if (bits & ParagraphPropsMask::AUTO_SPACE_DE) != 0 {
            self.acc.auto_space_de = src.auto_space_de;
        }
        if (bits & ParagraphPropsMask::AUTO_SPACE_DN) != 0 {
            self.acc.auto_space_dn = src.auto_space_dn;
        }
    }
}

/// Synchronizes legacy boolean `Option<bool>` toggle fields on `RunProps` into `ToggleBitset16`.
#[inline]
pub(crate) fn sync_legacy_toggles_mask(r: &RunProps) -> ToggleBitset16 {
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
