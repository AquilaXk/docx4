// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unicode `UAX #29` text segmentation (Extended Grapheme Clusters GB1-GB13, Word Boundaries WB1-WB16,
//! Sentence Boundaries SB1-SB12) and `UAX #14` Line Breaking (LB1-LB31 with CJK Kinsoku rules).

/// UAX #29 `Grapheme_Cluster_Break` property classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GraphemeBreakClass {
    Other,
    Cr,
    Lf,
    Control,
    Extend,
    Zwj,
    RegionalIndicator,
    Prepend,
    SpacingMark,
    HangulL,
    HangulV,
    HangulT,
    HangulLv,
    HangulLvt,
    ExtendedPictographic,
}

/// Indic Conjunct Break (`InCB`) property class for UAX #29 GB9c.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndicConjunctClass {
    None,
    Consonant,
    Linker,
    Extend,
}

/// Extended grapheme cluster slice yielded by [`GraphemeBoundaryIter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphemeSegment<'a> {
    pub byte_start: usize,
    pub byte_end: usize,
    pub text: &'a str,
}

/// UAX #29 `Word_Break` property classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WordBreakClass {
    Other,
    Cr,
    Lf,
    Newline,
    Extend,
    Zwj,
    RegionalIndicator,
    Format,
    Katakana,
    HebrewLetter,
    ALetter,
    SingleQuote,
    DoubleQuote,
    MidNumLet,
    MidLetter,
    MidNum,
    Numeric,
    ExtendNumLet,
    WSegSpace,
}

/// Word segment yielded by [`WordBoundaryIter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordSegment<'a> {
    pub byte_start: usize,
    pub byte_end: usize,
    pub text: &'a str,
    pub is_word_like: bool,
}

/// UAX #29 `Sentence_Break` property classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SentenceBreakClass {
    Other,
    Cr,
    Lf,
    Extend,
    Sep,
    Format,
    Sp,
    Lower,
    Upper,
    OLetter,
    Numeric,
    ATerm,
    STerm,
    Close,
    SContinue,
}

/// Sentence segment yielded by [`SentenceBoundaryIter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceSegment<'a> {
    pub byte_start: usize,
    pub byte_end: usize,
    pub text: &'a str,
}

/// UAX #14 `Line_Break` property classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineBreakClass {
    Bk,
    Cr,
    Lf,
    Cm,
    Nl,
    Wj,
    Zw,
    Gl,
    Sp,
    Zwj,
    Ba,
    Bb,
    Hy,
    Cl,
    Cp,
    Ex,
    In,
    Ns,
    Op,
    Qu,
    Is,
    Nu,
    Po,
    Pr,
    Sy,
    Al,
    Id,
    Cj,
    H2,
    H3,
    Jl,
    Jv,
    Jt,
    Ri,
    Eb,
    Em,
}

/// Kind of UAX #14 line break opportunity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineBreakKind {
    Mandatory,
    Allowed,
}

/// Line-break opportunity at a UTF-8 byte boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreakOpportunity {
    pub byte_offset: usize,
    pub kind: LineBreakKind,
}

/// Classifies a character into UAX #29 [`GraphemeBreakClass`].
pub(crate) fn grapheme_break_class(ch: char) -> GraphemeBreakClass {
    let cp = ch as u32;
    match cp {
        0x000D => GraphemeBreakClass::Cr,
        0x000A => GraphemeBreakClass::Lf,
        0x200D => GraphemeBreakClass::Zwj,
        0x1F1E6..=0x1F1FF => GraphemeBreakClass::RegionalIndicator,
        0x0000..=0x0009 | 0x000B..=0x000C | 0x000E..=0x001F | 0x007F..=0x009F | 0x2028 | 0x2029 => {
            GraphemeBreakClass::Control
        }
        0x0600..=0x0605 | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2 | 0x110BD | 0x110CD => {
            GraphemeBreakClass::Prepend
        }
        0x1100..=0x115F | 0xA960..=0xA97C => GraphemeBreakClass::HangulL,
        0x1160..=0x11A7 | 0xD7B0..=0xD7C6 => GraphemeBreakClass::HangulV,
        0x11A8..=0x11FF | 0xD7CB..=0xD7FB => GraphemeBreakClass::HangulT,
        0xAC00..=0xD7A3 => {
            if (cp - 0xAC00).is_multiple_of(28) {
                GraphemeBreakClass::HangulLv
            } else {
                GraphemeBreakClass::HangulLvt
            }
        }
        _ if is_extend_char(cp) => GraphemeBreakClass::Extend,
        _ if is_spacing_mark_char(cp) => GraphemeBreakClass::SpacingMark,
        _ if is_extended_pictographic(cp) => GraphemeBreakClass::ExtendedPictographic,
        _ => GraphemeBreakClass::Other,
    }
}

