// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full Unicode Bidirectional Algorithm (`UAX #9`) with isolating run sequences (BD13/X10),
//! canonical paired brackets (N0), full L1-L4 line reordering, invariant verification, and trace diagnostics.

use std::ops::Range;

use crate::bidi_data::{bidi_class_of, bidi_mirror_char, BidiClass};
use crate::bidi_uax9::{BidiVisualRun, ParagraphDirection, MAX_BIDI_DEPTH};

/// Maximum nesting depth for the UAX #9 N0 paired bracket stack.
pub const MAX_BRACKET_STACK_DEPTH: usize = 63;

/// Phase marker recorded in [`BidiTraceStep`] for diagnostic inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BidiPhase {
    ParagraphLevel,
    ExplicitLevels,
    IsolatingRunSequence,
    WeakTypes,
    PairedBrackets,
    NeutralTypes,
    ImplicitLevels,
    LineReset,
    VisualReorder,
}

/// Single diagnostic snapshot produced during full UAX #9 resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiTraceStep {
    pub phase: BidiPhase,
    pub rule: &'static str,
    pub start_idx: usize,
    pub end_idx: usize,
    pub detail: String,
}

/// Diagnostic trace emitted alongside [`BidiFullResult`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BidiTrace {
    pub steps: Vec<BidiTraceStep>,
}

impl BidiTrace {
    /// Appends a diagnostic trace entry.
    pub fn record(
        &mut self,
        phase: BidiPhase,
        rule: &'static str,
        start_idx: usize,
        end_idx: usize,
        detail: String,
    ) {
        self.steps.push(BidiTraceStep {
            phase,
            rule,
            start_idx,
            end_idx,
            detail,
        });
    }
}

/// An isolating run sequence as defined by UAX #9 BD13 and X10.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsolatingRunSequence {
    pub indices: Vec<usize>,
    pub level: u8,
    pub sos: BidiClass,
    pub eos: BidiClass,
}

/// A matched pair of brackets located inside an isolating run sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BracketPair {
    pub open_seq_pos: usize,
    pub close_seq_pos: usize,
    pub open_char_idx: usize,
    pub close_char_idx: usize,
}

/// Complete output of full UAX #9 paragraph bidirectional analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiFullResult {
    pub base_level: u8,
    pub chars: Vec<char>,
    pub original_classes: Vec<BidiClass>,
    pub resolved_classes: Vec<BidiClass>,
    pub levels: Vec<u8>,
    pub isolate_pairs: Vec<Option<usize>>,
    pub isolating_run_sequences: Vec<IsolatingRunSequence>,
    pub bracket_pairs: Vec<BracketPair>,
    pub trace: BidiTrace,
}

/// Reordered visual representation of a line slice after rules L1-L4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReorderedLine {
    pub runs: Vec<BidiVisualRun>,
    pub visual_indices: Vec<usize>,
    pub visual_levels: Vec<u8>,
    pub mirrored_positions: Vec<usize>,
    pub visual_text: String,
}

#[derive(Clone, Copy)]
struct ExplicitStatus {
    level: u8,
    override_cls: Option<BidiClass>,
    is_isolate: bool,
}

struct ExplicitState {
    stack: Vec<ExplicitStatus>,
    overflow_isolate_count: u32,
    overflow_embedding_count: u32,
    valid_isolate_count: u32,
}

impl ExplicitState {
    fn new(base_level: u8) -> Self {
        Self {
            stack: vec![ExplicitStatus {
                level: base_level,
                override_cls: None,
                is_isolate: false,
            }],
            overflow_isolate_count: 0,
            overflow_embedding_count: 0,
            valid_isolate_count: 0,
        }
    }

    fn top(&self) -> ExplicitStatus {
        self.stack.last().copied().unwrap_or(ExplicitStatus {
            level: 0,
            override_cls: None,
            is_isolate: false,
        })
    }

    fn reset(&mut self) {
        self.stack.truncate(1);
        self.overflow_isolate_count = 0;
        self.overflow_embedding_count = 0;
        self.valid_isolate_count = 0;
    }
}

