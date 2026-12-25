// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust Unicode Bidirectional Algorithm (`UAX #9`) resolver and visual line reorderer.

use crate::bidi_data::{bidi_class_of, bidi_mirror_char, BidiClass};

pub const MAX_BIDI_DEPTH: u8 = 125;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParagraphDirection {
    Auto,
    LeftToRight,
    RightToLeft,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiVisualRun {
    pub start_char_idx: usize,
    pub end_char_idx: usize,
    pub level: u8,
    pub is_rtl: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiResolvedParagraph {
    pub base_level: u8,
    pub chars: Vec<char>,
    pub levels: Vec<u8>,
    pub original_classes: Vec<BidiClass>,
}

#[derive(Clone, Copy)]
struct DirStatus {
    level: u8,
    override_cls: Option<BidiClass>,
    isolate: bool,
}

pub fn resolve_paragraph_bidi(text: &str, dir: ParagraphDirection) -> BidiResolvedParagraph {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let original_classes: Vec<BidiClass> = chars.iter().map(|&c| bidi_class_of(c)).collect();

    let base_level = match dir {
        ParagraphDirection::LeftToRight => 0u8,
        ParagraphDirection::RightToLeft => 1u8,
        ParagraphDirection::Auto => detect_first_strong_level(&original_classes, 0),
    };

    if n == 0 {
        return BidiResolvedParagraph {
            base_level,
            chars,
            levels: Vec::new(),
            original_classes,
        };
    }

    let mut classes = original_classes.clone();
    let mut levels = vec![base_level; n];

    let mut stack: Vec<DirStatus> = Vec::with_capacity(16);
    stack.push(DirStatus {
        level: base_level,
        override_cls: None,
        isolate: false,
    });
    let mut overflow_isolate_count: u32 = 0;
    let mut overflow_embedding_count: u32 = 0;
    let mut valid_isolate_count: u32 = 0;

    for i in 0..n {
        let cur = stack[stack.len() - 1];
        let bc = classes[i];
        match bc {
            BidiClass::RLE | BidiClass::RLO => {
                levels[i] = cur.level;
                let next_odd = (cur.level + 1) | 1;
                if next_odd <= MAX_BIDI_DEPTH
                    && overflow_isolate_count == 0
                    && overflow_embedding_count == 0
                {
                    stack.push(DirStatus {
                        level: next_odd,
                        override_cls: if bc == BidiClass::RLO {
                            Some(BidiClass::R)
                        } else {
                            None
                        },
                        isolate: false,
                    });
                } else if overflow_isolate_count == 0 {
                    overflow_embedding_count += 1;
                }
                classes[i] = BidiClass::BN;
            }
            BidiClass::LRE | BidiClass::LRO => {
                levels[i] = cur.level;
                let next_even = (cur.level + 2) & !1;
                if next_even < MAX_BIDI_DEPTH
                    && overflow_isolate_count == 0
                    && overflow_embedding_count == 0
                {
                    stack.push(DirStatus {
                        level: next_even,
                        override_cls: if bc == BidiClass::LRO {
                            Some(BidiClass::L)
                        } else {
                            None
                        },
                        isolate: false,
                    });
                } else if overflow_isolate_count == 0 {
                    overflow_embedding_count += 1;
                }
                classes[i] = BidiClass::BN;
            }
            BidiClass::RLI | BidiClass::LRI | BidiClass::FSI => {
                levels[i] = cur.level;
                if let Some(ov) = cur.override_cls {
                    classes[i] = ov;
                }
                let want_rtl = match bc {
                    BidiClass::RLI => true,
                    BidiClass::LRI => false,
                    BidiClass::FSI => detect_first_strong_level(&original_classes, i + 1) == 1,
                    _ => false,
                };
                let next_lvl = if want_rtl {
                    (cur.level + 1) | 1
                } else {
                    (cur.level + 2) & !1
                };
                if next_lvl <= MAX_BIDI_DEPTH
                    && overflow_isolate_count == 0
                    && overflow_embedding_count == 0
                {
                    valid_isolate_count += 1;
                    stack.push(DirStatus {
                        level: next_lvl,
                        override_cls: None,
                        isolate: true,
                    });
                } else {
                    overflow_isolate_count += 1;
                }
            }
            BidiClass::PDI => {
                if overflow_isolate_count > 0 {
                    overflow_isolate_count -= 1;
                } else if valid_isolate_count > 0 {
                    overflow_embedding_count = 0;
                    while stack.len() > 1 && !stack[stack.len() - 1].isolate {
                        stack.pop();
                    }
                    if stack.len() > 1 {
                        stack.pop();
                    }
                    valid_isolate_count -= 1;
                }
                let top = stack[stack.len() - 1];
                levels[i] = top.level;
                if let Some(ov) = top.override_cls {
                    classes[i] = ov;
                }
            }
            BidiClass::PDF => {
                levels[i] = cur.level;
                if overflow_isolate_count == 0 {
                    if overflow_embedding_count > 0 {
                        overflow_embedding_count -= 1;
                    } else if stack.len() > 1 && !cur.isolate {
                        stack.pop();
                    }
                }
                classes[i] = BidiClass::BN;
            }
            BidiClass::B => {
                levels[i] = base_level;
                stack.truncate(1);
                overflow_isolate_count = 0;
                overflow_embedding_count = 0;
                valid_isolate_count = 0;
            }
            _ => {
                levels[i] = cur.level;
                if let Some(ov) = cur.override_cls {
                    classes[i] = ov;
                }
            }
        }
    }

    resolve_weak_and_neutral_runs(&chars, &mut classes, &levels, base_level);
    apply_implicit_levels(&classes, &mut levels);

    BidiResolvedParagraph {
        base_level,
        chars,
        levels,
        original_classes,
    }
}

fn detect_first_strong_level(classes: &[BidiClass], start: usize) -> u8 {
    let mut iso_depth: u32 = 0;
    for &c in &classes[start..] {
        if c.is_isolate_initiator() {
            iso_depth += 1;
        } else if c == BidiClass::PDI {
            iso_depth = iso_depth.saturating_sub(1);
        } else if iso_depth == 0 {
            if c == BidiClass::L {
                return 0;
            }
            if c == BidiClass::R || c == BidiClass::AL {
                return 1;
            }
        }
    }
    0
}

fn resolve_weak_and_neutral_runs(
    chars: &[char],
    classes: &mut [BidiClass],
    levels: &[u8],
    base_level: u8,
) {
    let n = classes.len();
    let mut start = 0usize;
    while start < n {
        let run_lvl = levels[start];
        let mut end = start + 1;
        while end < n && levels[end] == run_lvl {
            end += 1;
        }
        let prev_lvl = if start > 0 {
            levels[start - 1]
        } else {
            base_level
        };
        let next_lvl = if end < n { levels[end] } else { base_level };
        let sos = if (prev_lvl.max(run_lvl) & 1) == 1 {
            BidiClass::R
        } else {
            BidiClass::L
        };
        let eos = if (next_lvl.max(run_lvl) & 1) == 1 {
            BidiClass::R
        } else {
            BidiClass::L
        };
        resolve_single_level_sequence(
            &chars[start..end],
            &mut classes[start..end],
            run_lvl,
            sos,
            eos,
        );
        start = end;
    }
}

fn resolve_single_level_sequence(
    chars: &[char],
    seq: &mut [BidiClass],
    run_lvl: u8,
    sos: BidiClass,
    eos: BidiClass,
) {
    let len = seq.len();
    let mut prev = sos;
    for cls in seq.iter_mut() {
        if *cls == BidiClass::NSM {
            *cls = if prev.is_isolate_initiator() || prev == BidiClass::PDI {
                BidiClass::ON
            } else {
                prev
            };
        }
        if *cls != BidiClass::BN {
            prev = *cls;
        }
    }

    let mut last_strong = sos;
    for c in seq.iter_mut() {
        match *c {
            BidiClass::L | BidiClass::R | BidiClass::AL => last_strong = *c,
            BidiClass::EN if last_strong == BidiClass::AL => *c = BidiClass::AN,
            _ => {}
        }
    }
    for c in seq.iter_mut() {
        if *c == BidiClass::AL {
            *c = BidiClass::R;
        }
    }

    for i in 1..len.saturating_sub(1) {
        if seq[i] == BidiClass::ES && seq[i - 1] == BidiClass::EN && seq[i + 1] == BidiClass::EN {
            seq[i] = BidiClass::EN;
        } else if seq[i] == BidiClass::CS {
            if seq[i - 1] == BidiClass::EN && seq[i + 1] == BidiClass::EN {
                seq[i] = BidiClass::EN;
            } else if seq[i - 1] == BidiClass::AN && seq[i + 1] == BidiClass::AN {
                seq[i] = BidiClass::AN;
            }
        }
    }

    for i in 0..len {
        if seq[i] == BidiClass::ET {
            let mut j = i;
            while j < len && (seq[j] == BidiClass::ET || seq[j] == BidiClass::BN) {
                j += 1;
            }
            let left_en = i > 0
                && seq[..i].iter().rev().find(|&&x| x != BidiClass::BN) == Some(&BidiClass::EN);
            let right_en = j < len && seq[j] == BidiClass::EN;
            if left_en || right_en {
                for slot in &mut seq[i..j] {
                    if *slot == BidiClass::ET {
                        *slot = BidiClass::EN;
                    }
                }
            }
        }
    }

    for c in seq.iter_mut() {
        if matches!(*c, BidiClass::ES | BidiClass::ET | BidiClass::CS) {
            *c = BidiClass::ON;
        }
    }

    last_strong = sos;
    for c in seq.iter_mut() {
        match *c {
            BidiClass::L | BidiClass::R => last_strong = *c,
            BidiClass::EN if last_strong == BidiClass::L => *c = BidiClass::L,
            _ => {}
        }
    }

    resolve_paired_brackets_n0(chars, seq, run_lvl);

    let embed_dir = if (run_lvl & 1) == 1 {
        BidiClass::R
    } else {
        BidiClass::L
    };
    let norm_strong = |c: BidiClass| match c {
        BidiClass::L => Some(BidiClass::L),
        BidiClass::R | BidiClass::EN | BidiClass::AN => Some(BidiClass::R),
        _ => None,
    };

    let mut i = 0usize;
    while i < len {
        if is_neutral_or_isolate(seq[i]) {
            let mut j = i + 1;
            while j < len && (is_neutral_or_isolate(seq[j]) || seq[j] == BidiClass::BN) {
                j += 1;
            }
            let left_dir = seq[..i]
                .iter()
                .rev()
                .find_map(|&c| norm_strong(c))
                .unwrap_or(sos);
            let right_dir = seq[j..].iter().find_map(|&c| norm_strong(c)).unwrap_or(eos);
            let resolved = if left_dir == right_dir {
                left_dir
            } else {
                embed_dir
            };
            for slot in &mut seq[i..j] {
                if is_neutral_or_isolate(*slot) {
                    *slot = resolved;
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
}

fn is_neutral_or_isolate(c: BidiClass) -> bool {
    matches!(
        c,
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

fn resolve_paired_brackets_n0(chars: &[char], seq: &mut [BidiClass], run_lvl: u8) {
    let embed_dir = if (run_lvl & 1) == 1 {
        BidiClass::R
    } else {
        BidiClass::L
    };
    let opposite = if embed_dir == BidiClass::L {
        BidiClass::R
    } else {
        BidiClass::L
    };
    let mut open_stack: Vec<(usize, char)> = Vec::new();
    let mut pairs: Vec<(usize, usize)> = Vec::new();

    for (idx, &ch) in chars.iter().enumerate() {
        if seq[idx] != BidiClass::ON {
            continue;
        }
        if let Some(mir) = bidi_mirror_char(ch) {
            if is_opening_bracket(ch, mir) {
                if open_stack.len() >= 63 {
                    break;
                }
                open_stack.push((idx, mir));
            } else if let Some(stack_pos) = open_stack.iter().rposition(|&(_, exp)| exp == ch) {
                let (open_idx, _) = open_stack[stack_pos];
                open_stack.truncate(stack_pos);
                pairs.push((open_idx, idx));
            }
        }
    }
    pairs.sort_by_key(|&(o, _)| o);

    for (o_idx, c_idx) in pairs {
        let mut has_embed = false;
        let mut has_opp = false;
        for &bc in &seq[o_idx + 1..c_idx] {
            let eff = match bc {
                BidiClass::L => Some(BidiClass::L),
                BidiClass::R | BidiClass::EN | BidiClass::AN => Some(BidiClass::R),
                _ => None,
            };
            if eff == Some(embed_dir) {
                has_embed = true;
                break;
            } else if eff == Some(opposite) {
                has_opp = true;
            }
        }
        if has_embed {
            seq[o_idx] = embed_dir;
            seq[c_idx] = embed_dir;
        } else if has_opp {
            let ctx = seq[..o_idx]
                .iter()
                .rev()
                .find_map(|&bc| match bc {
                    BidiClass::L => Some(BidiClass::L),
                    BidiClass::R | BidiClass::EN | BidiClass::AN => Some(BidiClass::R),
                    _ => None,
                })
                .unwrap_or(embed_dir);
            seq[o_idx] = ctx;
            seq[c_idx] = ctx;
        }
    }
}

fn is_opening_bracket(ch: char, mirror: char) -> bool {
    matches!(
        ch,
        '(' | '['
            | '{'
            | '«'
            | '‹'
            | '⌈'
            | '⌊'
            | '〈'
            | '⟨'
            | '⟪'
            | '⟬'
            | '⟮'
            | '⦃'
            | '⦅'
            | '〈'
            | '《'
            | '「'
            | '『'
            | '【'
            | '〔'
            | '〖'
            | '〘'
            | '〚'
            | '（'
            | '［'
            | '｛'
    ) || ((ch as u32) < (mirror as u32) && matches!(ch, '<'))
}

fn apply_implicit_levels(classes: &[BidiClass], levels: &mut [u8]) {
    for (bc, lvl) in classes.iter().zip(levels.iter_mut()) {
        if (*lvl & 1) == 0 {
            match bc {
                BidiClass::R => *lvl += 1,
                BidiClass::AN | BidiClass::EN => *lvl += 2,
                _ => {}
            }
        } else if matches!(bc, BidiClass::L | BidiClass::EN | BidiClass::AN) {
            *lvl += 1;
        }
    }
}

impl BidiResolvedParagraph {
    pub(crate) fn reorder_line(
        &self,
        line_range: std::ops::Range<usize>,
    ) -> (Vec<BidiVisualRun>, Vec<usize>, String) {
        if line_range.is_empty() || line_range.end > self.chars.len() {
            return (Vec::new(), Vec::new(), String::new());
        }
        let mut line_levels = self.levels[line_range.clone()].to_vec();
        let len = line_levels.len();

        let mut tail = len;
        while tail > 0 {
            let oc = self.original_classes[line_range.start + tail - 1];
            if matches!(
                oc,
                BidiClass::WS
                    | BidiClass::FSI
                    | BidiClass::LRI
                    | BidiClass::RLI
                    | BidiClass::PDI
                    | BidiClass::B
                    | BidiClass::S
                    | BidiClass::BN
            ) {
                line_levels[tail - 1] = self.base_level;
                tail -= 1;
            } else {
                break;
            }
        }

        let mut runs: Vec<BidiVisualRun> = Vec::new();
        let mut rs = 0usize;
        while rs < len {
            let lv = line_levels[rs];
            let mut re = rs + 1;
            while re < len && line_levels[re] == lv {
                re += 1;
            }
            runs.push(BidiVisualRun {
                start_char_idx: line_range.start + rs,
                end_char_idx: line_range.start + re,
                level: lv,
                is_rtl: (lv & 1) == 1,
            });
            rs = re;
        }

        let max_lvl = runs.iter().map(|r| r.level).max().unwrap_or(0);
        let min_odd = runs.iter().map(|r| r.level).filter(|l| (l & 1) == 1).min();

        if let Some(lo_odd) = min_odd {
            for lvl in (lo_odd..=max_lvl).rev() {
                let mut i = 0usize;
                while i < runs.len() {
                    if runs[i].level >= lvl {
                        let mut j = i + 1;
                        while j < runs.len() && runs[j].level >= lvl {
                            j += 1;
                        }
                        runs[i..j].reverse();
                        i = j;
                    } else {
                        i += 1;
                    }
                }
            }
        }

        let mut visual_indices = Vec::with_capacity(len);
        let mut visual_text = String::with_capacity(len * 2);
        for run in &runs {
            if run.is_rtl {
                for idx in (run.start_char_idx..run.end_char_idx).rev() {
                    if !self.original_classes[idx].is_removed_by_x9() {
                        visual_indices.push(idx);
                        let ch = self.chars[idx];
                        visual_text.push(bidi_mirror_char(ch).unwrap_or(ch));
                    }
                }
            } else {
                for idx in run.start_char_idx..run.end_char_idx {
                    if !self.original_classes[idx].is_removed_by_x9() {
                        visual_indices.push(idx);
                        visual_text.push(self.chars[idx]);
                    }
                }
            }
        }
        (runs, visual_indices, visual_text)
    }
}