fn is_extend_char(cp: u32) -> bool {
    matches!(
        cp,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2
            | 0x05C4..=0x05C5 | 0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670
            | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED
            | 0x0711 | 0x0730..=0x074A | 0x07EB..=0x07F3 | 0x0900..=0x0902 | 0x093C
            | 0x0941..=0x0948 | 0x094D | 0x0951..=0x0957 | 0x0981 | 0x09BC | 0x09C1..=0x09C4
            | 0x09CD | 0x0B82 | 0x0BC0 | 0x0BCD | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E
            | 0x102D..=0x1030 | 0x1032..=0x1037 | 0x1039..=0x103A | 0x103D..=0x103E
            | 0x17B7..=0x17BD | 0x17C6 | 0x17C9..=0x17D3 | 0x200C | 0xFE00..=0xFE0F
            | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F | 0xE0100..=0xE01EF
    )
}

fn is_spacing_mark_char(cp: u32) -> bool {
    matches!(
        cp,
        0x0903 | 0x093E..=0x0940 | 0x0949..=0x094C | 0x0982..=0x0983 | 0x09BE..=0x09C0
            | 0x09C7..=0x09C8 | 0x09CB..=0x09CC | 0x0BBE..=0x0BBF | 0x0BC1..=0x0BC2
            | 0x0BC6..=0x0BC8 | 0x0BCA..=0x0BCC | 0x0E33 | 0x0EB3 | 0x1031
            | 0x103B..=0x103C | 0x17B6 | 0x17BE..=0x17C5
    )
}

fn is_extended_pictographic(cp: u32) -> bool {
    matches!(
        cp,
        0x231A..=0x231B | 0x23E9..=0x23F3 | 0x23F8..=0x23FA | 0x2600..=0x27BF | 0x2B50 | 0x2B55
            | 0x1F004 | 0x1F0CF | 0x1F18E | 0x1F191..=0x1F19A | 0x1F201..=0x1F251
            | 0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F7E0..=0x1F7EB | 0x1F900..=0x1FAFF
    )
}

/// Classifies a character for UAX #29 GB9c Indic Conjunct Break (`InCB`).
pub(crate) fn indic_conjunct_class(ch: char) -> IndicConjunctClass {
    let cp = ch as u32;
    if matches!(cp, 0x094D | 0x09CD | 0x0ACD | 0x0B4D | 0x0C4D | 0x0D4D) {
        return IndicConjunctClass::Linker;
    }
    if matches!(cp, 0x0915..=0x0939 | 0x0958..=0x095F | 0x0995..=0x09B9 | 0x09DC..=0x09DF | 0x0A95..=0x0AB9 | 0x0B15..=0x0B39)
    {
        return IndicConjunctClass::Consonant;
    }
    if matches!(cp, 0x200D | 0x200C | 0x093C | 0x09BC) {
        return IndicConjunctClass::Extend;
    }
    IndicConjunctClass::None
}

/// Iterator over UAX #29 Extended Grapheme Clusters (GB1-GB13).
pub struct GraphemeBoundaryIter<'a> {
    text: &'a str,
    chars: Vec<(usize, char)>,
    pos: usize,
}

impl<'a> GraphemeBoundaryIter<'a> {
    /// Creates a new UAX #29 extended grapheme cluster iterator over `text`.
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            chars: text.char_indices().collect(),
            pos: 0,
        }
    }
}

impl<'a> Iterator for GraphemeBoundaryIter<'a> {
    type Item = GraphemeSegment<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.chars.len() {
            return None;
        }
        let b_start = self.chars[self.pos].0;
        let mut cur = self.pos + 1;
        while cur < self.chars.len() && !is_grapheme_break_at(&self.chars, cur) {
            cur += 1;
        }
        self.pos = cur;
        let b_end = self.chars.get(cur).map(|x| x.0).unwrap_or(self.text.len());
        Some(GraphemeSegment {
            byte_start: b_start,
            byte_end: b_end,
            text: &self.text[b_start..b_end],
        })
    }
}

/// Convenience helper returning a [`GraphemeBoundaryIter`].
pub fn iter_grapheme_clusters(text: &str) -> GraphemeBoundaryIter<'_> {
    GraphemeBoundaryIter::new(text)
}