/// Resolves a paragraph using full UAX #9 rules and records a diagnostic trace.
pub fn resolve_bidi_with_trace(text: &str, dir: ParagraphDirection) -> BidiFullResult {
    let chars: Vec<char> = text.chars().collect();
    let original_classes: Vec<BidiClass> = chars.iter().map(|&c| bidi_class_of(c)).collect();
    let mut trace = BidiTrace::default();
    let base_level = determine_base_level(&original_classes, dir, &mut trace);
    if chars.is_empty() {
        return BidiFullResult {
            base_level,
            chars,
            original_classes,
            resolved_classes: Vec::new(),
            levels: Vec::new(),
            isolate_pairs: Vec::new(),
            isolating_run_sequences: Vec::new(),
            bracket_pairs: Vec::new(),
            trace,
        };
    }
    let isolate_pairs = compute_isolate_pairs(&original_classes);
    let mut resolved_classes = original_classes.clone();
    let mut levels = vec![base_level; chars.len()];
    apply_explicit_rules_x1_x8(
        &original_classes,
        &mut resolved_classes,
        &mut levels,
        base_level,
        &mut trace,
    );
    let isolating_run_sequences = build_isolating_run_sequences(
        &original_classes,
        &levels,
        &isolate_pairs,
        base_level,
        &mut trace,
    );
    let mut bracket_pairs = Vec::new();
    for seq in &isolating_run_sequences {
        bracket_pairs.extend(resolve_sequence_w_n(
            &chars,
            &mut resolved_classes,
            seq,
            &mut trace,
        ));
    }
    apply_implicit_rules_i1_i2(
        &original_classes,
        &resolved_classes,
        &mut levels,
        &mut trace,
    );
    BidiFullResult {
        base_level,
        chars,
        original_classes,
        resolved_classes,
        levels,
        isolate_pairs,
        isolating_run_sequences,
        bracket_pairs,
        trace,
    }
}

fn determine_base_level(
    classes: &[BidiClass],
    dir: ParagraphDirection,
    trace: &mut BidiTrace,
) -> u8 {
    let level = match dir {
        ParagraphDirection::LeftToRight => 0,
        ParagraphDirection::RightToLeft => 1,
        ParagraphDirection::Auto => first_strong_direction(classes, 0, classes.len()),
    };
    trace.record(
        BidiPhase::ParagraphLevel,
        "P2-P3",
        0,
        classes.len(),
        format!("base_level={level}"),
    );
    level
}

/// Implements UAX #9 P2/P3 first-strong lookup, skipping over nested isolate scopes.
pub fn first_strong_direction(classes: &[BidiClass], start: usize, end: usize) -> u8 {
    let limit = end.min(classes.len());
    let mut depth: u32 = 0;
    for &bc in classes.get(start..limit).unwrap_or(&[]) {
        if bc.is_isolate_initiator() {
            depth += 1;
        } else if bc == BidiClass::PDI {
            if depth == 0 {
                return 0;
            }
            depth -= 1;
        } else if depth == 0 {
            if bc == BidiClass::L {
                return 0;
            }
            if matches!(bc, BidiClass::R | BidiClass::AL) {
                return 1;
            }
        }
    }
    0
}

/// Computes BD9 matching isolate initiator / PDI index pairs.
pub fn compute_isolate_pairs(classes: &[BidiClass]) -> Vec<Option<usize>> {
    let mut pairs = vec![None; classes.len()];
    let mut open_stack: Vec<usize> = Vec::new();
    for (idx, &bc) in classes.iter().enumerate() {
        if bc.is_isolate_initiator() {
            open_stack.push(idx);
        } else if bc == BidiClass::PDI {
            if let Some(open_idx) = open_stack.pop() {
                pairs[open_idx] = Some(idx);
                pairs[idx] = Some(open_idx);
            }
        } else if bc == BidiClass::B {
            open_stack.clear();
        }
    }
    pairs
}

fn apply_explicit_rules_x1_x8(
    original: &[BidiClass],
    classes: &mut [BidiClass],
    levels: &mut [u8],
    base_level: u8,
    trace: &mut BidiTrace,
) {
    let mut state = ExplicitState::new(base_level);
    for (i, &bc) in original.iter().enumerate() {
        match bc {
            BidiClass::RLE | BidiClass::RLO => {
                handle_embedding(&mut state, classes, levels, i, bc, true)
            }
            BidiClass::LRE | BidiClass::LRO => {
                handle_embedding(&mut state, classes, levels, i, bc, false)
            }
            BidiClass::RLI | BidiClass::LRI | BidiClass::FSI => {
                handle_isolate_init(&mut state, original, classes, levels, i, bc)
            }
            BidiClass::PDI => handle_pdi(&mut state, classes, levels, i),
            BidiClass::PDF => handle_pdf(&mut state, classes, levels, i),
            BidiClass::B => {
                levels[i] = base_level;
                state.reset();
            }
            BidiClass::BN => levels[i] = state.top().level,
            _ => {
                let top = state.top();
                levels[i] = top.level;
                if let Some(ov) = top.override_cls {
                    classes[i] = ov;
                }
            }
        }
    }
    let max_lvl = levels.iter().copied().max().unwrap_or(0);
    trace.record(
        BidiPhase::ExplicitLevels,
        "X1-X8",
        0,
        original.len(),
        format!("max_explicit={max_lvl}"),
    );
}

