// SPDX-License-Identifier: MIT OR Apache-2.0
//! Phase 3 Interactive Document Editor Session:
//! - Bit-packed `HangulSyllableBits(u32)` Korean 2-Beolsik (`KS X 5002`) Jamo Automaton & IME cursor
//! - Non-destructive delta-only `UndoTree` (Lowest Common Ancestor branch switching)
//! - 64-band `u64` bitboard pixel hit-testing (`click_page_pixel`, `drag_select_page_pixels`, sticky-X vertical nav)
//! - Real-time Jupiter Operational Transformation (`CollabClientState`) preserving active Korean IME preedit

#![forbid(unsafe_code)]

pub mod navigation_clipboard;
pub mod revision_engine;
pub mod transaction_log;

pub use navigation_clipboard::{
    build_paste_deltas, copy_selection_to_fragment, extract_selected_text, move_selection_by,
    next_sentence_boundary, next_word_boundary, normalized_selection_endpoints,
    prev_sentence_boundary, prev_word_boundary, sentence_range_at, word_range_at,
    ClipboardFragment, ClipboardRing, InvariantSeverity, InvariantViolation, NavDirection, NavUnit,
    PasteMode, RichClipboardBlock, SessionInvariantValidator, SessionValidationReport,
};
pub use revision_engine::{
    diff_text, myers_diff, tokenize_words, DiffEdit, DiffGranularity, RevisionEngine,
    RevisionFilter, RevisionKind, RevisionKindTag, RevisionSummary, TrackedRevision,
};
pub use transaction_log::{
    CompactionPolicy, CompactionStats, SavepointId, SessionError, StructuralDelta,
    TransactionGroup, TransactionId, TransactionLog,
};

use docx4_collab::{
    transform_doc_pos, CollabClientState, CollabOp, DocPos, OpId, ServerBroadcast, UndoNodeId,
    UndoTree, WireCollabMsg,
};
use docx4_layout::{
    caret_visual_rect, selection_visual_rects, CaretAffinity, DeterministicFontOracle,
    DocumentLayoutResult, FontMetricsProvider, HitContainerTag, LayoutCaretHit, LayoutEngine,
    MultiStoryContext, PageDisplayList, PageHitIndex,
};
use docx4_model::{Block, Paragraph, WordDocument};
use docx4_render::{
    ImePreeditOverlay, PageEditorOverlay, RemoteCursorOverlay, SelectionOverlayRect,
};
use docx4_style::StyleSheet;
use docx4_units::Twip;

const EMPTY_5B: u32 = 0x1F;

const CHOSEONG: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

const JUNGSEONG: [char; 21] = [
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ',
    'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
];

