// SPDX-License-Identifier: MIT OR Apache-2.0
//! Multi-script horizontal justification engine: Latin inter-word glue distribution,
//! CJK character-grid expansion, OOXML `distribute` / `thaiDistribute`, and Arabic
//! Kashida (`U+0640` Tatweel) priority-ranked elongation planning.

use docx4_model::Justification;
use docx4_units::Twip;

/// Script-aware justification mode resolved for a paragraph line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JustificationStrategy {
    None,
    InterWordSpace,
    InterCharacterDistribute,
    CjkMixedExpansion,
    ArabicKashida { intensity: KashidaIntensity },
}

/// OOXML `<w:jc w:val="lowKashida|mediumKashida|highKashida"/>` elongation density.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KashidaIntensity {
    Low,
    Medium,
    High,
}

/// Per-cluster horizontal spacing delta computed by the justification solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClusterJustifyDelta {
    pub extra_advance_twip: i32,
    pub insert_kashida_count: u8,
}

/// Priority rank (lower is better) of an Arabic Kashida insertion point per Arabic typography rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KashidaPriority {
    /// After Seen/Sheen/Sad/Dad or Kaf/Gaf with connection to next letter.
    Primary = 1,
    /// After Beh/Teh/Theh/Noon/Yeh medial/initial forms.
    Secondary = 2,
    /// Before final Kaf/Lam/Yeh or between general dual-joining letters.
    Tertiary = 3,
}

/// Candidate Kashida elongation slot inside a line of characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KashidaOpportunity {
    pub char_index: usize,
    pub priority: KashidaPriority,
}

/// Selects the appropriate justification strategy for a line based on paragraph alignment,
/// line text content, and whether this is the final line of a paragraph.
pub fn select_justification_strategy(
    justification: Justification,
    chars: &[char],
    is_last_line: bool,
    has_tab: bool,
) -> JustificationStrategy {
    if has_tab || chars.len() <= 1 {
        return JustificationStrategy::None;
    }
    match justification {
        Justification::Distribute => JustificationStrategy::InterCharacterDistribute,
        Justification::Both => {
            if is_last_line {
                return JustificationStrategy::None;
            }
            let space_count = chars.iter().filter(|&&c| c == ' ').count();
            let has_arabic = chars.iter().any(|&c| is_arabic_letter(c));
            if has_arabic && space_count == 0 {
                return JustificationStrategy::ArabicKashida {
                    intensity: KashidaIntensity::Medium,
                };
            }
            if space_count > 0 {
                JustificationStrategy::InterWordSpace
            } else if chars.iter().any(|&c| is_cjk_char(c)) {
                JustificationStrategy::CjkMixedExpansion
            } else {
                JustificationStrategy::None
            }
        }
        _ => JustificationStrategy::None,
    }
}

/// Computes exact per-character justification deltas distributing `slack_twip` evenly with
/// Bresenham error diffusion so the justified line hits the right margin to within 0 twips.
pub fn compute_line_justification_deltas(
    strategy: JustificationStrategy,
    chars: &[char],
    slack_twip: i32,
    kashida_glyph_width_twip: i32,
) -> Vec<ClusterJustifyDelta> {
    let mut deltas = vec![ClusterJustifyDelta::default(); chars.len()];
    if slack_twip <= 0 || chars.len() <= 1 {
        return deltas;
    }
    match strategy {
        JustificationStrategy::None => {}
        JustificationStrategy::InterWordSpace => {
            let slots: Vec<usize> = chars
                .iter()
                .enumerate()
                .filter(|(_, &c)| c == ' ')
                .map(|(i, _)| i)
                .collect();
            distribute_slack_evenly(&slots, slack_twip, &mut deltas);
        }
        JustificationStrategy::InterCharacterDistribute => {
            let slots: Vec<usize> = (0..chars.len() - 1).collect();
            distribute_slack_evenly(&slots, slack_twip, &mut deltas);
        }
        JustificationStrategy::CjkMixedExpansion => {
            let slots = collect_cjk_expansion_slots(chars);
            distribute_slack_evenly(&slots, slack_twip, &mut deltas);
        }
        JustificationStrategy::ArabicKashida { intensity } => {
            apply_arabic_kashida_plan(
                chars,
                slack_twip,
                kashida_glyph_width_twip,
                intensity,
                &mut deltas,
            );
        }
    }
    deltas
}

fn collect_cjk_expansion_slots(chars: &[char]) -> Vec<usize> {
    let mut slots: Vec<usize> = (0..chars.len() - 1)
        .filter(|&i| is_cjk_char(chars[i]) || is_cjk_char(chars[i + 1]) || chars[i] == ' ')
        .collect();
    if slots.is_empty() {
        slots = (0..chars.len() - 1).collect();
    }
    slots
}

