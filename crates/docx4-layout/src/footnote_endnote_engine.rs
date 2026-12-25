// SPDX-License-Identifier: MIT OR Apache-2.0
//! Footnote and endnote page-splitting engine: iterative body-vs-footnote reservation,
//! multi-page footnote continuation with standard 2-inch vs full-width continuation separators,
//! numbering restart policies, and `ListCounterFormat` marker formatting.

use docx4_units::Twip;

use crate::footnote_flow::{
    paginate_body_with_split_footnotes, FootnoteInputBlock, PageFootnoteAllocation,
};
use crate::list_counter_formats::{format_list_counter, ListCounterFormat};

/// Numbering restart scope for footnotes and endnotes (`w:numRestart`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoteRestartPolicy {
    #[default]
    Continuous,
    EachSection,
    EachPage,
}

impl NoteRestartPolicy {
    /// Parses OOXML `w:numRestart` value.
    pub fn from_ooxml(val: &str) -> Self {
        match val {
            "eachSect" => Self::EachSection,
            "eachPage" => Self::EachPage,
            _ => Self::Continuous,
        }
    }
}

/// Separator kind painted above the footnote zone at the bottom of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FootnoteSeparatorKind {
    /// Standard 2-inch (2880 twip) horizontal rule for new footnotes.
    StandardShortRule,
    /// Full column-width horizontal rule for a footnote continued from the previous page.
    FullWidthContinuationRule,
}

/// Running state tracking footnotes that overflow across consecutive pages.
#[derive(Debug, Clone, Default)]
pub struct FootnoteOverflowTracker {
    pub pending_note_id: Option<i32>,
    pub pending_line_offset: usize,
    pub next_counter_value: i32,
    pub restart_policy: NoteRestartPolicy,
    pub counter_format: Option<ListCounterFormat>,
}

impl FootnoteOverflowTracker {
    /// Creates a new tracker starting at counter value `start_val` (typically 1).
    pub fn new(start_val: i32, restart: NoteRestartPolicy, fmt: ListCounterFormat) -> Self {
        Self {
            pending_note_id: None,
            pending_line_offset: 0,
            next_counter_value: start_val.max(1),
            restart_policy: restart,
            counter_format: Some(fmt),
        }
    }

    /// Formats the next footnote marker string and advances the counter.
    pub fn next_marker_label(&mut self) -> String {
        let val = self.next_counter_value.max(1);
        self.next_counter_value = val + 1;
        let fmt = self.counter_format.unwrap_or(ListCounterFormat::Decimal);
        format_list_counter(fmt, val)
    }

    /// Formats an endnote marker string (defaults to lower Roman per ECMA-376 defaults).
    pub fn format_endnote_marker(ordinal_1based: i32, fmt: Option<ListCounterFormat>) -> String {
        let resolved = fmt.unwrap_or(ListCounterFormat::LowerRoman);
        format_list_counter(resolved, ordinal_1based.max(1))
    }

    /// Notifies the tracker of a page boundary so `EachPage` counters reset.
    pub fn on_page_advance(&mut self) {
        if self.restart_policy == NoteRestartPolicy::EachPage {
            self.next_counter_value = 1;
        }
    }

    /// Notifies the tracker of a section boundary so `EachSection` counters reset.
    pub fn on_section_advance(&mut self) {
        if self.restart_policy == NoteRestartPolicy::EachSection {
            self.next_counter_value = 1;
        }
    }

    /// Returns whether the current page starts with a continued footnote from the previous page.
    #[inline]
    pub(crate) fn has_continuation(&self) -> bool {
        self.pending_note_id.is_some()
    }

    /// Returns the appropriate separator rule kind for the current page's footnote zone.
    #[inline]
    pub fn separator_kind(&self) -> FootnoteSeparatorKind {
        if self.has_continuation() {
            FootnoteSeparatorKind::FullWidthContinuationRule
        } else {
            FootnoteSeparatorKind::StandardShortRule
        }
    }
}

/// Computes the separator line width in twips for a footnote zone.
#[inline]
pub fn compute_separator_width_twip(kind: FootnoteSeparatorKind, column_width: Twip) -> Twip {
    match kind {
        FootnoteSeparatorKind::StandardShortRule => Twip(2880.min(column_width.0)),
        FootnoteSeparatorKind::FullWidthContinuationRule => column_width,
    }
}