fn is_grapheme_break_at(chars: &[(usize, char)], idx: usize) -> bool {
    let prev = grapheme_break_class(chars[idx - 1].1);
    let next = grapheme_break_class(chars[idx].1);
    if prev == GraphemeBreakClass::Cr && next == GraphemeBreakClass::Lf {
        return false;
    }
    if matches!(
        prev,
        GraphemeBreakClass::Control | GraphemeBreakClass::Cr | GraphemeBreakClass::Lf
    ) || matches!(
        next,
        GraphemeBreakClass::Control | GraphemeBreakClass::Cr | GraphemeBreakClass::Lf
    ) {
        return true;
    }
    if is_hangul_grapheme_join(prev, next)
        || matches!(
            next,
            GraphemeBreakClass::Extend | GraphemeBreakClass::Zwj | GraphemeBreakClass::SpacingMark
        )
        || prev == GraphemeBreakClass::Prepend
    {
        return false;
    }
    if matches_gb9c_indic_conjunct(chars, idx) || matches_gb11_emoji_zwj(chars, idx) {
        return false;
    }
    if prev == GraphemeBreakClass::RegionalIndicator
        && next == GraphemeBreakClass::RegionalIndicator
    {
        return count_preceding_ri(chars, idx).is_multiple_of(2);
    }
    true
}

fn is_hangul_grapheme_join(prev: GraphemeBreakClass, next: GraphemeBreakClass) -> bool {
    matches!(
        (prev, next),
        (
            GraphemeBreakClass::HangulL,
            GraphemeBreakClass::HangulL
                | GraphemeBreakClass::HangulV
                | GraphemeBreakClass::HangulLv
                | GraphemeBreakClass::HangulLvt
        ) | (
            GraphemeBreakClass::HangulLv | GraphemeBreakClass::HangulV,
            GraphemeBreakClass::HangulV | GraphemeBreakClass::HangulT
        ) | (
            GraphemeBreakClass::HangulLvt | GraphemeBreakClass::HangulT,
            GraphemeBreakClass::HangulT
        )
    )
}

fn matches_gb9c_indic_conjunct(chars: &[(usize, char)], idx: usize) -> bool {
    if indic_conjunct_class(chars[idx].1) != IndicConjunctClass::Consonant {
        return false;
    }
    let mut j = idx;
    let mut saw_linker = false;
    while j > 0 {
        j -= 1;
        match indic_conjunct_class(chars[j].1) {
            IndicConjunctClass::Linker => saw_linker = true,
            IndicConjunctClass::Extend => {}
            IndicConjunctClass::Consonant => return saw_linker,
            IndicConjunctClass::None => return false,
        }
    }
    false
}

fn matches_gb11_emoji_zwj(chars: &[(usize, char)], idx: usize) -> bool {
    if grapheme_break_class(chars[idx].1) != GraphemeBreakClass::ExtendedPictographic
        || grapheme_break_class(chars[idx - 1].1) != GraphemeBreakClass::Zwj
    {
        return false;
    }
    let mut j = idx - 1;
    while j > 0 {
        j -= 1;
        match grapheme_break_class(chars[j].1) {
            GraphemeBreakClass::Extend => continue,
            GraphemeBreakClass::ExtendedPictographic => return true,
            _ => return false,
        }
    }
    false
}

fn count_preceding_ri(chars: &[(usize, char)], idx: usize) -> usize {
    let mut count = 0usize;
    let mut j = idx;
    while j > 0 && grapheme_break_class(chars[j - 1].1) == GraphemeBreakClass::RegionalIndicator {
        count += 1;
        j -= 1;
    }
    count
}

/// Classifies a character into UAX #29 [`WordBreakClass`].
pub(crate) fn word_break_class(ch: char) -> WordBreakClass {
    let cp = ch as u32;
    match cp {
        0x000D => WordBreakClass::Cr,
        0x000A => WordBreakClass::Lf,
        0x000B | 0x000C | 0x0085 | 0x2028 | 0x2029 => WordBreakClass::Newline,
        0x200D => WordBreakClass::Zwj,
        0x0027 => WordBreakClass::SingleQuote,
        0x0022 => WordBreakClass::DoubleQuote,
        0x002E | 0x2018 | 0x2019 | 0x2024 | 0xFE52 | 0xFF07 | 0xFF0E => WordBreakClass::MidNumLet,
        0x003A | 0x00B7 | 0x05F4 | 0x2027 | 0xFE13 | 0xFE55 | 0xFF1A => WordBreakClass::MidLetter,
        0x002C | 0x003B | 0x066C | 0xFE50 | 0xFE54 | 0xFF0C | 0xFF1B => WordBreakClass::MidNum,
        0x005F | 0x203F | 0x2040 | 0x2054 | 0xFE33..=0xFE34 | 0xFE4D..=0xFE4F | 0xFF3F => {
            WordBreakClass::ExtendNumLet
        }
        0x0020 | 0x1680 | 0x2000..=0x200A | 0x205F | 0x3000 => WordBreakClass::WSegSpace,
        0x1F1E6..=0x1F1FF => WordBreakClass::RegionalIndicator,
        0x30A1..=0x30FA | 0x30FC..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => {
            WordBreakClass::Katakana
        }
        0x05D0..=0x05EA | 0x05EF..=0x05F2 => WordBreakClass::HebrewLetter,
        _ => classify_word_secondary(ch, cp),
    }
}