const JONGSEONG: [char; 28] = [
    '\0', 'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ',
    'ㅁ', 'ㅂ', 'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];

/// Bit-packed 32-bit Korean Hangul syllable register (zero heap allocation):
/// - `[4..0]`   (`5` bits): `cho` (`0..19`, `0x1F` = none)
/// - `[9..5]`   (`5` bits): `jung` (`0..21`, `0x1F` = none)
/// - `[14..10]` (`5` bits): `jong` (`0..28`, `0` = none, `1..=27` = batchim)
/// - `[19..15]` (`5` bits): `jung_first` (`0..21` if compound vowel, `0x1F` otherwise)
/// - `[24..20]` (`5` bits): `jong_first` (`1..=27` if compound batchim, `0` otherwise)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HangulSyllableBits(pub u32);

impl Default for HangulSyllableBits {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl HangulSyllableBits {
    pub const EMPTY: Self = Self(EMPTY_5B | (EMPTY_5B << 5) | (EMPTY_5B << 15));

    #[inline]
    pub const fn pack(cho: u32, jung: u32, jong: u32, jung_first: u32, jong_first: u32) -> Self {
        Self(
            (cho & 0x1F)
                | ((jung & 0x1F) << 5)
                | ((jong & 0x1F) << 10)
                | ((jung_first & 0x1F) << 15)
                | ((jong_first & 0x1F) << 20),
        )
    }

    #[inline]
    pub const fn cho(self) -> u32 {
        self.0 & 0x1F
    }

    #[inline]
    pub const fn jung(self) -> u32 {
        (self.0 >> 5) & 0x1F
    }

    #[inline]
    pub const fn jong(self) -> u32 {
        (self.0 >> 10) & 0x1F
    }

    #[inline]
    pub const fn jung_first(self) -> u32 {
        (self.0 >> 15) & 0x1F
    }

    #[inline]
    pub const fn jong_first(self) -> u32 {
        (self.0 >> 20) & 0x1F
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.cho() == EMPTY_5B && self.jung() == EMPTY_5B
    }

    #[inline]
    pub fn render_char(self) -> Option<char> {
        let c = self.cho();
        let v = self.jung();
        let t = self.jong();
        if c == EMPTY_5B && v == EMPTY_5B {
            None
        } else if c != EMPTY_5B && v == EMPTY_5B {
            CHOSEONG.get(c as usize).copied()
        } else if c == EMPTY_5B {
            JUNGSEONG.get(v as usize).copied()
        } else {
            char::from_u32(0xAC00 + (c * 21 + v) * 28 + t)
        }
    }

    /// Formats the active jamo decomposition string (e.g. `"ㅎ+ㅏ+ㄴ"`, `"ㄷ+ㅏ+ㄹ+ㄱ"`) for IME UI inspection.
    pub fn jamo_breakdown(self) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let mut parts: Vec<char> = Vec::with_capacity(5);
        if self.cho() != EMPTY_5B {
            parts.push(CHOSEONG[self.cho() as usize]);
        }
        if self.jung() != EMPTY_5B {
            if self.jung_first() != EMPTY_5B {
                parts.push(JUNGSEONG[self.jung_first() as usize]);
                if let Some(sec) = second_vowel_of_compound(self.jung()) {
                    parts.push(JUNGSEONG[sec as usize]);
                }
            } else {
                parts.push(JUNGSEONG[self.jung() as usize]);
            }
        }
        if self.jong() != 0 {
            if self.jong_first() != 0 {
                parts.push(JONGSEONG[self.jong_first() as usize]);
                if let Some((_, next_cho)) = split_compound_jong(self.jong()) {
                    parts.push(CHOSEONG[next_cho as usize]);
                }
            } else {
                parts.push(JONGSEONG[self.jong() as usize]);
            }
        }
        let mut out = String::with_capacity(parts.len() * 4);
        for (i, ch) in parts.into_iter().enumerate() {
            if i > 0 {
                out.push('+');
            }
            out.push(ch);
        }
        Some(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HangulFeedOutcome {
    pub committed: Option<char>,
    pub composing: Option<char>,
    pub passthrough: Option<char>,
}

/// Authentic KS X 5002 Korean 2-Beolsik Hangul Composition Finite-State Automaton backed by `HangulSyllableBits(u32)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hangul2BeolsikAutomaton {
    pub state: HangulSyllableBits,
}

impl Hangul2BeolsikAutomaton {
    pub const fn new() -> Self {
        Self {
            state: HangulSyllableBits::EMPTY,
        }
    }

    #[inline]
    pub const fn is_composing(&self) -> bool {
        !self.state.is_empty()
    }

    #[inline]
    pub fn current_char(&self) -> Option<char> {
        self.state.render_char()
    }

    pub fn flush(&mut self) -> Option<char> {
        let out = self.state.render_char();
        self.state = HangulSyllableBits::EMPTY;
        out
    }

    /// Maps an ASCII keystroke on a Korean 2-Beolsik keyboard (`r` -> `ㄱ`, `k` -> `ㅏ`, `R` -> `ㄲ`)
    /// or passes non-Hangul characters (spaces, punctuation, digits) through after flushing active composition.
    pub fn feed_2beolsik_key(&mut self, ascii_or_jamo: char) -> HangulFeedOutcome {
        if let Some(jamo) = map_2beolsik_ascii(ascii_or_jamo) {
            self.feed_jamo(jamo)
        } else if is_compat_jamo(ascii_or_jamo) {
            self.feed_jamo(ascii_or_jamo)
        } else {
            let flushed = self.flush();
            HangulFeedOutcome {
                committed: flushed,
                composing: None,
                passthrough: Some(ascii_or_jamo),
            }
        }
    }

    /// Feeds a single Korean Compatibility Jamo (`ㄱ..ㅎ` or `ㅏ..ㅣ`), handling compound vowels,
    /// compound batchim (`닭`, `값`, `앉`), and liaison split (`한+ㅏ -> 하+나`, `닭+ㅏ -> 달+가`).
    pub fn feed_jamo(&mut self, jamo: char) -> HangulFeedOutcome {
        if let Some(in_cho) = choseong_index(jamo) {
            let c = self.state.cho();
            let v = self.state.jung();
            let t = self.state.jong();
            let vf = self.state.jung_first();

            if c == EMPTY_5B && v == EMPTY_5B {
                self.state = HangulSyllableBits::pack(in_cho, EMPTY_5B, 0, EMPTY_5B, 0);
                return HangulFeedOutcome {
                    committed: None,
                    composing: self.state.render_char(),
                    passthrough: None,
                };
            }
            if c != EMPTY_5B && v == EMPTY_5B {
                let prev = self.state.render_char();
                self.state = HangulSyllableBits::pack(in_cho, EMPTY_5B, 0, EMPTY_5B, 0);
                return HangulFeedOutcome {
                    committed: prev,
                    composing: self.state.render_char(),
                    passthrough: None,
                };
            }
            if c != EMPTY_5B && v != EMPTY_5B && t == 0 {
                if let Some(jong_idx) = choseong_to_single_jong(in_cho) {
                    self.state = HangulSyllableBits::pack(c, v, jong_idx, vf, 0);
                    return HangulFeedOutcome {
                        committed: None,
                        composing: self.state.render_char(),
                        passthrough: None,
                    };
                } else {
                    let prev = self.state.render_char();
                    self.state = HangulSyllableBits::pack(in_cho, EMPTY_5B, 0, EMPTY_5B, 0);
                    return HangulFeedOutcome {
                        committed: prev,
                        composing: self.state.render_char(),
                        passthrough: None,
                    };
                }
            }
            if c != EMPTY_5B && v != EMPTY_5B && t != 0 {
                if self.state.jong_first() == 0 {
                    if let Some(comp_jong) = combine_compound_jong(t, in_cho) {
                        self.state = HangulSyllableBits::pack(c, v, comp_jong, vf, t);
                        return HangulFeedOutcome {
                            committed: None,
                            composing: self.state.render_char(),
                            passthrough: None,
                        };
                    }
                }
                let prev = self.state.render_char();
                self.state = HangulSyllableBits::pack(in_cho, EMPTY_5B, 0, EMPTY_5B, 0);
                return HangulFeedOutcome {
                    committed: prev,
                    composing: self.state.render_char(),
                    passthrough: None,
                };
            }

            let prev = self.state.render_char();
            self.state = HangulSyllableBits::pack(in_cho, EMPTY_5B, 0, EMPTY_5B, 0);
            return HangulFeedOutcome {
                committed: prev,
                composing: self.state.render_char(),
                passthrough: None,
            };
        }

        if let Some(in_jung) = jungseong_index(jamo) {
            let c = self.state.cho();
            let v = self.state.jung();
            let t = self.state.jong();
            let vf = self.state.jung_first();
            let tf = self.state.jong_first();

            if c == EMPTY_5B && v == EMPTY_5B {
                self.state = HangulSyllableBits::pack(EMPTY_5B, in_jung, 0, EMPTY_5B, 0);
                return HangulFeedOutcome {
                    committed: None,
                    composing: self.state.render_char(),
                    passthrough: None,
                };
            }
            if v == EMPTY_5B {
                self.state = HangulSyllableBits::pack(c, in_jung, 0, EMPTY_5B, 0);
                return HangulFeedOutcome {
                    committed: None,
                    composing: self.state.render_char(),
                    passthrough: None,
                };
            }
            if t == 0 {
                if vf == EMPTY_5B {
                    if let Some(comp_v) = combine_compound_jung(v, in_jung) {
                        self.state = HangulSyllableBits::pack(c, comp_v, 0, v, 0);
                        return HangulFeedOutcome {
                            committed: None,
                            composing: self.state.render_char(),
                            passthrough: None,
                        };
                    }
                }
                let prev = self.state.render_char();
                self.state = HangulSyllableBits::pack(EMPTY_5B, in_jung, 0, EMPTY_5B, 0);
                return HangulFeedOutcome {
                    committed: prev,
                    composing: self.state.render_char(),
                    passthrough: None,
                };
            }

            if tf != 0 {
                if let Some((rem_jong, next_cho)) = split_compound_jong(t) {
                    let committed = HangulSyllableBits::pack(c, v, rem_jong, vf, 0).render_char();
                    self.state = HangulSyllableBits::pack(next_cho, in_jung, 0, EMPTY_5B, 0);
                    return HangulFeedOutcome {
                        committed,
                        composing: self.state.render_char(),
                        passthrough: None,
                    };
                }
            }
            let next_cho = single_jong_to_choseong(t).unwrap_or(11);
            let committed = HangulSyllableBits::pack(c, v, 0, vf, 0).render_char();
            self.state = HangulSyllableBits::pack(next_cho, in_jung, 0, EMPTY_5B, 0);
            return HangulFeedOutcome {
                committed,
                composing: self.state.render_char(),
                passthrough: None,
            };
        }

        let flushed = self.flush();
        HangulFeedOutcome {
            committed: flushed,
            composing: None,
            passthrough: Some(jamo),
        }
    }

    /// Jamo-by-jamo Backspace decomposition (`닭 -> 달 -> 다 -> ㄷ -> empty`, `과 -> 고 -> ㄱ -> empty`).
    /// Returns `true` if an active jamo was consumed inside the IME preedit buffer without touching document Undo.
    pub fn backspace(&mut self) -> bool {
        if self.state.is_empty() {
            return false;
        }
        let c = self.state.cho();
        let v = self.state.jung();
        let t = self.state.jong();
        let vf = self.state.jung_first();
        let tf = self.state.jong_first();

        if t != 0 {
            if tf != 0 {
                self.state = HangulSyllableBits::pack(c, v, tf, vf, 0);
            } else {
                self.state = HangulSyllableBits::pack(c, v, 0, vf, 0);
            }
            return true;
        }
        if v != EMPTY_5B {
            if vf != EMPTY_5B {
                self.state = HangulSyllableBits::pack(c, vf, 0, EMPTY_5B, 0);
            } else if c != EMPTY_5B {
                self.state = HangulSyllableBits::pack(c, EMPTY_5B, 0, EMPTY_5B, 0);
            } else {
                self.state = HangulSyllableBits::EMPTY;
            }
            return true;
        }
        self.state = HangulSyllableBits::EMPTY;
        true
    }
}

pub const fn map_2beolsik_ascii(ch: char) -> Option<char> {
    match ch {
        'r' => Some('ㄱ'),
        'R' => Some('ㄲ'),
        's' => Some('ㄴ'),
        'e' => Some('ㄷ'),
        'E' => Some('ㄸ'),
        'f' => Some('ㄹ'),
        'a' => Some('ㅁ'),
        'q' => Some('ㅂ'),
        'Q' => Some('ㅃ'),
        't' => Some('ㅅ'),
        'T' => Some('ㅆ'),
        'd' => Some('ㅇ'),
        'w' => Some('ㅈ'),
        'W' => Some('ㅉ'),
        'c' => Some('ㅊ'),
        'z' => Some('ㅋ'),
        'x' => Some('ㅌ'),
        'v' => Some('ㅍ'),
        'g' => Some('ㅎ'),
        'k' => Some('ㅏ'),
        'o' => Some('ㅐ'),
        'i' => Some('ㅑ'),
        'O' => Some('ㅒ'),
        'j' => Some('ㅓ'),
        'p' => Some('ㅔ'),
        'u' => Some('ㅕ'),
        'P' => Some('ㅖ'),
        'h' => Some('ㅗ'),
        'y' => Some('ㅛ'),
        'n' => Some('ㅜ'),
        'b' => Some('ㅠ'),
        'm' => Some('ㅡ'),
        'l' => Some('ㅣ'),
        'K' => Some('ㅏ'),
        'I' => Some('ㅑ'),
        'J' => Some('ㅓ'),
        'U' => Some('ㅕ'),
        'H' => Some('ㅗ'),
        'Y' => Some('ㅛ'),
        'N' => Some('ㅜ'),
        'B' => Some('ㅠ'),
        'M' => Some('ㅡ'),
        'L' => Some('ㅣ'),
        _ => None,
    }
}

fn is_compat_jamo(ch: char) -> bool {
    ('\u{3131}'..='\u{3163}').contains(&ch)
}

fn choseong_index(ch: char) -> Option<u32> {
    CHOSEONG.iter().position(|&c| c == ch).map(|i| i as u32)
}

fn jungseong_index(ch: char) -> Option<u32> {
    JUNGSEONG.iter().position(|&c| c == ch).map(|i| i as u32)
}

const fn choseong_to_single_jong(cho: u32) -> Option<u32> {
    match cho {
        0 => Some(1),   // ㄱ
        1 => Some(2),   // ㄲ
        2 => Some(4),   // ㄴ
        3 => Some(7),   // ㄷ
        5 => Some(8),   // ㄹ
        6 => Some(16),  // ㅁ
        7 => Some(17),  // ㅂ
        9 => Some(19),  // ㅅ
        10 => Some(20), // ㅆ
        11 => Some(21), // ㅇ
        12 => Some(22), // ㅈ
        14 => Some(23), // ㅊ
        15 => Some(24), // ㅋ
        16 => Some(25), // ㅌ
        17 => Some(26), // ㅍ
        18 => Some(27), // ㅎ
        _ => None,      // ㄸ, ㅃ, ㅉ cannot stand as batchim
    }
}

const fn single_jong_to_choseong(jong: u32) -> Option<u32> {
    match jong {
        1 => Some(0),
        2 => Some(1),
        4 => Some(2),
        7 => Some(3),
        8 => Some(5),
        16 => Some(6),
        17 => Some(7),
        19 => Some(9),
        20 => Some(10),
        21 => Some(11),
        22 => Some(12),
        23 => Some(14),
        24 => Some(15),
        25 => Some(16),
        26 => Some(17),
        27 => Some(18),
        _ => None,
    }
}

const fn combine_compound_jung(v1: u32, v2: u32) -> Option<u32> {
    match (v1, v2) {
        (8, 0) => Some(9),    // ㅗ + ㅏ -> ㅘ
        (8, 1) => Some(10),   // ㅗ + ㅐ -> ㅙ
        (8, 20) => Some(11),  // ㅗ + ㅣ -> ㅚ
        (13, 4) => Some(14),  // ㅜ + ㅓ -> ㅝ
        (13, 5) => Some(15),  // ㅜ + ㅔ -> ㅞ
        (13, 20) => Some(16), // ㅜ + ㅣ -> ㅟ
        (18, 20) => Some(19), // ㅡ + ㅣ -> ㅢ
        _ => None,
    }
}

const fn second_vowel_of_compound(v: u32) -> Option<u32> {
    match v {
        9 => Some(0),
        10 => Some(1),
        11 | 16 | 19 => Some(20),
        14 => Some(4),
        15 => Some(5),
        _ => None,
    }
}

const fn combine_compound_jong(jong1: u32, cho2: u32) -> Option<u32> {
    match (jong1, cho2) {
        (1, 9) => Some(3),   // ㄱ + ㅅ -> ㄳ
        (4, 12) => Some(5),  // ㄴ + ㅈ -> ㄵ
        (4, 18) => Some(6),  // ㄴ + ㅎ -> ㄶ
        (8, 0) => Some(9),   // ㄹ + ㄱ -> ㄺ
        (8, 6) => Some(10),  // ㄹ + ㅁ -> ㄻ
        (8, 7) => Some(11),  // ㄹ + ㅂ -> ㄼ
        (8, 9) => Some(12),  // ㄹ + ㅅ -> ㄽ
        (8, 16) => Some(13), // ㄹ + ㅌ -> ㄾ
        (8, 17) => Some(14), // ㄹ + ㅍ -> ㄿ
        (8, 18) => Some(15), // ㄹ + ㅎ -> ㅀ
        (17, 9) => Some(18), // ㅂ + ㅅ -> ㅄ
        _ => None,
    }
}

const fn split_compound_jong(jong: u32) -> Option<(u32, u32)> {
    match jong {
        3 => Some((1, 9)),
        5 => Some((4, 12)),
        6 => Some((4, 18)),
        9 => Some((8, 0)),
        10 => Some((8, 6)),
        11 => Some((8, 7)),
        12 => Some((8, 9)),
        13 => Some((8, 16)),
        14 => Some((8, 17)),
        15 => Some((8, 18)),
        18 => Some((17, 9)),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMode {
    Editing,
    Suggesting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaretPos {
    pub block_index: usize,
    pub utf8_offset: usize,
    pub affinity: CaretAffinity,
}

impl CaretPos {
    #[inline]
    pub fn to_doc_pos(&self) -> DocPos {
        DocPos::new(self.block_index as u32, self.utf8_offset as u32)
    }

    #[inline]
    pub fn from_doc_pos(pos: DocPos, affinity: CaretAffinity) -> Self {
        Self {
            block_index: pos.block as usize,
            utf8_offset: pos.utf8_offset as usize,
            affinity,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Collapsed(CaretPos),
    TextRange { anchor: CaretPos, focus: CaretPos },
}

impl Selection {
    pub fn caret(&self) -> &CaretPos {
        match self {
            Selection::Collapsed(c) => c,
            Selection::TextRange { focus, .. } => focus,
        }
    }

    pub fn transform_against(&self, op: &CollabOp, bias_right: bool) -> Self {
        match self {
            Selection::Collapsed(c) => {
                let nc = transform_doc_pos(c.to_doc_pos(), op, bias_right);
                Selection::Collapsed(CaretPos::from_doc_pos(nc, c.affinity))
            }
            Selection::TextRange { anchor, focus } => {
                let na = transform_doc_pos(anchor.to_doc_pos(), op, false);
                let nf = transform_doc_pos(focus.to_doc_pos(), op, true);
                Selection::TextRange {
                    anchor: CaretPos::from_doc_pos(na, anchor.affinity),
                    focus: CaretPos::from_doc_pos(nf, focus.affinity),
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeState {
    Idle,
    Composing {
        anchor: CaretPos,
        preedit_utf8: String,
        automaton: Hangul2BeolsikAutomaton,
        last_committed_seq: Option<u64>,
    },
}

pub struct EditorSession {
    pub doc: WordDocument,
    pub styles: StyleSheet,
    pub mode: EditMode,
    pub author: String,
    pub selection: Selection,
    pub ime: ImeState,
    pub undo_tree: UndoTree,
    pub sticky_x_twip: Option<Twip>,
    pub collab: Option<CollabClientState>,
    pub outbound_collab_ops: Vec<WireCollabMsg>,
    pub tx_log: TransactionLog,
    pub revisions: RevisionEngine,
    pub clipboard: ClipboardRing,
    next_revision_id: u64,
    next_auto_ime_seq: u64,
    last_committed_ime_seq: Option<u64>,
    layout_engine: LayoutEngine,
}

impl EditorSession {
    pub fn new(doc: WordDocument, styles: StyleSheet, author: impl Into<String>) -> Self {
        Self {
            doc,
            styles,
            mode: EditMode::Editing,
            author: author.into(),
            selection: Selection::Collapsed(CaretPos {
                block_index: 0,
                utf8_offset: 0,
                affinity: CaretAffinity::Downstream,
            }),
            ime: ImeState::Idle,
            undo_tree: UndoTree::new(),
            sticky_x_twip: None,
            collab: None,
            outbound_collab_ops: Vec::new(),
            tx_log: TransactionLog::default(),
            revisions: RevisionEngine::default(),
            clipboard: ClipboardRing::default(),
            next_revision_id: 100,
            next_auto_ime_seq: 10_000,
            last_committed_ime_seq: None,
            layout_engine: LayoutEngine::default(),
        }
    }

    /// Attaches a real-time Jupiter Operational Transformation replica state machine to this editor session.
    pub fn enable_collaboration(&mut self, replica_id: u16, color_hex: impl Into<String>) {
        self.collab = Some(CollabClientState::new(
            replica_id,
            self.author.clone(),
            color_hex,
        ));
    }

    pub fn drain_outbound_ops(&mut self) -> Vec<WireCollabMsg> {
        std::mem::take(&mut self.outbound_collab_ops)
    }

    #[inline]
    pub fn committed_undo_depth(&self) -> usize {
        self.undo_tree.node_count().saturating_sub(1)
    }

    /// Starts Korean/CJK IME composition without mutating canonical document state or `UndoTree`.
    pub fn ime_composition_start(&mut self) {
        let anchor = snap_caret_to_char_boundary(&self.doc, self.selection.caret().clone());
        self.ime = ImeState::Composing {
            anchor,
            preedit_utf8: String::new(),
            automaton: Hangul2BeolsikAutomaton::new(),
            last_committed_seq: self.last_committed_ime_seq,
        };
    }

    /// Updates active Hangul syllable preedit (`ㅎ` -> `하` -> `한`) in the ephemeral overlay only.
    pub fn ime_composition_update(&mut self, preedit: impl Into<String>) {
        let preedit = preedit.into();
        match &mut self.ime {
            ImeState::Composing { preedit_utf8, .. } => {
                *preedit_utf8 = preedit;
            }
            ImeState::Idle => {
                self.ime_composition_start();
                if let ImeState::Composing { preedit_utf8, .. } = &mut self.ime {
                    *preedit_utf8 = preedit;
                }
            }
        }
    }

    /// Commits finished Hangul composition as ONE atomic `UndoTree` delta node, guarding duplicate events.
    pub fn ime_composition_end(
        &mut self,
        final_text: &str,
        composition_seq: u64,
        timestamp_utc: &str,
    ) {
        if self.last_committed_ime_seq == Some(composition_seq) {
            self.ime = ImeState::Idle;
            return;
        }
        let anchor = match &self.ime {
            ImeState::Composing { anchor, .. } => anchor.clone(),
            ImeState::Idle => self.selection.caret().clone(),
        };
        self.ime = ImeState::Idle;
        self.last_committed_ime_seq = Some(composition_seq);
        self.selection = Selection::Collapsed(anchor);

        if !final_text.is_empty() {
            self.insert_text_with_flags(final_text, timestamp_utc, OpId::FLAG_IME_COMMIT);
        }
    }

    /// Feeds one KS X 5002 Korean 2-Beolsik keystroke (`'g'`, `'k'`, `'s'`, `'r'`, `'m'`, `'f'` -> `"한"` committed + `"글"` composing)
    /// directly through the bit-packed `Hangul2BeolsikAutomaton`.
    pub fn type_2beolsik_key(&mut self, key: char, timestamp_utc: &str) {
        let (mut anchor, mut auto) = match &self.ime {
            ImeState::Composing {
                anchor, automaton, ..
            } => (anchor.clone(), *automaton),
            ImeState::Idle => (
                snap_caret_to_char_boundary(&self.doc, self.selection.caret().clone()),
                Hangul2BeolsikAutomaton::new(),
            ),
        };

        let out = auto.feed_2beolsik_key(key);
        if let Some(committed_ch) = out.committed {
            let mut buf = [0u8; 4];
            let s = committed_ch.encode_utf8(&mut buf);
            self.ime = ImeState::Idle;
            self.selection = Selection::Collapsed(anchor);
            self.insert_text_with_flags(s, timestamp_utc, OpId::FLAG_IME_COMMIT);
            anchor = self.selection.caret().clone();
        }
        if let Some(pass_ch) = out.passthrough {
            self.ime = ImeState::Idle;
            if pass_ch == '\n' {
                self.split_paragraph_at_caret(timestamp_utc);
            } else {
                let mut buf = [0u8; 4];
                let s = pass_ch.encode_utf8(&mut buf);
                self.insert_text(s, timestamp_utc);
            }
            return;
        }
        if let Some(comp_ch) = out.composing {
            let mut buf = [0u8; 4];
            let pre = comp_ch.encode_utf8(&mut buf).to_string();
            self.ime = ImeState::Composing {
                anchor,
                preedit_utf8: pre,
                automaton: auto,
                last_committed_seq: self.last_committed_ime_seq,
            };
        } else {
            self.ime = ImeState::Idle;
        }
    }

    pub fn type_2beolsik_str(&mut self, keys: &str, timestamp_utc: &str) {
        for ch in keys.chars() {
            self.type_2beolsik_key(ch, timestamp_utc);
        }
    }

    /// Commits any active `Hangul2BeolsikAutomaton` syllable currently held in `self.ime`.
    pub fn commit_active_ime(&mut self, timestamp_utc: &str) {
        self.next_auto_ime_seq += 1;
        let seq = self.next_auto_ime_seq;
        self.flush_ime_on_focus_change(seq, timestamp_utc);
    }

    /// Jamo-aware Backspace: if a Korean syllable is mid-composition (`닭`), decomposes one jamo (`달`)
    /// in `O(1)` bit shifts without touching `UndoTree`; otherwise deletes the previous UTF-8 character
    /// (or joins with the previous paragraph at offset `0`) as an invertible `UndoTree` delta op.
    pub fn backspace_key(&mut self, timestamp_utc: &str) -> bool {
        if let ImeState::Composing {
            anchor,
            mut automaton,
            last_committed_seq,
            ..
        } = self.ime.clone()
        {
            if automaton.backspace() {
                if let Some(ch) = automaton.current_char() {
                    let mut buf = [0u8; 4];
                    self.ime = ImeState::Composing {
                        anchor,
                        preedit_utf8: ch.encode_utf8(&mut buf).to_string(),
                        automaton,
                        last_committed_seq,
                    };
                } else {
                    self.ime = ImeState::Idle;
                }
                return true;
            }
            self.ime = ImeState::Idle;
        }

        let pos = snap_caret_to_char_boundary(&self.doc, self.selection.caret().clone());
        if pos.utf8_offset > 0 {
            if let Some(Block::Paragraph(p)) = self.doc.body.blocks.get(pos.block_index) {
                let txt = p.plain_text();
                let prev_off = txt[..pos.utf8_offset]
                    .char_indices()
                    .last()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                self.delete_range(pos.block_index, prev_off, pos.utf8_offset, timestamp_utc);
                return true;
            }
        } else if pos.block_index > 0 {
            return self.join_with_previous_paragraph(pos.block_index, timestamp_utc);
        }
        false
    }

    pub fn flush_ime_on_focus_change(&mut self, seq: u64, timestamp_utc: &str) {
        if let ImeState::Composing { preedit_utf8, .. } = self.ime.clone() {
            self.ime_composition_end(&preedit_utf8, seq, timestamp_utc);
        }
    }

    /// Clicks at `(px_x, px_y)` on `page_idx` at `dpi` using the 64-band `u64` bitboard `PageHitIndex`,
    /// flushing active IME composition first and snapping `self.selection` to the hit UTF-8 boundary.
    #[allow(clippy::too_many_arguments)]
    pub fn click_page_pixel(
        &mut self,
        pages: &[PageDisplayList],
        hit_index: &PageHitIndex,
        page_idx: usize,
        px_x: f64,
        px_y: f64,
        dpi: u32,
        timestamp_utc: &str,
    ) -> Option<LayoutCaretHit> {
        self.commit_active_ime(timestamp_utc);
        let page = pages.get(page_idx)?;
        let hit = hit_index.hit_test_pixel(page, px_x, px_y, dpi)?;
        self.sticky_x_twip = Some(hit.caret_x_twip);
        self.selection = Selection::Collapsed(CaretPos {
            block_index: hit.block_index,
            utf8_offset: hit.utf8_offset,
            affinity: hit.affinity,
        });
        Some(hit)
    }

    /// Drag-selects from `(x0_px, y0_px)` to `(x1_px, y1_px)` at `dpi`, creating a `Selection::TextRange`.
    #[allow(clippy::too_many_arguments)]
    pub fn drag_select_page_pixels(
        &mut self,
        pages: &[PageDisplayList],
        hit_index: &PageHitIndex,
        page_idx: usize,
        x0_px: f64,
        y0_px: f64,
        x1_px: f64,
        y1_px: f64,
        dpi: u32,
        timestamp_utc: &str,
    ) -> Option<Selection> {
        self.commit_active_ime(timestamp_utc);
        let page = pages.get(page_idx)?;
        let h0 = hit_index.hit_test_pixel(page, x0_px, y0_px, dpi)?;
        let h1 = hit_index.hit_test_pixel(page, x1_px, y1_px, dpi)?;
        self.sticky_x_twip = Some(h1.caret_x_twip);
        let sel = Selection::TextRange {
            anchor: CaretPos {
                block_index: h0.block_index,
                utf8_offset: h0.utf8_offset,
                affinity: h0.affinity,
            },
            focus: CaretPos {
                block_index: h1.block_index,
                utf8_offset: h1.utf8_offset,
                affinity: h1.affinity,
            },
        };
        self.selection = sel.clone();
        Some(sel)
    }

    /// Moves caret vertically by `line_step` (`-1` = Up arrow, `+1` = Down arrow) while preserving `sticky_x_twip`.
    pub fn move_caret_vertical(
        &mut self,
        pages: &[PageDisplayList],
        hit_index: &PageHitIndex,
        line_step: i32,
        timestamp_utc: &str,
    ) -> Option<LayoutCaretHit> {
        self.commit_active_ime(timestamp_utc);
        let cur = self.selection.caret().clone();
        let rect = caret_visual_rect(pages, cur.block_index, cur.utf8_offset, cur.affinity)?;
        let target_x = self.sticky_x_twip.unwrap_or(rect.x_twip);
        let target_y = if line_step < 0 {
            Twip((rect.y_top_twip.0 - 80).max(0))
        } else {
            rect.y_top_twip + rect.height_twip + Twip(80)
        };
        let page = pages.get(rect.page_index)?;
        let hit = hit_index.hit_test_twip(page, target_x, target_y)?;
        self.sticky_x_twip = Some(target_x);
        self.selection = Selection::Collapsed(CaretPos {
            block_index: hit.block_index,
            utf8_offset: hit.utf8_offset,
            affinity: hit.affinity,
        });
        Some(hit)
    }

    /// Renders display list including ephemeral Korean IME preedit overlay without mutating `self.doc`.
    pub fn render_pages_with_preedit(&mut self) -> Vec<PageDisplayList> {
        let fonts = DeterministicFontOracle;
        self.layout_with_preedit(&fonts, &MultiStoryContext::default())
            .pages
    }

    pub fn layout_with_preedit(
        &mut self,
        fonts: &dyn FontMetricsProvider,
        stories: &MultiStoryContext,
    ) -> DocumentLayoutResult {
        match &self.ime {
            ImeState::Idle => self.layout_engine.layout_document_with_stories(
                &self.doc,
                &self.styles,
                fonts,
                stories,
            ),
            ImeState::Composing {
                anchor,
                preedit_utf8,
                ..
            } => {
                let mut preview_doc = self.doc.clone();
                let op = CollabOp::InsertText {
                    pos: anchor.to_doc_pos(),
                    text: preedit_utf8.clone(),
                };
                let _ = op.apply_to_document(&mut preview_doc, None);
                self.layout_engine.layout_document_with_stories(
                    &preview_doc,
                    &self.styles,
                    fonts,
                    stories,
                )
            }
        }
    }

    /// Builds the 150-DPI `PageEditorOverlay` (selection boxes, Korean IME active preedit highlight +
    /// blue underline + jamo breakdown badge, primary caret, and remote collaborator OT cursors).
    pub fn build_page_overlay(
        &self,
        pages: &[PageDisplayList],
        page_index: usize,
    ) -> PageEditorOverlay {
        let mut ov = PageEditorOverlay::default();

        if let Selection::TextRange { anchor, focus } = &self.selection {
            for r in selection_visual_rects(
                pages,
                anchor.block_index,
                anchor.utf8_offset,
                focus.block_index,
                focus.utf8_offset,
            ) {
                if r.page_index == page_index {
                    ov.selection_rects.push(SelectionOverlayRect {
                        x_twip: r.x_twip,
                        y_top_twip: r.y_top_twip,
                        width_twip: r.width_twip,
                        height_twip: r.height_twip,
                        rgba: [59, 130, 246, 58],
                    });
                }
            }
        }

        match &self.ime {
            ImeState::Composing {
                anchor,
                preedit_utf8,
                automaton,
                ..
            } if !preedit_utf8.is_empty() => {
                let pre_rects = selection_visual_rects(
                    pages,
                    anchor.block_index,
                    anchor.utf8_offset,
                    anchor.block_index,
                    anchor.utf8_offset + preedit_utf8.len(),
                );
                if let Some(pr) = pre_rects.into_iter().find(|r| r.page_index == page_index) {
                    ov.ime_preedit = Some(ImePreeditOverlay {
                        x_twip: pr.x_twip,
                        y_top_twip: pr.y_top_twip,
                        width_twip: pr.width_twip,
                        height_twip: pr.height_twip,
                        caret_x_twip: pr.x_twip + pr.width_twip,
                        active_jamo_badge: automaton.state.jamo_breakdown(),
                    });
                }
            }
            _ => {
                let cur = self.selection.caret();
                if let Some(cr) =
                    caret_visual_rect(pages, cur.block_index, cur.utf8_offset, cur.affinity)
                {
                    if cr.page_index == page_index {
                        ov.primary_caret = Some((cr.x_twip, cr.y_top_twip, cr.height_twip));
                    }
                }
            }
        }

        if let Some(collab) = &self.collab {
            for peer in collab.remote_peers.values() {
                if let Some(rc) = caret_visual_rect(
                    pages,
                    peer.cursor.block as usize,
                    peer.cursor.utf8_offset as usize,
                    CaretAffinity::Downstream,
                ) {
                    if rc.page_index == page_index {
                        ov.remote_cursors.push(RemoteCursorOverlay {
                            x_twip: rc.x_twip,
                            y_top_twip: rc.y_top_twip,
                            height_twip: rc.height_twip,
                            author: peer.author.clone(),
                            color_hex: peer.color_hex.clone(),
                        });
                    }
                }
            }
        }

        ov
    }

    pub fn insert_text(&mut self, text: &str, timestamp_utc: &str) {
        self.insert_text_with_flags(text, timestamp_utc, 0);
    }

    fn insert_text_with_flags(&mut self, text: &str, timestamp_utc: &str, extra_flags: u16) {
        if text.is_empty() {
            return;
        }
        if self.doc.body.blocks.is_empty() {
            self.doc
                .body
                .blocks
                .push(Block::Paragraph(Paragraph::default()));
        }
        let pos = snap_caret_to_char_boundary(&self.doc, self.selection.caret().clone());
        let cursor_before = pos.to_doc_pos();
        let op = CollabOp::InsertText {
            pos: cursor_before,
            text: text.to_string(),
        };

        let rev_id = if self.mode == EditMode::Suggesting {
            Some(self.alloc_rev_id())
        } else {
            None
        };
        let author = self.author.clone();
        let tracked = rev_id
            .as_deref()
            .map(|rid| (rid, author.as_str(), timestamp_utc));
        let _ = op.apply_to_document(&mut self.doc, tracked);

        let cursor_after = DocPos::new(
            pos.block_index as u32,
            (pos.utf8_offset + text.len()) as u32,
        );
        self.selection = Selection::Collapsed(CaretPos::from_doc_pos(
            cursor_after,
            CaretAffinity::Upstream,
        ));
        self.sticky_x_twip = None;
        self.record_committed_op(op, cursor_before, cursor_after, timestamp_utc, extra_flags);
    }

    pub fn delete_range(
        &mut self,
        block_index: usize,
        start_utf8: usize,
        end_utf8: usize,
        timestamp_utc: &str,
    ) {
        if start_utf8 >= end_utf8 {
            return;
        }
        let p = match self.doc.body.blocks.get(block_index) {
            Some(Block::Paragraph(p)) => p,
            _ => return,
        };
        let full = p.plain_text();
        let s = clamp_char_boundary(&full, start_utf8);
        let e = clamp_char_boundary(&full, end_utf8).max(s);
        if s >= e {
            return;
        }
        let deleted_slice = full[s..e].to_string();
        let cursor_before = self.selection.caret().to_doc_pos();

        if self.mode == EditMode::Suggesting {
            let rev_id = self.alloc_rev_id();
            let author = self.author.clone();
            let op = CollabOp::DeleteText {
                block: block_index as u32,
                start: s as u32,
                deleted_text: deleted_slice,
            };
            let before_p = match &self.doc.body.blocks[block_index] {
                Block::Paragraph(bp) => bp.clone(),
                _ => return,
            };
            let _ = op.apply_to_document(
                &mut self.doc,
                Some((&rev_id, author.as_str(), timestamp_utc)),
            );
            let _ = before_p;
            let cursor_after = DocPos::new(block_index as u32, s as u32);
            self.selection = Selection::Collapsed(CaretPos::from_doc_pos(
                cursor_after,
                CaretAffinity::Downstream,
            ));
            self.record_committed_op(
                op,
                cursor_before,
                cursor_after,
                timestamp_utc,
                OpId::FLAG_SUGGESTING,
            );
            return;
        }

        let op = CollabOp::DeleteText {
            block: block_index as u32,
            start: s as u32,
            deleted_text: deleted_slice,
        };
        let _ = op.apply_to_document(&mut self.doc, None);
        let cursor_after = DocPos::new(block_index as u32, s as u32);
        self.selection = Selection::Collapsed(CaretPos::from_doc_pos(
            cursor_after,
            CaretAffinity::Downstream,
        ));
        self.sticky_x_twip = None;
        self.record_committed_op(op, cursor_before, cursor_after, timestamp_utc, 0);
    }

    pub fn split_paragraph_at_caret(&mut self, timestamp_utc: &str) {
        self.commit_active_ime(timestamp_utc);
        let pos = snap_caret_to_char_boundary(&self.doc, self.selection.caret().clone());
        let cursor_before = pos.to_doc_pos();
        let op = CollabOp::SplitParagraph { pos: cursor_before };
        if op.apply_to_document(&mut self.doc, None).is_ok() {
            let cursor_after = DocPos::new((pos.block_index + 1) as u32, 0);
            self.selection = Selection::Collapsed(CaretPos::from_doc_pos(
                cursor_after,
                CaretAffinity::Downstream,
            ));
            self.sticky_x_twip = None;
            self.record_committed_op(op, cursor_before, cursor_after, timestamp_utc, 0);
        }
    }

    pub fn join_with_previous_paragraph(
        &mut self,
        second_block_index: usize,
        timestamp_utc: &str,
    ) -> bool {
        if second_block_index == 0 || second_block_index >= self.doc.body.blocks.len() {
            return false;
        }
        let split_offset = match &self.doc.body.blocks[second_block_index - 1] {
            Block::Paragraph(lp) => lp.plain_text().len() as u32,
            _ => return false,
        };
        let cursor_before = DocPos::new(second_block_index as u32, 0);
        let op = CollabOp::JoinParagraph {
            block: (second_block_index - 1) as u32,
            split_offset,
        };
        if op.apply_to_document(&mut self.doc, None).is_ok() {
            let cursor_after = DocPos::new((second_block_index - 1) as u32, split_offset);
            self.selection = Selection::Collapsed(CaretPos::from_doc_pos(
                cursor_after,
                CaretAffinity::Upstream,
            ));
            self.sticky_x_twip = None;
            self.record_committed_op(op, cursor_before, cursor_after, timestamp_utc, 0);
            true
        } else {
            false
        }
    }

    /// Reconciles an incoming `ServerBroadcast` from `CollabServerHub`:
    /// transforms against local in-flight ops, applies remote delta to `self.doc`,
    /// shifts `self.selection`, and **shifts active Korean Hangul IME `Composing.anchor` in place**
    /// without dropping or corrupting the uncommitted Hangul jamo register!
    pub fn apply_server_broadcast(
        &mut self,
        bcast: &ServerBroadcast,
    ) -> Result<bool, &'static str> {
        let collab = match &mut self.collab {
            Some(v) => v,
            None => {
                return Err("collaboration not enabled on EditorSession");
            }
        };
        let remote_op = match collab.receive_server_broadcast(bcast) {
            Some(v) => v,
            None => {
                return Ok(false);
            }
        };
        remote_op.apply_to_document(&mut self.doc, None)?;
        self.selection = self.selection.transform_against(&remote_op, false);

        if let ImeState::Composing {
            anchor,
            preedit_utf8,
            automaton,
            last_committed_seq,
        } = &self.ime
        {
            let shifted = transform_doc_pos(anchor.to_doc_pos(), &remote_op, false);
            self.ime = ImeState::Composing {
                anchor: CaretPos::from_doc_pos(shifted, anchor.affinity),
                preedit_utf8: preedit_utf8.clone(),
                automaton: *automaton,
                last_committed_seq: *last_committed_seq,
            };
        }
        Ok(true)
    }

    /// Performs Selective Collaborative Undo of the local edit at `causal_idx`, preserving all subsequent
    /// remote peers' concurrent edits via forward inverse Operational Transformation.
    pub fn selective_collaborative_undo(
        &mut self,
        causal_idx: usize,
        timestamp_utc: &str,
    ) -> Result<Option<WireCollabMsg>, &'static str> {
        self.commit_active_ime(timestamp_utc);
        let collab = match &self.collab {
            Some(v) => v,
            None => {
                return Err("collaboration not enabled");
            }
        };
        let comp_op = match collab.build_selective_undo_op(causal_idx) {
            Some(v) => v,
            None => {
                return Ok(None);
            }
        };
        if comp_op.is_noop() {
            return Ok(None);
        }
        let cur_before = self.selection.caret().to_doc_pos();
        comp_op.apply_to_document(&mut self.doc, None)?;
        let cur_after = transform_doc_pos(cur_before, &comp_op, false);
        self.selection =
            Selection::Collapsed(CaretPos::from_doc_pos(cur_after, CaretAffinity::Downstream));
        self.record_committed_op(
            comp_op,
            cur_before,
            cur_after,
            timestamp_utc,
            OpId::FLAG_UNDO_COMPENSATING,
        );
        Ok(self.outbound_collab_ops.last().cloned())
    }

    /// Non-destructive `O(1)` delta undo stepping one edge up `self.undo_tree`.
    pub fn undo(&mut self) -> bool {
        if let Some((inv_op, cursor_before, _)) = self.undo_tree.step_undo() {
            if inv_op.apply_to_document(&mut self.doc, None).is_ok() {
                self.selection = Selection::Collapsed(CaretPos::from_doc_pos(
                    cursor_before,
                    CaretAffinity::Downstream,
                ));
                return true;
            }
        }
        false
    }

    /// Non-destructive `O(1)` delta redo stepping down `active_child` in `self.undo_tree`.
    pub fn redo(&mut self) -> bool {
        if let Some((fwd_op, cursor_after, _)) = self.undo_tree.step_redo() {
            if fwd_op.apply_to_document(&mut self.doc, None).is_ok() {
                self.selection = Selection::Collapsed(CaretPos::from_doc_pos(
                    cursor_after,
                    CaretAffinity::Upstream,
                ));
                return true;
            }
        }
        false
    }

    /// Switches into a specific non-destructive sibling redo branch (`child_ordinal`) from the current node.
    pub fn redo_branch(&mut self, child_ordinal: usize) -> bool {
        if let Some((fwd_op, cursor_after, _)) = self.undo_tree.step_redo_branch(child_ordinal) {
            if fwd_op.apply_to_document(&mut self.doc, None).is_ok() {
                self.selection = Selection::Collapsed(CaretPos::from_doc_pos(
                    cursor_after,
                    CaretAffinity::Upstream,
                ));
                return true;
            }
        }
        false
    }

    /// Checks out ANY historical node across forked timelines in `self.undo_tree` via LCA delta traversal.
    pub fn checkout_undo_node(&mut self, target: UndoNodeId) -> Result<(), &'static str> {
        let (ops, landed_pos) = self.undo_tree.checkout_node(target)?;
        for op in ops {
            op.apply_to_document(&mut self.doc, None)?;
        }
        self.selection =
            Selection::Collapsed(CaretPos::from_doc_pos(landed_pos, CaretAffinity::Upstream));
        Ok(())
    }

    pub fn layout_cache_stats(&self) -> (usize, usize) {
        (
            self.layout_engine.cache_hits,
            self.layout_engine.cache_misses,
        )
    }

    pub fn body_hit_container_at(hit: &LayoutCaretHit) -> HitContainerTag {
        hit.container
    }

    /// Opens an atomic structural transaction on `self.tx_log`.
    pub fn begin_transaction(
        &mut self,
        label: impl Into<String>,
        timestamp_ms: u64,
        allow_coalesce: bool,
    ) -> Result<(), SessionError> {
        self.tx_log
            .begin_transaction(label, self.author.clone(), timestamp_ms, allow_coalesce)
    }

    /// Applies and records a `StructuralDelta` inside the active transaction.
    pub fn apply_tx_delta(&mut self, delta: StructuralDelta) -> Result<(), SessionError> {
        self.tx_log.apply_and_record(&mut self.doc, delta)
    }

    /// Commits the currently open structural transaction.
    pub fn commit_transaction(&mut self) -> Result<Option<TransactionId>, SessionError> {
        self.tx_log.commit_transaction()
    }

    /// Aborts the currently open structural transaction and rolls back its deltas.
    pub fn abort_transaction(&mut self) -> Result<usize, SessionError> {
        self.tx_log.abort_transaction(&mut self.doc)
    }

    /// Creates a named savepoint in `self.tx_log`.
    pub fn create_savepoint(&mut self, name: impl Into<String>) -> SavepointId {
        self.tx_log.create_savepoint(name)
    }

    /// Rolls back `self.doc` and `self.tx_log` to `savepoint`.
    pub fn rollback_to_savepoint(&mut self, savepoint: SavepointId) -> Result<usize, SessionError> {
        self.tx_log.rollback_to_savepoint(savepoint, &mut self.doc)
    }

    /// Undoes the most recent committed structural transaction.
    pub fn tx_undo(&mut self) -> Result<Option<TransactionId>, SessionError> {
        self.tx_log.undo(&mut self.doc)
    }

    /// Redoes the most recently undone structural transaction.
    pub fn tx_redo(&mut self) -> Result<Option<TransactionId>, SessionError> {
        self.tx_log.redo(&mut self.doc)
    }

    /// Moves or extends `self.selection` by `(unit, dir)` across Unicode boundaries.
    pub fn move_selection_by(&mut self, unit: NavUnit, dir: NavDirection, extend: bool) {
        self.selection = move_selection_by(&self.doc, &self.selection, unit, dir, extend);
        self.sticky_x_twip = None;
    }

    /// Copies the current selection into `self.clipboard` and returns the fragment.
    pub fn copy_selection_to_clipboard(&mut self) -> ClipboardFragment {
        let frag = copy_selection_to_fragment(&self.doc, &self.selection, &self.author);
        if !frag.is_empty() {
            self.clipboard.push(frag.clone());
        }
        frag
    }

    /// Pastes the latest clipboard fragment atomically via `self.tx_log`.
    pub fn paste_latest_clipboard(
        &mut self,
        mode: PasteMode,
        timestamp_ms: u64,
    ) -> Result<Option<TransactionId>, SessionError> {
        let frag = self
            .clipboard
            .latest()
            .cloned()
            .ok_or(SessionError::EmptyOperation)?;
        let caret = snap_caret_to_char_boundary(&self.doc, self.selection.caret().clone());
        let (deltas, end_caret) = build_paste_deltas(&self.doc, &caret, &frag, mode)?;
        self.begin_transaction("Paste", timestamp_ms, false)?;
        for delta in deltas {
            if let Err(err) = self.tx_log.apply_and_record(&mut self.doc, delta) {
                if self.tx_log.abort_transaction(&mut self.doc).is_err() {
                    return Err(err);
                }
                return Err(err);
            }
        }
        self.selection = Selection::Collapsed(end_caret);
        self.commit_transaction()
    }

    /// Validates all document, cursor, IME, table, and revision invariants on `self`.
    pub fn validate_invariants(&self) -> SessionValidationReport {
        SessionInvariantValidator::validate_session(self)
    }

    fn alloc_rev_id(&mut self) -> String {
        let id = self.next_revision_id;
        self.next_revision_id += 1;
        id.to_string()
    }

    fn record_committed_op(
        &mut self,
        op: CollabOp,
        cursor_before: DocPos,
        cursor_after: DocPos,
        timestamp_utc: &str,
        flags: u16,
    ) {
        let (op_id, hist_idx) = if let Some(collab) = &mut self.collab {
            let idx = collab.causal_history_len();
            let msg = collab.stage_local_op(op.clone(), cursor_after, flags);
            let oid = msg.op_id;
            self.outbound_collab_ops.push(msg);
            (oid, idx)
        } else {
            let seq = self.undo_tree.node_count() as u32;
            (OpId::pack(0, seq, flags), self.undo_tree.node_count())
        };
        self.undo_tree.record_edit(
            op_id,
            self.author.clone(),
            timestamp_utc,
            op,
            cursor_before,
            cursor_after,
            hist_idx,
        );
    }
}

fn snap_caret_to_char_boundary(doc: &WordDocument, mut pos: CaretPos) -> CaretPos {
    if let Some(Block::Paragraph(p)) = doc.body.blocks.get(pos.block_index) {
        let s = p.plain_text();
        pos.utf8_offset = clamp_char_boundary(&s, pos.utf8_offset);
    }
    pos
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let bytes = s.as_bytes();
    let mut pos = idx.min(bytes.len());
    while pos > 0 && pos < bytes.len() && (bytes[pos] & 0xC0) == 0x80 {
        pos -= 1;
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_collab::CollabServerHub;
    use docx4_layout::TrueTypeFontRegistry;
    use docx4_xml::XmlLimits;

    fn parse_doc(xml: &str) -> WordDocument {
        docx4_model::parse_document_xml(xml.as_bytes(), &XmlLimits::default()).unwrap()
    }

    #[test]
    fn korean_ime_preedit_does_not_pollute_undo_tree_until_composition_end() {
        let doc = parse_doc(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>문서 </w:t></w:r></w:p></w:body></w:document>"#,
        );
        let mut session = EditorSession::new(doc, StyleSheet::default(), "Kim");
        session.selection = Selection::Collapsed(CaretPos {
            block_index: 0,
            utf8_offset: "문서 ".len(),
            affinity: CaretAffinity::Upstream,
        });

        session.ime_composition_start();
        for step in ["ㅎ", "하", "한", "한그", "한글"] {
            session.ime_composition_update(step);
        }
        assert_eq!(session.committed_undo_depth(), 0);
        let preview_pages = session.render_pages_with_preedit();
        assert!(!preview_pages[0].placed_lines.is_empty());

        session.ime_composition_end("한글", 42, "2026-12-22T12:00:00Z");
        session.ime_composition_end("한글", 42, "2026-12-22T12:00:00Z");
        assert_eq!(session.committed_undo_depth(), 1);
        if let Block::Paragraph(p) = &session.doc.body.blocks[0] {
            assert_eq!(p.plain_text(), "문서 한글");
        }

        assert!(session.undo());
        if let Block::Paragraph(p) = &session.doc.body.blocks[0] {
            assert_eq!(p.plain_text(), "문서 ");
        }
        assert!(session.redo());
        if let Block::Paragraph(p) = &session.doc.body.blocks[0] {
            assert_eq!(p.plain_text(), "문서 한글");
        }
    }

    #[test]
    fn bit_packed_2beolsik_hangul_automaton_handles_compound_jamo_liaison_and_backspace() {
        let doc = parse_doc(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t></w:t></w:r></w:p></w:body></w:document>"#,
        );
        let mut session = EditorSession::new(doc, StyleSheet::default(), "Kim");

        session.type_2beolsik_str("ekfr", "2026-12-22T15:00:00Z");
        assert_eq!(session.committed_undo_depth(), 0);
        if let ImeState::Composing {
            preedit_utf8,
            automaton,
            ..
        } = &session.ime
        {
            assert_eq!(preedit_utf8, "닭");
            assert_eq!(
                automaton.state.jamo_breakdown().as_deref(),
                Some("ㄷ+ㅏ+ㄹ+ㄱ")
            );
        } else {
            panic!("expected Composing('닭')");
        }

        assert!(session.backspace_key("2026-12-22T15:00:01Z"));
        if let ImeState::Composing { preedit_utf8, .. } = &session.ime {
            assert_eq!(preedit_utf8, "달");
        }
        session.type_2beolsik_str("rk", "2026-12-22T15:00:02Z");
        if let Block::Paragraph(p) = &session.doc.body.blocks[0] {
            assert_eq!(p.plain_text(), "달");
        }
        if let ImeState::Composing { preedit_utf8, .. } = &session.ime {
            assert_eq!(preedit_utf8, "가");
        }
        session.commit_active_ime("2026-12-22T15:00:03Z");
        if let Block::Paragraph(p) = &session.doc.body.blocks[0] {
            assert_eq!(p.plain_text(), "달가");
        }

        session.type_2beolsik_str(" rhk gksrmf", "2026-12-22T15:00:04Z");
        session.commit_active_ime("2026-12-22T15:00:05Z");
        if let Block::Paragraph(p) = &session.doc.body.blocks[0] {
            assert_eq!(p.plain_text(), "달가 과 한글");
        }
    }

    #[test]
    fn concurrent_remote_ot_shifts_active_korean_ime_anchor_and_pixel_hit_test_roundtrips() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>협업 엔진 픽셀 히트 테스팅 검증</w:t></w:r></w:p>
  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr>
</w:body></w:document>"#;
        let doc = parse_doc(xml);
        let mut s_kim = EditorSession::new(doc.clone(), StyleSheet::default(), "Kim");
        let mut s_park = EditorSession::new(doc, StyleSheet::default(), "Park");
        s_kim.enable_collaboration(1, "2563EB");
        s_park.enable_collaboration(2, "16A34A");
        let mut hub = CollabServerHub::new();

        let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
        let laid_out = s_kim.layout_with_preedit(&fonts, &MultiStoryContext::default());
        let hit_idx = PageHitIndex::build(&laid_out.pages[0]);

        let target_off = "협업 엔진 ".len();
        let rect =
            caret_visual_rect(&laid_out.pages, 0, target_off, CaretAffinity::Downstream).unwrap();
        let click_px_x = ((rect.x_twip.0 + 40) as f64) * 150.0 / 1440.0;
        let click_px_y = ((rect.y_top_twip.0 + rect.height_twip.0 / 2) as f64) * 150.0 / 1440.0;

        let hit = s_kim
            .click_page_pixel(
                &laid_out.pages,
                &hit_idx,
                0,
                click_px_x,
                click_px_y,
                150,
                "2026-12-22T15:10:00Z",
            )
            .unwrap();
        assert_eq!(hit.block_index, 0);
        assert_eq!(hit.utf8_offset, target_off);

        s_kim.type_2beolsik_str("gks", "2026-12-22T15:10:01Z");

        s_park.selection = Selection::Collapsed(CaretPos {
            block_index: 0,
            utf8_offset: 0,
            affinity: CaretAffinity::Downstream,
        });
        s_park.insert_text("[실시간] ", "2026-12-22T15:10:02Z");
        for m in s_park.drain_outbound_ops() {
            let bcast = hub.receive_client_op(m);
            let _ = s_park.apply_server_broadcast(&bcast).unwrap();
            let _ = s_kim.apply_server_broadcast(&bcast).unwrap();
        }

        s_kim.type_2beolsik_str("rmf ", "2026-12-22T15:10:03Z");
        s_kim.commit_active_ime("2026-12-22T15:10:04Z");
        for m in s_kim.drain_outbound_ops() {
            let bcast = hub.receive_client_op(m);
            let _ = s_kim.apply_server_broadcast(&bcast).unwrap();
            let _ = s_park.apply_server_broadcast(&bcast).unwrap();
        }

        let p_kim = match &s_kim.doc.body.blocks[0] {
            Block::Paragraph(p) => p,
            _ => panic!(),
        };
        let p_park = match &s_park.doc.body.blocks[0] {
            Block::Paragraph(p) => p,
            _ => panic!(),
        };
        assert_eq!(
            p_kim.plain_text(),
            "[실시간] 협업 엔진 한글 픽셀 히트 테스팅 검증"
        );
        assert_eq!(p_kim.plain_text(), p_park.plain_text());
    }

    #[test]
    fn suggesting_mode_tracks_changes_and_self_deletes_own_insertions() {
        let doc = parse_doc(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>원본</w:t></w:r></w:p></w:body></w:document>"#,
        );
        let mut session = EditorSession::new(doc, StyleSheet::default(), "Reviewer");
        session.mode = EditMode::Suggesting;
        session.selection = Selection::Collapsed(CaretPos {
            block_index: 0,
            utf8_offset: "원본".len(),
            affinity: CaretAffinity::Upstream,
        });

        session.insert_text("추가", "2026-12-22T12:00:00Z");
        let serialized1 =
            String::from_utf8(docx4_model::serialize_document_xml(&session.doc)).unwrap();
        assert!(serialized1.contains("<w:ins "));

        session.delete_range(0, "원본".len(), "원본추가".len(), "2026-12-22T12:01:00Z");
        let serialized2 =
            String::from_utf8(docx4_model::serialize_document_xml(&session.doc)).unwrap();
        assert!(!serialized2.contains("<w:ins "));
        assert!(!serialized2.contains("<w:del "));

        session.delete_range(0, 0, "원본".len(), "2026-12-22T12:02:00Z");
        let serialized3 =
            String::from_utf8(docx4_model::serialize_document_xml(&session.doc)).unwrap();
        assert!(serialized3.contains("<w:del "));
        assert!(serialized3.contains("<w:delText>원본</w:delText>"));
    }
}
