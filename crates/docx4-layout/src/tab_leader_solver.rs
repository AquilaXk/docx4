// SPDX-License-Identifier: MIT OR Apache-2.0
//! OOXML tab-stop inheritance, `<w:tab w:val="clear"/>` cancellation, hanging-indent implicit
//! tab stops, `Left`/`Center`/`Right`/`Decimal`/`Bar` alignment math, and leader glyph tiling.

use docx4_model::{TabLeaderKind, TabStopKind, TabStopSpec};
use docx4_units::Twip;

/// Resolved target produced by advancing a line pen across a `\t` character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedTabAdvance {
    pub tab_stop_pos: Twip,
    pub target_pen_x: Twip,
    pub advance_twip: Twip,
    pub kind: TabStopKind,
    pub leader: TabLeaderKind,
    pub is_implicit_hanging_stop: bool,
}

/// Merged, sorted, and clear-filtered paragraph tab-stop table ready for O(log T) lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTabTable {
    pub stops: Vec<TabStopSpec>,
    pub bar_positions: Vec<Twip>,
    pub default_tab_stop: Twip,
    pub hanging_indent_stop: Option<Twip>,
}

impl ResolvedTabTable {
    /// Builds a `ResolvedTabTable` by merging explicit paragraph/style stops, removing cleared
    /// positions, separating `Bar` vertical rules, and registering the ECMA-376 implicit hanging-indent
    /// tab stop at `indent_left` when `indent_hanging > 0`.
    pub fn build(
        raw_stops: &[TabStopSpec],
        default_tab_stop: Twip,
        indent_left: Twip,
        indent_hanging: Twip,
    ) -> Self {
        let mut cleared_positions: Vec<i32> = Vec::new();
        let mut active: Vec<TabStopSpec> = Vec::new();
        let mut bar_positions: Vec<Twip> = Vec::new();

        for ts in raw_stops {
            if ts.kind == TabStopKind::Clear {
                cleared_positions.push(ts.pos.0);
                active.retain(|existing| existing.pos.0 != ts.pos.0);
            } else if ts.kind == TabStopKind::Bar {
                if !bar_positions.contains(&ts.pos) {
                    bar_positions.push(ts.pos);
                }
            } else {
                active.retain(|existing| existing.pos.0 != ts.pos.0);
                active.push(ts.clone());
            }
        }
        active.sort_by_key(|t| t.pos.0);
        bar_positions.sort_by_key(|p| p.0);

        let hanging_stop = if indent_hanging.0 > 0
            && indent_left.0 > 0
            && !cleared_positions.contains(&indent_left.0)
        {
            Some(indent_left)
        } else {
            None
        };

        Self {
            stops: active,
            bar_positions,
            default_tab_stop: Twip(default_tab_stop.0.max(120)),
            hanging_indent_stop: hanging_stop,
        }
    }

    /// Resolves the next tab stop strictly to the right of `current_x` and computes the exact
    /// advance for a following text segment of width `following_segment_w` (and optional
    /// decimal-point offset `decimal_prefix_w` for `TabStopKind::Decimal`).
    pub fn resolve_next(
        &self,
        current_x: Twip,
        following_segment_w: Twip,
        decimal_prefix_w: Option<Twip>,
    ) -> ResolvedTabAdvance {
        let (stop_pos, kind, leader, is_hanging) = self.find_next_stop(current_x);
        let target_x = match kind {
            TabStopKind::Center => Twip(stop_pos.0 - following_segment_w.0 / 2),
            TabStopKind::Right => Twip(stop_pos.0 - following_segment_w.0),
            TabStopKind::Decimal => {
                Twip(stop_pos.0 - decimal_prefix_w.unwrap_or(following_segment_w).0)
            }
            _ => stop_pos,
        };
        let adv = Twip((target_x.0 - current_x.0).max(40));
        ResolvedTabAdvance {
            tab_stop_pos: stop_pos,
            target_pen_x: Twip(current_x.0 + adv.0),
            advance_twip: adv,
            kind,
            leader,
            is_implicit_hanging_stop: is_hanging,
        }
    }

    fn find_next_stop(&self, current_x: Twip) -> (Twip, TabStopKind, TabLeaderKind, bool) {
        let explicit = self.stops.iter().find(|ts| ts.pos.0 > current_x.0).cloned();
        let hanging = self.hanging_indent_stop.filter(|&hs| hs.0 > current_x.0);
        match (explicit, hanging) {
            (Some(ex), Some(hs)) if hs.0 < ex.pos.0 => {
                (hs, TabStopKind::Left, TabLeaderKind::None, true)
            }
            (Some(ex), _) => (ex.pos, ex.kind, ex.leader, false),
            (None, Some(hs)) => (hs, TabStopKind::Left, TabLeaderKind::None, true),
            (None, None) => {
                let step = self.default_tab_stop.0;
                let next_pos = if current_x.0 < 0 {
                    0
                } else {
                    ((current_x.0 / step) + 1) * step
                };
                (
                    Twip(next_pos),
                    TabStopKind::Left,
                    TabLeaderKind::None,
                    false,
                )
            }
        }
    }
}

/// Maps `TabLeaderKind` to its repeating leader glyph character, if any.
#[inline]
pub(crate) fn leader_glyph_for_kind(leader: TabLeaderKind) -> Option<char> {
    match leader {
        TabLeaderKind::None => None,
        TabLeaderKind::Dot => Some('.'),
        TabLeaderKind::Hyphen => Some('-'),
        TabLeaderKind::Underscore | TabLeaderKind::Heavy => Some('_'),
        TabLeaderKind::MiddleDot => Some('\u{00B7}'),
    }
}

/// Generates a repeated leader string filling `span_twip` given single-glyph advance `glyph_adv_twip`.
pub fn build_tab_leader_string(
    leader: TabLeaderKind,
    span_twip: Twip,
    glyph_adv_twip: Twip,
) -> Option<String> {
    let ch = leader_glyph_for_kind(leader)?;
    let usable = span_twip.0 - 40;
    if usable <= 0 {
        return None;
    }
    let step = glyph_adv_twip.0.max(30);
    let count = ((usable / step) as usize).clamp(1, 256);
    let mut s = String::with_capacity(count * ch.len_utf8());
    for _ in 0..count {
        s.push(ch);
    }
    Some(s)
}