fn classify_word_secondary(ch: char, cp: u32) -> WordBreakClass {
    if is_extend_char(cp) || is_spacing_mark_char(cp) {
        return WordBreakClass::Extend;
    }
    if matches!(cp, 0x00AD | 0x200E..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F) {
        return WordBreakClass::Format;
    }
    if ch.is_ascii_digit()
        || matches!(cp, 0x0660..=0x0669 | 0x06F0..=0x06F9 | 0x0966..=0x096F | 0xFF10..=0xFF19)
    {
        return WordBreakClass::Numeric;
    }
    if ch.is_alphabetic() && !matches!(cp, 0x3040..=0x309F | 0x4E00..=0x9FFF | 0x3400..=0x4DBF) {
        return WordBreakClass::ALetter;
    }
    WordBreakClass::Other
}

/// Iterator over UAX #29 Word Boundary segments (WB1-WB16).
pub struct WordBoundaryIter<'a> {
    text: &'a str,
    chars: Vec<(usize, char)>,
    classes: Vec<WordBreakClass>,
    pos: usize,
}

impl<'a> WordBoundaryIter<'a> {
    /// Creates a new UAX #29 word segment iterator over `text`.
    pub fn new(text: &'a str) -> Self {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let classes = chars.iter().map(|&(_, c)| word_break_class(c)).collect();
        Self {
            text,
            chars,
            classes,
            pos: 0,
        }
    }
}

impl<'a> Iterator for WordBoundaryIter<'a> {
    type Item = WordSegment<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.chars.len() {
            return None;
        }
        let start = self.pos;
        let b_start = self.chars[start].0;
        let mut cur = start + 1;
        while cur < self.chars.len() && !is_word_break_at(&self.classes, cur) {
            cur += 1;
        }
        self.pos = cur;
        let b_end = self.chars.get(cur).map(|x| x.0).unwrap_or(self.text.len());
        let is_word_like = self.classes[start..cur].iter().any(|&c| {
            matches!(
                c,
                WordBreakClass::ALetter
                    | WordBreakClass::HebrewLetter
                    | WordBreakClass::Numeric
                    | WordBreakClass::Katakana
            )
        });
        Some(WordSegment {
            byte_start: b_start,
            byte_end: b_end,
            text: &self.text[b_start..b_end],
            is_word_like,
        })
    }
}

/// Convenience helper returning a [`WordBoundaryIter`].
pub fn iter_word_segments(text: &str) -> WordBoundaryIter<'_> {
    WordBoundaryIter::new(text)
}

fn is_wb_ignorable(c: WordBreakClass) -> bool {
    matches!(
        c,
        WordBreakClass::Extend | WordBreakClass::Format | WordBreakClass::Zwj
    )
}

fn prev_non_ignorable_wb(
    classes: &[WordBreakClass],
    mut idx: usize,
) -> Option<(usize, WordBreakClass)> {
    while idx > 0 {
        idx -= 1;
        if !is_wb_ignorable(classes[idx]) {
            return Some((idx, classes[idx]));
        }
    }
    None
}

fn next_non_ignorable_wb(
    classes: &[WordBreakClass],
    mut idx: usize,
) -> Option<(usize, WordBreakClass)> {
    while idx < classes.len() {
        if !is_wb_ignorable(classes[idx]) {
            return Some((idx, classes[idx]));
        }
        idx += 1;
    }
    None
}

fn is_ah_letter(c: WordBreakClass) -> bool {
    matches!(c, WordBreakClass::ALetter | WordBreakClass::HebrewLetter)
}

fn is_word_break_at(classes: &[WordBreakClass], idx: usize) -> bool {
    let (raw_prev, raw_next) = (classes[idx - 1], classes[idx]);
    if raw_prev == WordBreakClass::Cr && raw_next == WordBreakClass::Lf {
        return false;
    }
    if matches!(
        raw_prev,
        WordBreakClass::Newline | WordBreakClass::Cr | WordBreakClass::Lf
    ) || matches!(
        raw_next,
        WordBreakClass::Newline | WordBreakClass::Cr | WordBreakClass::Lf
    ) {
        return true;
    }
    if (raw_prev == WordBreakClass::WSegSpace && raw_next == WordBreakClass::WSegSpace)
        || is_wb_ignorable(raw_next)
        || raw_prev == WordBreakClass::Zwj
    {
        return false;
    }
    let Some((p_idx, prev)) = prev_non_ignorable_wb(classes, idx) else {
        return true;
    };
    if is_word_join_letters(classes, p_idx, prev, idx, raw_next) {
        return false;
    }
    if is_word_join_numbers_and_ext(classes, p_idx, prev, idx, raw_next) {
        return false;
    }
    if prev == WordBreakClass::RegionalIndicator && raw_next == WordBreakClass::RegionalIndicator {
        return count_wb_ri(classes, idx).is_multiple_of(2);
    }
    true
}