/// Result of splitting a single page's footnote list when total footnote height exceeds budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnotePageSplitPlan {
    /// `(note_id, start_line, end_line_exclusive)` rendered on the current page.
    pub current_page_slices: Vec<(i32, usize, usize)>,
    /// `(note_id, start_line, end_line_exclusive)` deferred to the next page.
    pub overflow_slices: Vec<(i32, usize, usize)>,
    /// Total vertical height consumed on the current page including separator rule.
    pub consumed_height_twip: Twip,
    /// Separator kind to paint above the current page's footnote zone.
    pub separator_kind: FootnoteSeparatorKind,
}

/// Plans footnote line placement on the current page given per-note line heights and maximum
/// footnote budget, splitting an overflowing footnote across pages cleanly.
pub fn split_footnotes_for_page_budget(
    notes: &[(i32, Vec<Twip>)],
    max_budget_twip: Twip,
    separator_h: Twip,
    is_continuation_page: bool,
) -> FootnotePageSplitPlan {
    let sep_kind = if is_continuation_page {
        FootnoteSeparatorKind::FullWidthContinuationRule
    } else {
        FootnoteSeparatorKind::StandardShortRule
    };
    if notes.is_empty() {
        return FootnotePageSplitPlan {
            current_page_slices: Vec::new(),
            overflow_slices: Vec::new(),
            consumed_height_twip: Twip::ZERO,
            separator_kind: sep_kind,
        };
    }
    let budget = max_budget_twip.0.max(separator_h.0 + 200);
    let (current, overflow, used) = pack_footnote_slices(notes, budget, separator_h.0);
    FootnotePageSplitPlan {
        current_page_slices: current,
        overflow_slices: overflow,
        consumed_height_twip: Twip(used),
        separator_kind: sep_kind,
    }
}

type FootnoteSliceSpan = (i32, usize, usize);
type PackedFootnoteSlices = (Vec<FootnoteSliceSpan>, Vec<FootnoteSliceSpan>, i32);

fn pack_footnote_slices(
    notes: &[(i32, Vec<Twip>)],
    budget: i32,
    init_used: i32,
) -> PackedFootnoteSlices {
    let mut used = init_used;
    let mut current = Vec::new();
    let mut overflow = Vec::new();
    let mut overflowing = false;
    for (nid, line_hs) in notes {
        if line_hs.is_empty() {
            continue;
        }
        if overflowing {
            overflow.push((*nid, 0, line_hs.len()));
            continue;
        }
        let mut fit = 0usize;
        for &lh in line_hs {
            if used + lh.0 <= budget || (current.is_empty() && fit == 0) {
                used += lh.0;
                fit += 1;
            } else {
                break;
            }
        }
        if fit > 0 {
            current.push((*nid, 0, fit));
        }
        if fit < line_hs.len() {
            overflow.push((*nid, fit, line_hs.len()));
            overflowing = true;
        }
    }
    (current, overflow, used)
}

/// Solves simultaneous body-line and footnote pagination across pages using fixed-point
/// convergence via `footnote_flow::paginate_body_with_split_footnotes`.
pub fn solve_coupled_body_and_footnotes(
    body_line_heights: &[Twip],
    footnotes: &[FootnoteInputBlock],
    printable_height: Twip,
) -> Vec<PageFootnoteAllocation> {
    paginate_body_with_split_footnotes(
        body_line_heights,
        footnotes,
        printable_height,
        Twip(120),
        Twip(220),
    )
}

/// Computes iterative reserved footnote height for a single page so adding new footnotes
/// never causes body/footnote oscillation beyond `max_fraction_pct` of the page height.
pub fn compute_capped_footnote_reservation(
    existing_reserved: Twip,
    newly_measured: Twip,
    printable_height: Twip,
    max_fraction_pct: i32,
) -> Twip {
    let pct = max_fraction_pct.clamp(25, 80);
    let cap = ((printable_height.0 as i64) * (pct as i64) / 100) as i32;
    let sum = existing_reserved.0.saturating_add(newly_measured.0);
    Twip(sum.min(cap.max(360)))
}