fn handle_embedding(
    state: &mut ExplicitState,
    classes: &mut [BidiClass],
    levels: &mut [u8],
    idx: usize,
    bc: BidiClass,
    is_rtl: bool,
) {
    let cur = state.top();
    levels[idx] = cur.level;
    let (next_lvl, cap, ov) = if is_rtl {
        (
            (cur.level + 1) | 1,
            MAX_BIDI_DEPTH,
            if bc == BidiClass::RLO {
                Some(BidiClass::R)
            } else {
                None
            },
        )
    } else {
        (
            (cur.level + 2) & !1,
            MAX_BIDI_DEPTH - 1,
            if bc == BidiClass::LRO {
                Some(BidiClass::L)
            } else {
                None
            },
        )
    };
    if next_lvl <= cap && state.overflow_isolate_count == 0 && state.overflow_embedding_count == 0 {
        state.stack.push(ExplicitStatus {
            level: next_lvl,
            override_cls: ov,
            is_isolate: false,
        });
    } else if state.overflow_isolate_count == 0 {
        state.overflow_embedding_count += 1;
    }
    classes[idx] = BidiClass::BN;
}

fn handle_isolate_init(
    state: &mut ExplicitState,
    original: &[BidiClass],
    classes: &mut [BidiClass],
    levels: &mut [u8],
    idx: usize,
    bc: BidiClass,
) {
    let cur = state.top();
    levels[idx] = cur.level;
    if let Some(ov) = cur.override_cls {
        classes[idx] = ov;
    }
    let want_rtl = match bc {
        BidiClass::RLI => true,
        BidiClass::LRI => false,
        BidiClass::FSI => first_strong_direction(original, idx + 1, original.len()) == 1,
        _ => false,
    };
    let next_lvl = if want_rtl {
        (cur.level + 1) | 1
    } else {
        (cur.level + 2) & !1
    };
    if next_lvl <= MAX_BIDI_DEPTH
        && state.overflow_isolate_count == 0
        && state.overflow_embedding_count == 0
    {
        state.valid_isolate_count += 1;
        state.stack.push(ExplicitStatus {
            level: next_lvl,
            override_cls: None,
            is_isolate: true,
        });
    } else {
        state.overflow_isolate_count += 1;
    }
}

fn handle_pdi(state: &mut ExplicitState, classes: &mut [BidiClass], levels: &mut [u8], idx: usize) {
    if state.overflow_isolate_count > 0 {
        state.overflow_isolate_count -= 1;
    } else if state.valid_isolate_count > 0 {
        state.overflow_embedding_count = 0;
        while state.stack.len() > 1 && !state.top().is_isolate {
            state.stack.pop();
        }
        if state.stack.len() > 1 {
            state.stack.pop();
        }
        state.valid_isolate_count -= 1;
    }
    let top = state.top();
    levels[idx] = top.level;
    if let Some(ov) = top.override_cls {
        classes[idx] = ov;
    }
}

fn handle_pdf(state: &mut ExplicitState, classes: &mut [BidiClass], levels: &mut [u8], idx: usize) {
    let cur = state.top();
    levels[idx] = cur.level;
    if state.overflow_isolate_count == 0 {
        if state.overflow_embedding_count > 0 {
            state.overflow_embedding_count -= 1;
        } else if state.stack.len() > 1 && !cur.is_isolate {
            state.stack.pop();
        }
    }
    classes[idx] = BidiClass::BN;
}

struct LevelRun {
    level: u8,
    indices: Vec<usize>,
}