fn is_word_join_letters(
    classes: &[WordBreakClass],
    p_idx: usize,
    prev: WordBreakClass,
    idx: usize,
    next: WordBreakClass,
) -> bool {
    let mid_l = |c| {
        matches!(
            c,
            WordBreakClass::MidLetter | WordBreakClass::MidNumLet | WordBreakClass::SingleQuote
        )
    };
    if (is_ah_letter(prev) && is_ah_letter(next))
        || (prev == WordBreakClass::HebrewLetter && next == WordBreakClass::SingleQuote)
    {
        return true;
    }
    if is_ah_letter(prev)
        && mid_l(next)
        && next_non_ignorable_wb(classes, idx + 1).is_some_and(|(_, c)| is_ah_letter(c))
    {
        return true;
    }
    if mid_l(prev)
        && is_ah_letter(next)
        && prev_non_ignorable_wb(classes, p_idx).is_some_and(|(_, c)| is_ah_letter(c))
    {
        return true;
    }
    (prev == WordBreakClass::HebrewLetter
        && next == WordBreakClass::DoubleQuote
        && next_non_ignorable_wb(classes, idx + 1)
            .is_some_and(|(_, c)| c == WordBreakClass::HebrewLetter))
        || (prev == WordBreakClass::DoubleQuote
            && next == WordBreakClass::HebrewLetter
            && prev_non_ignorable_wb(classes, p_idx)
                .is_some_and(|(_, c)| c == WordBreakClass::HebrewLetter))
}

fn is_word_join_numbers_and_ext(
    classes: &[WordBreakClass],
    p_idx: usize,
    prev: WordBreakClass,
    idx: usize,
    next: WordBreakClass,
) -> bool {
    let mid_n = |c| {
        matches!(
            c,
            WordBreakClass::MidNum | WordBreakClass::MidNumLet | WordBreakClass::SingleQuote
        )
    };
    if (prev == WordBreakClass::Numeric && next == WordBreakClass::Numeric)
        || (is_ah_letter(prev) && next == WordBreakClass::Numeric)
        || (prev == WordBreakClass::Numeric && is_ah_letter(next))
        || (prev == WordBreakClass::Katakana && next == WordBreakClass::Katakana)
        || (mid_n(prev)
            && next == WordBreakClass::Numeric
            && prev_non_ignorable_wb(classes, p_idx)
                .is_some_and(|(_, c)| c == WordBreakClass::Numeric))
        || (prev == WordBreakClass::Numeric
            && mid_n(next)
            && next_non_ignorable_wb(classes, idx + 1)
                .is_some_and(|(_, c)| c == WordBreakClass::Numeric))
    {
        return true;
    }
    let ext_join = |c| {
        is_ah_letter(c)
            || matches!(
                c,
                WordBreakClass::Numeric | WordBreakClass::Katakana | WordBreakClass::ExtendNumLet
            )
    };
    (ext_join(prev) && next == WordBreakClass::ExtendNumLet)
        || (prev == WordBreakClass::ExtendNumLet && ext_join(next))
}

fn count_wb_ri(classes: &[WordBreakClass], mut k: usize) -> usize {
    let mut count = 0usize;
    while let Some((ri_idx, c)) = prev_non_ignorable_wb(classes, k) {
        if c == WordBreakClass::RegionalIndicator {
            count += 1;
            k = ri_idx;
        } else {
            break;
        }
    }
    count
}

/// Classifies a character into UAX #29 [`SentenceBreakClass`].
pub(crate) fn sentence_break_class(ch: char) -> SentenceBreakClass {
    let cp = ch as u32;
    match cp {
        0x000D => SentenceBreakClass::Cr,
        0x000A => SentenceBreakClass::Lf,
        0x0085 | 0x2028 | 0x2029 => SentenceBreakClass::Sep,
        0x002E | 0x2024 | 0xFE52 | 0xFF0E => SentenceBreakClass::ATerm,
        0x0021 | 0x003F | 0x0589 | 0x061F | 0x06D4 | 0x0964..=0x0965 | 0x3002 | 0xFF01 | 0xFF1F => {
            SentenceBreakClass::STerm
        }
        0x002C | 0x002D | 0x003A | 0x055D | 0x060C | 0x3001 | 0xFF0C | 0xFF1A => {
            SentenceBreakClass::SContinue
        }
        0x0022
        | 0x0027..=0x0029
        | 0x005B
        | 0x005D
        | 0x007B
        | 0x007D
        | 0x00AB
        | 0x00BB
        | 0x2018..=0x201F
        | 0x300C..=0x3011
        | 0xFF08..=0xFF09 => SentenceBreakClass::Close,
        0x0009 | 0x000B..=0x000C | 0x0020 | 0x00A0 | 0x2000..=0x200A | 0x3000 => {
            SentenceBreakClass::Sp
        }
        _ => classify_sentence_secondary(ch, cp),
    }
}