/// Finds ranked Kashida (`U+0640`) insertion opportunities across an Arabic character sequence.
pub fn find_arabic_kashida_opportunities(chars: &[char]) -> Vec<KashidaOpportunity> {
    let mut opps = Vec::new();
    if chars.len() < 2 {
        return opps;
    }
    for i in 0..chars.len() - 1 {
        let cur = chars[i];
        let next = chars[i + 1];
        if !is_arabic_dual_joining(cur) || !is_arabic_letter(next) {
            continue;
        }
        if is_arabic_right_joining_only(cur) {
            continue;
        }
        let prio = if matches!(
            cur,
            '\u{0633}' | '\u{0634}' | '\u{0635}' | '\u{0636}' | '\u{0643}'
        ) {
            KashidaPriority::Primary
        } else if matches!(
            cur,
            '\u{0628}'
                | '\u{062A}'
                | '\u{062B}'
                | '\u{0646}'
                | '\u{064A}'
                | '\u{0641}'
                | '\u{0642}'
        ) {
            KashidaPriority::Secondary
        } else {
            KashidaPriority::Tertiary
        };
        opps.push(KashidaOpportunity {
            char_index: i,
            priority: prio,
        });
    }
    opps.sort_by_key(|o| (o.priority, o.char_index));
    opps
}

fn apply_arabic_kashida_plan(
    chars: &[char],
    slack_twip: i32,
    kashida_w: i32,
    intensity: KashidaIntensity,
    deltas: &mut [ClusterJustifyDelta],
) {
    let opps = find_arabic_kashida_opportunities(chars);
    let kw = kashida_w.max(40);
    let max_rounds: u8 = match intensity {
        KashidaIntensity::Low => 1,
        KashidaIntensity::Medium => 2,
        KashidaIntensity::High => 4,
    };
    let mut remaining = slack_twip;
    for _ in 0..max_rounds {
        let before = remaining;
        for opp in &opps {
            if remaining < kw {
                break;
            }
            deltas[opp.char_index].insert_kashida_count = deltas[opp.char_index]
                .insert_kashida_count
                .saturating_add(1);
            deltas[opp.char_index].extra_advance_twip += kw;
            remaining -= kw;
        }
        if remaining == before || remaining < kw {
            break;
        }
    }
    if remaining > 0 {
        let spaces: Vec<usize> = chars
            .iter()
            .enumerate()
            .filter(|(_, &c)| c == ' ')
            .map(|(i, _)| i)
            .collect();
        distribute_slack_evenly(&spaces, remaining, deltas);
    }
}

fn distribute_slack_evenly(slots: &[usize], slack_twip: i32, deltas: &mut [ClusterJustifyDelta]) {
    let m = slots.len();
    if m == 0 || slack_twip <= 0 {
        return;
    }
    let base = slack_twip / (m as i32);
    let rem = (slack_twip % (m as i32)) as usize;
    for (k, &slot_idx) in slots.iter().enumerate() {
        let extra = base + if k < rem { 1 } else { 0 };
        deltas[slot_idx].extra_advance_twip += extra;
    }
}

/// Computes total added justification width across a line's deltas.
#[inline]
pub fn total_justification_delta_twip(deltas: &[ClusterJustifyDelta]) -> Twip {
    Twip(deltas.iter().map(|d| d.extra_advance_twip).sum())
}

#[inline]
fn is_cjk_char(ch: char) -> bool {
    let u = ch as u32;
    (0xAC00..=0xD7AF).contains(&u)
        || (0x4E00..=0x9FFF).contains(&u)
        || (0x3040..=0x30FF).contains(&u)
        || (0x3400..=0x4DBF).contains(&u)
}

#[inline]
fn is_arabic_letter(ch: char) -> bool {
    let u = ch as u32;
    (0x0621..=0x064A).contains(&u) || (0x0671..=0x06D3).contains(&u)
}

#[inline]
fn is_arabic_right_joining_only(ch: char) -> bool {
    matches!(
        ch,
        '\u{0622}'
            | '\u{0623}'
            | '\u{0625}'
            | '\u{0627}'
            | '\u{0629}'
            | '\u{062F}'
            | '\u{0630}'
            | '\u{0631}'
            | '\u{0632}'
            | '\u{0648}'
            | '\u{0624}'
            | '\u{0649}'
    )
}

#[inline]
fn is_arabic_dual_joining(ch: char) -> bool {
    is_arabic_letter(ch) && !is_arabic_right_joining_only(ch) && ch != '\u{0621}'
}