fn collect_level_runs(original: &[BidiClass], levels: &[u8]) -> Vec<LevelRun> {
    let mut runs = Vec::new();
    let mut i = 0usize;
    while i < original.len() {
        if original[i].is_removed_by_x9() {
            i += 1;
            continue;
        }
        let level = levels[i];
        let mut indices = vec![i];
        i += 1;
        while i < original.len() {
            if original[i].is_removed_by_x9() {
                i += 1;
                continue;
            }
            if levels[i] != level {
                break;
            }
            indices.push(i);
            i += 1;
        }
        runs.push(LevelRun { level, indices });
    }
    runs
}

struct SeqBuildCtx<'a> {
    level_runs: &'a [LevelRun],
    run_by_start: &'a [Option<usize>],
    original: &'a [BidiClass],
    levels: &'a [u8],
    isolate_pairs: &'a [Option<usize>],
    base_level: u8,
}

fn build_isolating_run_sequences(
    original: &[BidiClass],
    levels: &[u8],
    isolate_pairs: &[Option<usize>],
    base_level: u8,
    trace: &mut BidiTrace,
) -> Vec<IsolatingRunSequence> {
    let level_runs = collect_level_runs(original, levels);
    let mut run_by_start = vec![None; original.len()];
    for (run_idx, run) in level_runs.iter().enumerate() {
        if let Some(&first_idx) = run.indices.first() {
            run_by_start[first_idx] = Some(run_idx);
        }
    }
    let ctx = SeqBuildCtx {
        level_runs: &level_runs,
        run_by_start: &run_by_start,
        original,
        levels,
        isolate_pairs,
        base_level,
    };
    let mut visited = vec![false; level_runs.len()];
    let mut sequences = Vec::new();
    for pass in 0..2 {
        for run_idx in 0..level_runs.len() {
            let first = level_runs[run_idx].indices.first().copied().unwrap_or(0);
            if visited[run_idx]
                || (pass == 0
                    && original[first] == BidiClass::PDI
                    && isolate_pairs[first].is_some())
            {
                continue;
            }
            let seq = assemble_single_sequence(&ctx, run_idx, &mut visited);
            let s0 = seq.indices.first().copied().unwrap_or(0);
            let s1 = seq.indices.last().copied().map(|v| v + 1).unwrap_or(0);
            trace.record(
                BidiPhase::IsolatingRunSequence,
                "X10",
                s0,
                s1,
                format!("len={},lvl={}", seq.indices.len(), seq.level),
            );
            sequences.push(seq);
        }
    }
    sequences
}

fn assemble_single_sequence(
    ctx: &SeqBuildCtx<'_>,
    start_run: usize,
    visited: &mut [bool],
) -> IsolatingRunSequence {
    let level = ctx.level_runs[start_run].level;
    let mut indices = Vec::new();
    let mut cur_run = start_run;
    loop {
        visited[cur_run] = true;
        indices.extend_from_slice(&ctx.level_runs[cur_run].indices);
        let Some(&last_idx) = ctx.level_runs[cur_run].indices.last() else {
            break;
        };
        if !ctx.original[last_idx].is_isolate_initiator() {
            break;
        }
        let next_run = ctx
            .isolate_pairs
            .get(last_idx)
            .copied()
            .flatten()
            .and_then(|pdi| ctx.run_by_start.get(pdi).copied().flatten());
        match next_run {
            Some(nr) if !visited[nr] && ctx.level_runs[nr].level == level => cur_run = nr,
            _ => break,
        }
    }
    let first_idx = indices.first().copied().unwrap_or(0);
    let last_idx = indices.last().copied().unwrap_or(0);
    let prev_lvl = (0..first_idx)
        .rev()
        .find(|&p| !ctx.original[p].is_removed_by_x9())
        .map(|p| ctx.levels[p])
        .unwrap_or(ctx.base_level);
    let next_lvl =
        if ctx.original[last_idx].is_isolate_initiator() && ctx.isolate_pairs[last_idx].is_none() {
            ctx.base_level
        } else {
            (last_idx + 1..ctx.original.len())
                .find(|&p| !ctx.original[p].is_removed_by_x9())
                .map(|p| ctx.levels[p])
                .unwrap_or(ctx.base_level)
        };
    IsolatingRunSequence {
        indices,
        level,
        sos: dir_from_level(prev_lvl.max(level)),
        eos: dir_from_level(next_lvl.max(level)),
    }
}

fn dir_from_level(level: u8) -> BidiClass {
    if (level & 1) == 1 {
        BidiClass::R
    } else {
        BidiClass::L
    }
}