fn classify_sentence_secondary(ch: char, cp: u32) -> SentenceBreakClass {
    if is_extend_char(cp) || is_spacing_mark_char(cp) {
        SentenceBreakClass::Extend
    } else if matches!(cp, 0x00AD | 0x200C | 0x200D | 0x2060..=0x206F) {
        SentenceBreakClass::Format
    } else if ch.is_numeric() {
        SentenceBreakClass::Numeric
    } else if ch.is_lowercase() {
        SentenceBreakClass::Lower
    } else if ch.is_uppercase() {
        SentenceBreakClass::Upper
    } else if ch.is_alphabetic() {
        SentenceBreakClass::OLetter
    } else {
        SentenceBreakClass::Other
    }
}

/// Iterator over UAX #29 Sentence Boundary segments (SB1-SB12).
pub struct SentenceBoundaryIter<'a> {
    text: &'a str,
    chars: Vec<(usize, char)>,
    classes: Vec<SentenceBreakClass>,
    pos: usize,
}

impl<'a> SentenceBoundaryIter<'a> {
    /// Creates a new UAX #29 sentence iterator over `text`.
    pub fn new(text: &'a str) -> Self {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let classes = chars
            .iter()
            .map(|&(_, c)| sentence_break_class(c))
            .collect();
        Self {
            text,
            chars,
            classes,
            pos: 0,
        }
    }
}

impl<'a> Iterator for SentenceBoundaryIter<'a> {
    type Item = SentenceSegment<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.chars.len() {
            return None;
        }
        let b_start = self.chars[self.pos].0;
        let mut cur = self.pos + 1;
        while cur < self.chars.len() && !is_sentence_break_at(&self.classes, cur) {
            cur += 1;
        }
        self.pos = cur;
        let b_end = self.chars.get(cur).map(|x| x.0).unwrap_or(self.text.len());
        Some(SentenceSegment {
            byte_start: b_start,
            byte_end: b_end,
            text: &self.text[b_start..b_end],
        })
    }
}

/// Convenience helper returning a [`SentenceBoundaryIter`].
pub fn iter_sentence_segments(text: &str) -> SentenceBoundaryIter<'_> {
    SentenceBoundaryIter::new(text)
}

fn is_sentence_break_at(classes: &[SentenceBreakClass], idx: usize) -> bool {
    let (raw_prev, raw_next) = (classes[idx - 1], classes[idx]);
    if raw_prev == SentenceBreakClass::Cr && raw_next == SentenceBreakClass::Lf {
        return false;
    }
    if matches!(
        raw_prev,
        SentenceBreakClass::Sep | SentenceBreakClass::Cr | SentenceBreakClass::Lf
    ) {
        return true;
    }
    if matches!(
        raw_next,
        SentenceBreakClass::Extend | SentenceBreakClass::Format
    ) {
        return false;
    }
    let Some(t_idx) = find_preceding_sentence_terminator(classes, idx) else {
        return false;
    };
    let term = classes[t_idx];
    if term == SentenceBreakClass::ATerm && raw_next == SentenceBreakClass::Numeric {
        return false;
    }
    if term == SentenceBreakClass::ATerm
        && raw_next == SentenceBreakClass::Upper
        && t_idx == idx - 1
        && prev_sb_non_ignorable(classes, t_idx)
            .is_some_and(|c| matches!(c, SentenceBreakClass::Upper | SentenceBreakClass::Lower))
    {
        return false;
    }
    if matches!(
        raw_next,
        SentenceBreakClass::SContinue
            | SentenceBreakClass::ATerm
            | SentenceBreakClass::STerm
            | SentenceBreakClass::Close
            | SentenceBreakClass::Sp
            | SentenceBreakClass::Sep
            | SentenceBreakClass::Cr
            | SentenceBreakClass::Lf
    ) {
        return false;
    }
    !(term == SentenceBreakClass::ATerm && next_is_lowercase_after_sp(classes, idx))
}

fn prev_sb_non_ignorable(
    classes: &[SentenceBreakClass],
    mut idx: usize,
) -> Option<SentenceBreakClass> {
    while idx > 0 {
        idx -= 1;
        if !matches!(
            classes[idx],
            SentenceBreakClass::Extend | SentenceBreakClass::Format
        ) {
            return Some(classes[idx]);
        }
    }
    None
}

fn find_preceding_sentence_terminator(
    classes: &[SentenceBreakClass],
    mut k: usize,
) -> Option<usize> {
    while k > 0 {
        k -= 1;
        match classes[k] {
            SentenceBreakClass::Extend
            | SentenceBreakClass::Format
            | SentenceBreakClass::Sp
            | SentenceBreakClass::Close => continue,
            SentenceBreakClass::ATerm | SentenceBreakClass::STerm => return Some(k),
            _ => return None,
        }
    }
    None
}

fn next_is_lowercase_after_sp(classes: &[SentenceBreakClass], mut idx: usize) -> bool {
    while idx < classes.len() {
        match classes[idx] {
            SentenceBreakClass::Sp
            | SentenceBreakClass::Close
            | SentenceBreakClass::Extend
            | SentenceBreakClass::Format => idx += 1,
            SentenceBreakClass::Lower => return true,
            _ => return false,
        }
    }
    false
}

/// Classifies a character into UAX #14 [`LineBreakClass`].
pub(crate) fn line_break_class(ch: char) -> LineBreakClass {
    let cp = ch as u32;
    match cp {
        0x000D => LineBreakClass::Cr,
        0x000A => LineBreakClass::Lf,
        0x000B | 0x000C | 0x2028 | 0x2029 => LineBreakClass::Bk,
        0x0085 => LineBreakClass::Nl,
        0x0020 => LineBreakClass::Sp,
        0x200B => LineBreakClass::Zw,
        0x200D => LineBreakClass::Zwj,
        0x2060 | 0xFEFF => LineBreakClass::Wj,
        0x00A0 | 0x2011 | 0x202F => LineBreakClass::Gl,
        0x002D => LineBreakClass::Hy,
        0x0009 | 0x00AD | 0x2010 | 0x2013 | 0x2014 | 0x2000..=0x200A => LineBreakClass::Ba,
        0x0028 | 0x005B | 0x007B | 0x3008 | 0x300A | 0x300C | 0x300E | 0x3010 | 0x3014 | 0xFF08
        | 0xFF3B | 0xFF5B => LineBreakClass::Op,
        0x0029 | 0x005D => LineBreakClass::Cp,
        0x007D | 0x3001 | 0x3002 | 0x3009 | 0x300B | 0x300D | 0x300F | 0x3011 | 0x3015 | 0xFF09
        | 0xFF0C | 0xFF0E | 0xFF3D | 0xFF5D => LineBreakClass::Cl,
        0x0021 | 0x003F | 0xFF01 | 0xFF1F => LineBreakClass::Ex,
        0x0022 | 0x0027 | 0x2018..=0x201F => LineBreakClass::Qu,
        0x002C | 0x002E | 0x003A | 0x003B => LineBreakClass::Is,
        0x002F => LineBreakClass::Sy,
        0x2024..=0x2026 => LineBreakClass::In,
        0x0024 | 0x00A3 | 0x00A5 | 0x20AC => LineBreakClass::Pr,
        0x0025 | 0x00B0 | 0x2030 => LineBreakClass::Po,
        _ => classify_line_break_secondary(ch, cp),
    }
}

fn classify_line_break_secondary(ch: char, cp: u32) -> LineBreakClass {
    if is_extend_char(cp) {
        return LineBreakClass::Cm;
    }
    if matches!(
        cp,
        0x3041
            | 0x3043
            | 0x3045
            | 0x3047
            | 0x3049
            | 0x3063
            | 0x3083
            | 0x3085
            | 0x3087
            | 0x308E
            | 0x30A1
            | 0x30A3
            | 0x30A5
            | 0x30A7
            | 0x30A9
            | 0x30C3
            | 0x30E3
            | 0x30E5
            | 0x30E7
            | 0x30EE
            | 0x30FC
    ) {
        return LineBreakClass::Cj;
    }
    match cp {
        0x3005 | 0x303B..=0x303C | 0x309D..=0x309E | 0x30FD..=0x30FE => LineBreakClass::Ns,
        0x1F1E6..=0x1F1FF => LineBreakClass::Ri,
        0x1F3FB..=0x1F3FF => LineBreakClass::Em,
        0xAC00..=0xD7A3 => {
            if (cp - 0xAC00).is_multiple_of(28) {
                LineBreakClass::H2
            } else {
                LineBreakClass::H3
            }
        }
        0x1100..=0x115F => LineBreakClass::Jl,
        0x1160..=0x11A7 => LineBreakClass::Jv,
        0x11A8..=0x11FF => LineBreakClass::Jt,
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F => LineBreakClass::Id,
        _ if is_extended_pictographic(cp) => LineBreakClass::Eb,
        _ if ch.is_ascii_digit() || matches!(cp, 0x0660..=0x0669 | 0x06F0..=0x06F9) => {
            LineBreakClass::Nu
        }
        _ => LineBreakClass::Al,
    }
}

/// Iterator over UAX #14 line break opportunities (LB1-LB31).
pub struct LineBreakIter<'a> {
    text: &'a str,
    chars: Vec<(usize, char)>,
    classes: Vec<LineBreakClass>,
    cursor: usize,
    emitted_eot: bool,
}