fn resolve_sequence_w_n(
    chars: &[char],
    classes: &mut [BidiClass],
    seq: &IsolatingRunSequence,
    trace: &mut BidiTrace,
) -> Vec<BracketPair> {
    let mut local: Vec<BidiClass> = seq.indices.iter().map(|&i| classes[i]).collect();
    apply_weak_w1_w3(&mut local, seq.sos);
    apply_weak_w4_w6(&mut local);
    apply_weak_w7(&mut local, seq.sos);
    let s0 = seq.indices.first().copied().unwrap_or(0);
    let s1 = seq.indices.last().copied().map(|v| v + 1).unwrap_or(0);
    trace.record(
        BidiPhase::WeakTypes,
        "W1-W7",
        s0,
        s1,
        format!("len={}", local.len()),
    );
    let pairs = apply_paired_brackets_n0(chars, &seq.indices, &mut local, seq.level, seq.sos);
    if !pairs.is_empty() {
        trace.record(
            BidiPhase::PairedBrackets,
            "N0",
            s0,
            s1,
            format!("pairs={}", pairs.len()),
        );
    }
    apply_neutrals_n1_n2(&mut local, seq.level, seq.sos, seq.eos);
    trace.record(
        BidiPhase::NeutralTypes,
        "N1-N2",
        s0,
        s1,
        format!("level={}", seq.level),
    );
    for (&orig_idx, &resolved) in seq.indices.iter().zip(local.iter()) {
        classes[orig_idx] = resolved;
    }
    pairs
}

fn apply_weak_w1_w3(local: &mut [BidiClass], sos: BidiClass) {
    let mut prev = sos;
    for slot in local.iter_mut() {
        if *slot == BidiClass::NSM {
            *slot = if prev.is_isolate_initiator() || prev == BidiClass::PDI {
                BidiClass::ON
            } else {
                prev
            };
        }
        prev = *slot;
    }
    let mut last_strong = sos;
    for slot in local.iter_mut() {
        match *slot {
            BidiClass::L | BidiClass::R | BidiClass::AL => last_strong = *slot,
            BidiClass::EN if last_strong == BidiClass::AL => *slot = BidiClass::AN,
            _ => {}
        }
    }
    for slot in local.iter_mut() {
        if *slot == BidiClass::AL {
            *slot = BidiClass::R;
        }
    }
}