impl<'a> LineBreakIter<'a> {
    /// Creates a new UAX #14 line break opportunity iterator over `text`.
    pub fn new(text: &'a str) -> Self {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let classes = chars.iter().map(|&(_, c)| line_break_class(c)).collect();
        Self {
            text,
            chars,
            classes,
            cursor: 1,
            emitted_eot: text.is_empty(),
        }
    }
}

impl<'a> Iterator for LineBreakIter<'a> {
    type Item = BreakOpportunity;

    fn next(&mut self) -> Option<Self::Item> {
        while self.cursor < self.chars.len() {
            let idx = self.cursor;
            self.cursor += 1;
            if let Some(kind) = evaluate_line_break_at(&self.classes, idx) {
                return Some(BreakOpportunity {
                    byte_offset: self.chars[idx].0,
                    kind,
                });
            }
        }
        if !self.emitted_eot {
            self.emitted_eot = true;
            return Some(BreakOpportunity {
                byte_offset: self.text.len(),
                kind: LineBreakKind::Mandatory,
            });
        }
        None
    }
}

/// Convenience helper returning a [`LineBreakIter`].
pub fn iter_line_break_opportunities(text: &str) -> LineBreakIter<'_> {
    LineBreakIter::new(text)
}

fn evaluate_line_break_at(classes: &[LineBreakClass], idx: usize) -> Option<LineBreakKind> {
    let (prev, next) = (classes[idx - 1], classes[idx]);
    if prev == LineBreakClass::Cr && next == LineBreakClass::Lf {
        return None;
    }
    if matches!(
        prev,
        LineBreakClass::Bk | LineBreakClass::Cr | LineBreakClass::Lf | LineBreakClass::Nl
    ) {
        return Some(LineBreakKind::Mandatory);
    }
    if matches!(
        next,
        LineBreakClass::Bk
            | LineBreakClass::Cr
            | LineBreakClass::Lf
            | LineBreakClass::Nl
            | LineBreakClass::Sp
            | LineBreakClass::Zw
    ) {
        return None;
    }
    if prev == LineBreakClass::Zw {
        return Some(LineBreakKind::Allowed);
    }
    if matches!(
        prev,
        LineBreakClass::Zwj | LineBreakClass::Wj | LineBreakClass::Gl
    ) || matches!(
        next,
        LineBreakClass::Cm | LineBreakClass::Zwj | LineBreakClass::Wj
    ) || (next == LineBreakClass::Gl && prev != LineBreakClass::Sp)
    {
        return None;
    }
    evaluate_line_break_kinsoku_and_pairs(classes, idx, prev, next)
}

fn evaluate_line_break_kinsoku_and_pairs(
    classes: &[LineBreakClass],
    idx: usize,
    prev: LineBreakClass,
    next: LineBreakClass,
) -> Option<LineBreakKind> {
    if matches!(
        next,
        LineBreakClass::Cl
            | LineBreakClass::Cp
            | LineBreakClass::Ex
            | LineBreakClass::Is
            | LineBreakClass::Sy
    ) || (matches!(
        next,
        LineBreakClass::Ns | LineBreakClass::Cj | LineBreakClass::In
    ) && prev != LineBreakClass::Sp)
        || prev == LineBreakClass::Op
        || (prev == LineBreakClass::Eb && next == LineBreakClass::Em)
        || is_hangul_no_break(prev, next)
    {
        return None;
    }
    if prev == LineBreakClass::Sp
        || (matches!(prev, LineBreakClass::Ba | LineBreakClass::Hy) && next != LineBreakClass::Nu)
        || matches!(
            prev,
            LineBreakClass::Id
                | LineBreakClass::Cj
                | LineBreakClass::H2
                | LineBreakClass::H3
                | LineBreakClass::Eb
        )
        || matches!(
            next,
            LineBreakClass::Id
                | LineBreakClass::H2
                | LineBreakClass::H3
                | LineBreakClass::Jl
                | LineBreakClass::Eb
        )
    {
        return Some(LineBreakKind::Allowed);
    }
    (prev == LineBreakClass::Ri
        && next == LineBreakClass::Ri
        && count_lb_ri(classes, idx).is_multiple_of(2))
    .then_some(LineBreakKind::Allowed)
}

fn count_lb_ri(classes: &[LineBreakClass], mut k: usize) -> usize {
    let mut count = 0usize;
    while k > 0 && classes[k - 1] == LineBreakClass::Ri {
        count += 1;
        k -= 1;
    }
    count
}

fn is_hangul_no_break(prev: LineBreakClass, next: LineBreakClass) -> bool {
    matches!(
        (prev, next),
        (
            LineBreakClass::Jl,
            LineBreakClass::Jl | LineBreakClass::Jv | LineBreakClass::H2 | LineBreakClass::H3
        ) | (
            LineBreakClass::Jv | LineBreakClass::H2,
            LineBreakClass::Jv | LineBreakClass::Jt
        ) | (LineBreakClass::Jt | LineBreakClass::H3, LineBreakClass::Jt)
    )
}