fn apply_weak_w4_w6(local: &mut [BidiClass]) {
    let len = local.len();
    for i in 1..len.saturating_sub(1) {
        if local[i] == BidiClass::ES
            && local[i - 1] == BidiClass::EN
            && local[i + 1] == BidiClass::EN
        {
            local[i] = BidiClass::EN;
        } else if local[i] == BidiClass::CS {
            if local[i - 1] == BidiClass::EN && local[i + 1] == BidiClass::EN {
                local[i] = BidiClass::EN;
            } else if local[i - 1] == BidiClass::AN && local[i + 1] == BidiClass::AN {
                local[i] = BidiClass::AN;
            }
        }
    }
    let mut i = 0usize;
    while i < len {
        if local[i] == BidiClass::ET {
            let mut j = i + 1;
            while j < len && local[j] == BidiClass::ET {
                j += 1;
            }
            let touches_en =
                (i > 0 && local[i - 1] == BidiClass::EN) || (j < len && local[j] == BidiClass::EN);
            if touches_en {
                for slot in &mut local[i..j] {
                    *slot = BidiClass::EN;
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    for slot in local.iter_mut() {
        if matches!(*slot, BidiClass::ES | BidiClass::ET | BidiClass::CS) {
            *slot = BidiClass::ON;
        }
    }
}

fn apply_weak_w7(local: &mut [BidiClass], sos: BidiClass) {
    let mut last_strong = sos;
    for slot in local.iter_mut() {
        match *slot {
            BidiClass::L | BidiClass::R => last_strong = *slot,
            BidiClass::EN if last_strong == BidiClass::L => *slot = BidiClass::L,
            _ => {}
        }
    }
}

/// Canonical bracket normalization defined by UAX #9 N0 (`U+2329`/`U+232A` <-> `U+3008`/`U+3009`).
pub fn canonical_bracket_char(ch: char) -> char {
    match ch {
        '\u{2329}' => '\u{3008}',
        '\u{232A}' => '\u{3009}',
        _ => ch,
    }
}

const N0_BRACKET_PAIRS: &[(char, char)] = &[
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('\u{0F3A}', '\u{0F3B}'),
    ('\u{0F3C}', '\u{0F3D}'),
    ('\u{169B}', '\u{169C}'),
    ('\u{2045}', '\u{2046}'),
    ('\u{207D}', '\u{207E}'),
    ('\u{208D}', '\u{208E}'),
    ('\u{2768}', '\u{2769}'),
    ('\u{276A}', '\u{276B}'),
    ('\u{276C}', '\u{276D}'),
    ('\u{276E}', '\u{276F}'),
    ('\u{2770}', '\u{2771}'),
    ('\u{2772}', '\u{2773}'),
    ('\u{2774}', '\u{2775}'),
    ('\u{27C5}', '\u{27C6}'),
    ('\u{27E6}', '\u{27E7}'),
    ('\u{27E8}', '\u{27E9}'),
    ('\u{27EA}', '\u{27EB}'),
    ('\u{27EC}', '\u{27ED}'),
    ('\u{27EE}', '\u{27EF}'),
    ('\u{2983}', '\u{2984}'),
    ('\u{2985}', '\u{2986}'),
    ('\u{2987}', '\u{2988}'),
    ('\u{2989}', '\u{298A}'),
    ('\u{298B}', '\u{298C}'),
    ('\u{298D}', '\u{2990}'),
    ('\u{298F}', '\u{298E}'),
    ('\u{2991}', '\u{2992}'),
    ('\u{2993}', '\u{2994}'),
    ('\u{2995}', '\u{2996}'),
    ('\u{2997}', '\u{2998}'),
    ('\u{3008}', '\u{3009}'),
    ('\u{300A}', '\u{300B}'),
    ('\u{300C}', '\u{300D}'),
    ('\u{300E}', '\u{300F}'),
    ('\u{3010}', '\u{3011}'),
    ('\u{3014}', '\u{3015}'),
    ('\u{3016}', '\u{3017}'),
    ('\u{3018}', '\u{3019}'),
    ('\u{301A}', '\u{301B}'),
    ('\u{FE59}', '\u{FE5A}'),
    ('\u{FE5B}', '\u{FE5C}'),
    ('\u{FE5D}', '\u{FE5E}'),
    ('\u{FF08}', '\u{FF09}'),
    ('\u{FF3B}', '\u{FF3D}'),
    ('\u{FF5B}', '\u{FF5D}'),
    ('\u{FF5F}', '\u{FF60}'),
    ('\u{FF62}', '\u{FF63}'),
];

fn n0_closing_for(ch: char) -> Option<char> {
    let canon = canonical_bracket_char(ch);
    N0_BRACKET_PAIRS
        .iter()
        .find(|&&(open, _)| open == canon)
        .map(|&(_, close)| close)
}

fn find_paired_brackets_bd16(
    chars: &[char],
    indices: &[usize],
    local: &[BidiClass],
) -> Vec<BracketPair> {
    let mut stack: Vec<(usize, char)> = Vec::new();
    let mut pairs = Vec::new();
    for (pos, &orig_idx) in indices.iter().enumerate() {
        if local[pos] != BidiClass::ON {
            continue;
        }
        let ch = canonical_bracket_char(chars[orig_idx]);
        if let Some(close_ch) = n0_closing_for(ch) {
            if stack.len() >= MAX_BRACKET_STACK_DEPTH {
                break;
            }
            stack.push((pos, close_ch));
        } else if let Some(m) = stack.iter().rposition(|&(_, exp)| exp == ch) {
            let (open_pos, _) = stack[m];
            stack.truncate(m);
            pairs.push(BracketPair {
                open_seq_pos: open_pos,
                close_seq_pos: pos,
                open_char_idx: indices[open_pos],
                close_char_idx: orig_idx,
            });
        }
    }
    pairs.sort_by_key(|p| p.open_seq_pos);
    pairs
}

fn apply_paired_brackets_n0(
    chars: &[char],
    indices: &[usize],
    local: &mut [BidiClass],
    level: u8,
    sos: BidiClass,
) -> Vec<BracketPair> {
    let pairs = find_paired_brackets_bd16(chars, indices, local);
    let embed_dir = dir_from_level(level);
    let opposite = if embed_dir == BidiClass::L {
        BidiClass::R
    } else {
        BidiClass::L
    };
    for pair in &pairs {
        let mut saw_embed = false;
        let mut saw_opp = false;
        for &bc in &local[pair.open_seq_pos + 1..pair.close_seq_pos] {
            if strong_for_neutral(bc) == Some(embed_dir) {
                saw_embed = true;
                break;
            }
            if strong_for_neutral(bc) == Some(opposite) {
                saw_opp = true;
            }
        }
        let target = if saw_embed {
            Some(embed_dir)
        } else if saw_opp {
            let ctx = local[..pair.open_seq_pos]
                .iter()
                .rev()
                .find_map(|&bc| strong_for_neutral(bc))
                .unwrap_or(sos);
            Some(if ctx == opposite { opposite } else { embed_dir })
        } else {
            None
        };
        if let Some(dir) = target {
            local[pair.open_seq_pos] = dir;
            local[pair.close_seq_pos] = dir;
        }
    }
    pairs
}

fn strong_for_neutral(bc: BidiClass) -> Option<BidiClass> {
    match bc {
        BidiClass::L => Some(BidiClass::L),
        BidiClass::R | BidiClass::EN | BidiClass::AN => Some(BidiClass::R),
        _ => None,
    }
}

fn is_ni(bc: BidiClass) -> bool {
    matches!(
        bc,
        BidiClass::B
            | BidiClass::S
            | BidiClass::WS
            | BidiClass::ON
            | BidiClass::FSI
            | BidiClass::LRI
            | BidiClass::RLI
            | BidiClass::PDI
    )
}

fn apply_neutrals_n1_n2(local: &mut [BidiClass], level: u8, sos: BidiClass, eos: BidiClass) {
    let embed_dir = dir_from_level(level);
    let len = local.len();
    let mut i = 0usize;
    while i < len {
        if !is_ni(local[i]) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < len && is_ni(local[j]) {
            j += 1;
        }
        let left = local[..i]
            .iter()
            .rev()
            .find_map(|&bc| strong_for_neutral(bc))
            .unwrap_or(sos);
        let right = local[j..]
            .iter()
            .find_map(|&bc| strong_for_neutral(bc))
            .unwrap_or(eos);
        let resolved = if left == right { left } else { embed_dir };
        for slot in &mut local[i..j] {
            *slot = resolved;
        }
        i = j;
    }
}

fn apply_implicit_rules_i1_i2(
    original: &[BidiClass],
    classes: &[BidiClass],
    levels: &mut [u8],
    trace: &mut BidiTrace,
) {
    for i in 0..classes.len() {
        if original[i].is_removed_by_x9() {
            continue;
        }
        let lvl = levels[i];
        if (lvl & 1) == 0 {
            match classes[i] {
                BidiClass::R => levels[i] = lvl.saturating_add(1),
                BidiClass::AN | BidiClass::EN => levels[i] = lvl.saturating_add(2),
                _ => {}
            }
        } else if matches!(classes[i], BidiClass::L | BidiClass::EN | BidiClass::AN) {
            levels[i] = lvl.saturating_add(1);
        }
    }
    let max_lvl = levels.iter().copied().max().unwrap_or(0);
    trace.record(
        BidiPhase::ImplicitLevels,
        "I1-I2",
        0,
        classes.len(),
        format!("max_level={max_lvl}"),
    );
}

fn is_l1_resettable(bc: BidiClass) -> bool {
    matches!(
        bc,
        BidiClass::WS
            | BidiClass::FSI
            | BidiClass::LRI
            | BidiClass::RLI
            | BidiClass::PDI
            | BidiClass::BN
            | BidiClass::RLE
            | BidiClass::LRE
            | BidiClass::RLO
            | BidiClass::LRO
            | BidiClass::PDF
    )
}

fn apply_l1_line_reset(
    original: &[BidiClass],
    base_level: u8,
    range: Range<usize>,
    line_levels: &mut [u8],
) {
    let len = line_levels.len();
    for rel in 0..len {
        if matches!(original[range.start + rel], BidiClass::S | BidiClass::B) {
            line_levels[rel] = base_level;
            let mut back = rel;
            while back > 0 && is_l1_resettable(original[range.start + back - 1]) {
                back -= 1;
                line_levels[back] = base_level;
            }
        }
    }
    let mut tail = len;
    while tail > 0 && is_l1_resettable(original[range.start + tail - 1]) {
        tail -= 1;
        line_levels[tail] = base_level;
    }
}

fn build_visual_runs_l2(line_levels: &[u8], start_offset: usize) -> Vec<BidiVisualRun> {
    let mut runs = Vec::new();
    let mut i = 0usize;
    while i < line_levels.len() {
        let level = line_levels[i];
        let mut j = i + 1;
        while j < line_levels.len() && line_levels[j] == level {
            j += 1;
        }
        runs.push(BidiVisualRun {
            start_char_idx: start_offset + i,
            end_char_idx: start_offset + j,
            level,
            is_rtl: (level & 1) == 1,
        });
        i = j;
    }
    let max_lvl = runs.iter().map(|r| r.level).max().unwrap_or(0);
    if let Some(lo_odd) = runs.iter().map(|r| r.level).filter(|l| (l & 1) == 1).min() {
        for lvl in (lo_odd..=max_lvl).rev() {
            reverse_runs_at_or_above(&mut runs, lvl);
        }
    }
    runs
}

fn reverse_runs_at_or_above(runs: &mut [BidiVisualRun], min_level: u8) {
    let mut i = 0usize;
    while i < runs.len() {
        if runs[i].level >= min_level {
            let mut j = i + 1;
            while j < runs.len() && runs[j].level >= min_level {
                j += 1;
            }
            runs[i..j].reverse();
            i = j;
        } else {
            i += 1;
        }
    }
}

/// Applies UAX #9 L1-L4 to a line slice of a [`BidiFullResult`] and returns visual order & mirroring.
pub fn reorder_line_full(result: &BidiFullResult, line_range: Range<usize>) -> ReorderedLine {
    if line_range.is_empty() || line_range.end > result.chars.len() {
        return ReorderedLine {
            runs: Vec::new(),
            visual_indices: Vec::new(),
            visual_levels: Vec::new(),
            mirrored_positions: Vec::new(),
            visual_text: String::new(),
        };
    }
    let mut line_levels = result.levels[line_range.clone()].to_vec();
    apply_l1_line_reset(
        &result.original_classes,
        result.base_level,
        line_range.clone(),
        &mut line_levels,
    );
    let runs = build_visual_runs_l2(&line_levels, line_range.start);
    let mut out = ReorderedLine {
        runs: runs.clone(),
        visual_indices: Vec::with_capacity(line_levels.len()),
        visual_levels: Vec::with_capacity(line_levels.len()),
        mirrored_positions: Vec::new(),
        visual_text: String::with_capacity(line_levels.len() * 2),
    };
    for run in &runs {
        emit_visual_run(result, run, &mut out);
    }
    out
}

fn emit_visual_run(result: &BidiFullResult, run: &BidiVisualRun, out: &mut ReorderedLine) {
    if run.is_rtl {
        for idx in (run.start_char_idx..run.end_char_idx).rev() {
            if result.original_classes[idx].is_removed_by_x9() {
                continue;
            }
            let ch = result.chars[idx];
            if let Some(mir) = bidi_mirror_char(ch) {
                out.mirrored_positions.push(out.visual_indices.len());
                out.visual_text.push(mir);
            } else {
                out.visual_text.push(ch);
            }
            out.visual_indices.push(idx);
            out.visual_levels.push(run.level);
        }
    } else {
        for idx in run.start_char_idx..run.end_char_idx {
            if result.original_classes[idx].is_removed_by_x9() {
                continue;
            }
            out.visual_indices.push(idx);
            out.visual_levels.push(run.level);
            out.visual_text.push(result.chars[idx]);
        }
    }
}

/// Verifies structural UAX #9 invariants on a [`BidiFullResult`] and returns any violation messages.
pub fn verify_bidi_invariants(result: &BidiFullResult) -> Vec<String> {
    let mut errors = Vec::new();
    let n = result.chars.len();
    if result.levels.len() != n
        || result.original_classes.len() != n
        || result.resolved_classes.len() != n
    {
        errors.push("array length mismatch in BidiFullResult".to_string());
        return errors;
    }
    if result.base_level > 1 {
        errors.push(format!("invalid base_level {}", result.base_level));
    }
    for (i, &lvl) in result.levels.iter().enumerate() {
        if lvl > MAX_BIDI_DEPTH + 2 {
            errors.push(format!("level overflow at {i}: {lvl}"));
        }
        if !result.original_classes[i].is_removed_by_x9() {
            let res = result.resolved_classes[i];
            if matches!(
                res,
                BidiClass::AL
                    | BidiClass::NSM
                    | BidiClass::ES
                    | BidiClass::ET
                    | BidiClass::CS
                    | BidiClass::WS
                    | BidiClass::ON
            ) {
                errors.push(format!("unresolved weak/neutral class {res:?} at {i}"));
            }
        }
    }
    errors
}
