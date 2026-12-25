// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deep Korean Hangul linguistic engine: Hangul Jamo NFD/NFC decomposition and composition,
//! Batchim (종성) consonant assimilation & palatalization analyzer (비음화, 유음화, 구개음화,
//! 경음화, 거센소리되기, 연음화), complete 10-pair Josa harmony verifier (including `ㄹ`-batchim
//! `으로/로`), bound-noun & auxiliary-verb spacing analyzer, and Korean confusable checker.

use crate::korean::FinalSound;

const HANGUL_S_BASE: u32 = 0xAC00;
const HANGUL_S_END: u32 = 0xD7A3;
const HANGUL_L_BASE: u32 = 0x1100;
const HANGUL_V_BASE: u32 = 0x1161;
const HANGUL_T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;

/// Decomposed components of a precomposed Hangul syllable (`U+AC00..=U+D7A3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HangulSyllable {
    pub choseong: u8,
    pub jungseong: u8,
    pub jongseong: u8,
}

impl HangulSyllable {
    /// Composes this syllable back into a precomposed Hangul character.
    pub fn compose(self) -> Option<char> {
        compose_syllable(self.choseong, self.jungseong, self.jongseong)
    }

    /// Returns true if this syllable has a final consonant (받침).
    pub fn has_batchim(self) -> bool {
        self.jongseong != 0
    }

    /// Returns true if the final consonant is `ㄹ` (jongseong index 8).
    pub fn has_rieul_batchim(self) -> bool {
        self.jongseong == 8
    }

    /// Returns the `FinalSound` classification used for Josa selection.
    pub fn final_sound(self) -> FinalSound {
        match self.jongseong {
            0 => FinalSound::NoBatchim,
            8 => FinalSound::RieulBatchim,
            _ => FinalSound::NonRieulBatchim,
        }
    }
}

/// Decomposes a precomposed Hangul syllable into `(choseong, jungseong, jongseong)`.
pub fn decompose_syllable(ch: char) -> Option<HangulSyllable> {
    let cp = ch as u32;
    if !(HANGUL_S_BASE..=HANGUL_S_END).contains(&cp) {
        return None;
    }
    let idx = cp - HANGUL_S_BASE;
    Some(HangulSyllable {
        choseong: (idx / N_COUNT) as u8,
        jungseong: ((idx % N_COUNT) / T_COUNT) as u8,
        jongseong: (idx % T_COUNT) as u8,
    })
}

/// Composes `(choseong, jungseong, jongseong)` indices into a precomposed Hangul syllable.
pub fn compose_syllable(choseong: u8, jungseong: u8, jongseong: u8) -> Option<char> {
    let (l, v, t) = (
        u32::from(choseong),
        u32::from(jungseong),
        u32::from(jongseong),
    );
    if l >= L_COUNT || v >= V_COUNT || t >= T_COUNT {
        return None;
    }
    char::from_u32(HANGUL_S_BASE + l * N_COUNT + v * T_COUNT + t)
}

/// Maps a choseong index (`0..19`) to its Unicode Hangul Compatibility Jamo (`ㄱ..ㅎ`).
pub fn choseong_to_compat_jamo(idx: u8) -> Option<char> {
    const TABLE: [char; 19] = [
        'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ',
        'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    TABLE.get(usize::from(idx)).copied()
}

/// Maps a jungseong index (`0..21`) to its Unicode Hangul Compatibility Jamo (`ㅏ..ㅣ`).
pub fn jungseong_to_compat_jamo(idx: u8) -> Option<char> {
    const TABLE: [char; 21] = [
        'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ',
        'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
    ];
    TABLE.get(usize::from(idx)).copied()
}

/// Maps a non-zero jongseong index (`1..28`) to its Unicode Hangul Compatibility Jamo.
pub fn jongseong_to_compat_jamo(idx: u8) -> Option<char> {
    const TABLE: [char; 27] = [
        'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ',
        'ㅁ', 'ㅂ', 'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    idx.checked_sub(1)
        .and_then(|i| TABLE.get(usize::from(i)).copied())
}

/// Decomposes all Hangul syllables in `text` into Hangul Compatibility Jamo (`U+3131..U+3163`).
pub fn decompose_to_compat_jamo(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if let Some(s) = decompose_syllable(ch) {
            if let Some(c) = choseong_to_compat_jamo(s.choseong) {
                out.push(c);
            }
            if let Some(v) = jungseong_to_compat_jamo(s.jungseong) {
                out.push(v);
            }
            if let Some(t) = jongseong_to_compat_jamo(s.jongseong) {
                out.push(t);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Extracts the initial consonant (초성) string for all Hangul syllables in `text`.
pub fn extract_chosung(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(s) = decompose_syllable(ch) {
            if let Some(c) = choseong_to_compat_jamo(s.choseong) {
                out.push(c);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Returns true if `haystack` contains a contiguous chosung subsequence matching `query`.
pub fn matches_chosung(haystack: &str, chosung_query: &str) -> bool {
    if chosung_query.is_empty() {
        return true;
    }
    let normalized_query = extract_chosung(chosung_query);
    extract_chosung(haystack).contains(&normalized_query)
}

/// Decomposes all precomposed Hangul syllables in `text` into Unicode Hangul Jamo NFD sequences.
pub fn decompose_hangul_nfd(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if let Some(s) = decompose_syllable(ch) {
            if let Some(lc) = char::from_u32(HANGUL_L_BASE + u32::from(s.choseong)) {
                out.push(lc);
            }
            if let Some(vc) = char::from_u32(HANGUL_V_BASE + u32::from(s.jungseong)) {
                out.push(vc);
            }
            if s.jongseong != 0 {
                if let Some(tc) = char::from_u32(HANGUL_T_BASE + u32::from(s.jongseong)) {
                    out.push(tc);
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Composes Unicode Hangul Jamo NFD sequences (`L + V (+ T)`) back into NFC syllables.
pub fn compose_hangul_nfc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (String::with_capacity(text.len()), 0usize);
    while i < chars.len() {
        if let Some((comp, step)) = try_compose_at(&chars, i) {
            out.push(comp);
            i += step;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn try_compose_at(chars: &[char], i: usize) -> Option<(char, usize)> {
    let lcp = chars[i] as u32;
    let vcp = *chars.get(i + 1)? as u32;
    if !(HANGUL_L_BASE..HANGUL_L_BASE + L_COUNT).contains(&lcp)
        || !(HANGUL_V_BASE..HANGUL_V_BASE + V_COUNT).contains(&vcp)
    {
        return None;
    }
    let next_t = chars.get(i + 2).and_then(|&c| {
        let tcp = c as u32;
        ((HANGUL_T_BASE + 1)..HANGUL_T_BASE + T_COUNT)
            .contains(&tcp)
            .then(|| (tcp - HANGUL_T_BASE) as u8)
    });
    let comp = compose_syllable(
        (lcp - HANGUL_L_BASE) as u8,
        (vcp - HANGUL_V_BASE) as u8,
        next_t.unwrap_or(0),
    )?;
    Some((comp, if next_t.is_some() { 3 } else { 2 }))
}

/// Classification of Korean phonological assimilation and consonant-change rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhonologicalRuleKind {
    Palatalization,
    Liquidization,
    Nasalization,
    Aspiration,
    Tensification,
    Liaison,
}

/// Single phonological transition detected between adjacent Hangul syllables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhonologicalEvent {
    pub syllable_index: usize,
    pub rule: PhonologicalRuleKind,
    pub surface_pair: String,
    pub pronounced_pair: String,
    pub description: &'static str,
}

type BoundaryResult = (
    PhonologicalRuleKind,
    HangulSyllable,
    HangulSyllable,
    &'static str,
);

/// Analyzes Hangul consonant assimilation across adjacent syllables and returns all events.
pub fn analyze_phonology(word: &str) -> Vec<PhonologicalEvent> {
    let chars: Vec<char> = word.chars().collect();
    let mut events = Vec::new();
    for idx in 0..chars.len().saturating_sub(1) {
        let (Some(l), Some(r)) = (
            decompose_syllable(chars[idx]),
            decompose_syllable(chars[idx + 1]),
        ) else {
            continue;
        };
        if let Some((rule, nl, nr, desc)) = apply_boundary_phonology(l, r) {
            if let (Some(cl), Some(cr)) = (nl.compose(), nr.compose()) {
                events.push(PhonologicalEvent {
                    syllable_index: idx,
                    rule,
                    surface_pair: [chars[idx], chars[idx + 1]].iter().collect(),
                    pronounced_pair: [cl, cr].iter().collect(),
                    description: desc,
                });
            }
        }
    }
    events
}

/// Produces the standard phonetic surface realization of a Korean word.
pub fn pronounce_korean(word: &str) -> String {
    let mut chars: Vec<char> = word.chars().collect();
    for idx in 0..chars.len().saturating_sub(1) {
        let (Some(l), Some(r)) = (
            decompose_syllable(chars[idx]),
            decompose_syllable(chars[idx + 1]),
        ) else {
            continue;
        };
        if let Some((_, nl, nr, _)) = apply_boundary_phonology(l, r) {
            if let (Some(cl), Some(cr)) = (nl.compose(), nr.compose()) {
                chars[idx] = cl;
                chars[idx + 1] = cr;
            }
        }
    }
    chars.into_iter().collect()
}

fn apply_boundary_phonology(l: HangulSyllable, r: HangulSyllable) -> Option<BoundaryResult> {
    if l.jongseong == 0 {
        return None;
    }
    try_palatalization(l, r)
        .or_else(|| try_liquidization(l, r))
        .or_else(|| try_nasalization(l, r))
        .or_else(|| try_aspiration(l, r))
        .or_else(|| try_tensification(l, r))
        .or_else(|| try_liaison(l, r))
}

fn try_palatalization(l: HangulSyllable, r: HangulSyllable) -> Option<BoundaryResult> {
    if r.jungseong != 20 {
        return None;
    }
    let nc = match (l.jongseong, r.choseong) {
        (7, 11) => 12,
        (25, 11) | (7, 18) => 14,
        _ => return None,
    };
    Some((
        PhonologicalRuleKind::Palatalization,
        HangulSyllable { jongseong: 0, ..l },
        HangulSyllable { choseong: nc, ..r },
        "구개음화 (ㄷ/ㅌ + 이/히 -> ㅈ/ㅊ)",
    ))
}

fn try_liquidization(l: HangulSyllable, r: HangulSyllable) -> Option<BoundaryResult> {
    ((l.jongseong == 4 && r.choseong == 5) || (l.jongseong == 8 && r.choseong == 2)).then_some((
        PhonologicalRuleKind::Liquidization,
        HangulSyllable { jongseong: 8, ..l },
        HangulSyllable { choseong: 5, ..r },
        "유음화 (ㄴ+ㄹ / ㄹ+ㄴ -> ㄹ+ㄹ)",
    ))
}

fn try_nasalization(l: HangulSyllable, r: HangulSyllable) -> Option<BoundaryResult> {
    if matches!(r.choseong, 2 | 6) {
        let nj = match l.jongseong {
            1 | 2 | 24 => 21,
            7 | 19 | 20 | 22 | 23 | 25 => 4,
            17 | 26 => 16,
            _ => return None,
        };
        return Some((
            PhonologicalRuleKind::Nasalization,
            HangulSyllable { jongseong: nj, ..l },
            r,
            "비음화 (장애음 + ㄴ/ㅁ -> 비음)",
        ));
    }
    if r.choseong == 5 {
        let (nj, desc) = match l.jongseong {
            16 | 21 => (l.jongseong, "비음화 (ㅁ/ㅇ + ㄹ -> ㅁ/ㅇ + ㄴ)"),
            1 | 2 | 24 => (21, "상호동화 비음화 (ㄱ + ㄹ -> ㅇ + ㄴ)"),
            17 | 26 => (16, "상호동화 비음화 (ㅂ + ㄹ -> ㅁ + ㄴ)"),
            _ => return None,
        };
        return Some((
            PhonologicalRuleKind::Nasalization,
            HangulSyllable { jongseong: nj, ..l },
            HangulSyllable { choseong: 2, ..r },
            desc,
        ));
    }
    None
}

fn try_aspiration(l: HangulSyllable, r: HangulSyllable) -> Option<BoundaryResult> {
    if matches!(l.jongseong, 27 | 6 | 15) {
        let asp = match r.choseong {
            0 => 15,
            3 => 16,
            7 => 17,
            12 => 14,
            _ => return None,
        };
        let rem = match l.jongseong {
            6 => 4,
            15 => 8,
            _ => 0,
        };
        return Some((
            PhonologicalRuleKind::Aspiration,
            HangulSyllable {
                jongseong: rem,
                ..l
            },
            HangulSyllable { choseong: asp, ..r },
            "거센소리되기 (ㅎ + ㄱ/ㄷ/ㅂ/ㅈ)",
        ));
    }
    if r.choseong == 18 {
        let asp = match l.jongseong {
            1 => 15,
            7 => 16,
            17 => 17,
            22 => 14,
            _ => return None,
        };
        return Some((
            PhonologicalRuleKind::Aspiration,
            HangulSyllable { jongseong: 0, ..l },
            HangulSyllable { choseong: asp, ..r },
            "거센소리되기 (ㄱ/ㄷ/ㅂ/ㅈ + ㅎ)",
        ));
    }
    None
}

fn try_tensification(l: HangulSyllable, r: HangulSyllable) -> Option<BoundaryResult> {
    if !matches!(
        l.jongseong,
        1 | 2 | 7 | 17 | 19 | 20 | 22 | 23 | 24 | 25 | 26
    ) {
        return None;
    }
    let tc = match r.choseong {
        0 => 1,
        3 => 4,
        7 => 8,
        9 => 10,
        12 => 13,
        _ => return None,
    };
    Some((
        PhonologicalRuleKind::Tensification,
        l,
        HangulSyllable { choseong: tc, ..r },
        "경음화 (장애음 받침 뒤 된소리)",
    ))
}

fn try_liaison(l: HangulSyllable, r: HangulSyllable) -> Option<BoundaryResult> {
    if r.choseong != 11 {
        return None;
    }
    let sc = match l.jongseong {
        1 => 0,
        2 => 1,
        4 => 2,
        7 => 3,
        8 => 5,
        16 => 6,
        17 => 7,
        19 => 9,
        20 => 10,
        22 => 12,
        23 => 14,
        24 => 15,
        25 => 16,
        26 => 17,
        _ => return None,
    };
    Some((
        PhonologicalRuleKind::Liaison,
        HangulSyllable { jongseong: 0, ..l },
        HangulSyllable { choseong: sc, ..r },
        "연음화 (받침 + 모음 초성 ㅇ)",
    ))
}

/// Complete set of 10 Korean Josa pairs with phonological batchim harmony rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JosaPair {
    EunNeun,
    IGa,
    EulReul,
    GwaWa,
    EuroRo,
    AYa,
    IraRa,
    IrangRang,
    IeyoYeyo,
    InaNa,
}

impl JosaPair {
    /// Returns `(batchim_form, vowel_form, rieul_uses_vowel_form)`.
    pub const fn forms(self) -> (&'static str, &'static str, bool) {
        match self {
            Self::EunNeun => ("은", "는", false),
            Self::IGa => ("이", "가", false),
            Self::EulReul => ("을", "를", false),
            Self::GwaWa => ("과", "와", false),
            Self::EuroRo => ("으로", "로", true),
            Self::AYa => ("아", "야", false),
            Self::IraRa => ("이라", "라", false),
            Self::IrangRang => ("이랑", "랑", false),
            Self::IeyoYeyo => ("이에요", "예요", false),
            Self::InaNa => ("이나", "나", false),
        }
    }

    /// Selects the harmonizing particle form for `stem`.
    pub fn select(self, stem: &str) -> &'static str {
        let (with_bat, without_bat, rieul_as_vowel) = self.forms();
        match infer_korean_final_sound(stem).unwrap_or(FinalSound::NoBatchim) {
            FinalSound::NoBatchim => without_bat,
            FinalSound::RieulBatchim => {
                if rieul_as_vowel {
                    without_bat
                } else {
                    with_bat
                }
            }
            FinalSound::NonRieulBatchim => with_bat,
        }
    }
}

/// Infers the phonological final sound of a Korean stem, Arabic number, or Latin acronym.
pub fn infer_korean_final_sound(stem: &str) -> Option<FinalSound> {
    let trimmed = stem.trim_end_matches([')', ']', '}', '"', '\'', '”', '’', '」', '』']);
    let last = trimmed.chars().last()?;
    if let Some(syl) = decompose_syllable(last) {
        return Some(syl.final_sound());
    }
    if last.is_ascii_digit() {
        return Some(infer_numeric_final_sound(trimmed));
    }
    last.is_ascii_alphabetic()
        .then(|| infer_latin_final_sound(trimmed, last))
}

fn infer_numeric_final_sound(trimmed: &str) -> FinalSound {
    let mut rev_digits = trimmed.chars().rev().take_while(|c| c.is_ascii_digit());
    let last = rev_digits.next().unwrap_or('0');
    if rev_digits.next().is_some() && last == '0' {
        return FinalSound::NonRieulBatchim;
    }
    match last {
        '1' | '7' | '8' => FinalSound::RieulBatchim,
        '0' | '3' | '6' => FinalSound::NonRieulBatchim,
        _ => FinalSound::NoBatchim,
    }
}

fn infer_latin_final_sound(trimmed: &str, last: char) -> FinalSound {
    let u = trimmed.to_ascii_uppercase();
    if ["HTML", "XML", "SQL", "URL", "YAML", "TOML"]
        .iter()
        .any(|s| u.ends_with(s))
    {
        return FinalSound::RieulBatchim;
    }
    if ["JSON", "RAM", "ROM", "DOM", "LLVM"]
        .iter()
        .any(|s| u.ends_with(s))
    {
        return FinalSound::NonRieulBatchim;
    }
    match last.to_ascii_uppercase() {
        'L' => FinalSound::RieulBatchim,
        'M' | 'N' => FinalSound::NonRieulBatchim,
        _ => FinalSound::NoBatchim,
    }
}

/// Result of verifying a `(stem, particle)` combination against all 10 Josa pairs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JosaVerification {
    pub pair: JosaPair,
    pub is_valid: bool,
    pub expected: &'static str,
    pub actual: String,
    pub corrected_form: String,
}

/// Verifies whether `particle` harmonizes with `stem` across all 10 Josa pairs.
pub fn verify_josa(stem: &str, particle: &str) -> Option<JosaVerification> {
    const ALL: [JosaPair; 10] = [
        JosaPair::EunNeun,
        JosaPair::IGa,
        JosaPair::EulReul,
        JosaPair::GwaWa,
        JosaPair::EuroRo,
        JosaPair::AYa,
        JosaPair::IraRa,
        JosaPair::IrangRang,
        JosaPair::IeyoYeyo,
        JosaPair::InaNa,
    ];
    for pair in ALL {
        let (bat, vow, _) = pair.forms();
        if particle == bat || particle == vow {
            let expected = pair.select(stem);
            return Some(JosaVerification {
                pair,
                is_valid: particle == expected,
                expected,
                actual: particle.to_string(),
                corrected_form: format!("{}{}", stem, expected),
            });
        }
    }
    None
}

/// Attaches the harmonizing particle of `pair` to `stem`.
pub fn attach_josa(stem: &str, pair: JosaPair) -> String {
    format!("{}{}", stem, pair.select(stem))
}

/// Category of deep Korean linguistic issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KoreanLinguisticKind {
    JosaHarmony,
    BoundNounSpacing,
    AuxiliaryVerbSpacing,
    ConfusableOrthography,
}

/// Detailed Korean linguistic proofing issue with byte span and suggested replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KoreanLinguisticIssue {
    pub kind: KoreanLinguisticKind,
    pub byte_start: usize,
    pub byte_end: usize,
    pub rule_id: &'static str,
    pub message: String,
    pub replacement: String,
}

/// Runs complete Korean linguistic verification (Josa, bound nouns, auxiliary verbs, confusables).
pub fn analyze_korean_text(text: &str) -> Vec<KoreanLinguisticIssue> {
    if !text
        .chars()
        .any(|c| (HANGUL_S_BASE..=HANGUL_S_END).contains(&(c as u32)))
    {
        return Vec::new();
    }
    let tokens = tokenize_korean_spans(text);
    let mut issues = Vec::new();
    check_confusable_phrases(&tokens, &mut issues);
    for &(start, _end, tok) in &tokens {
        let clean = trim_korean_punct(tok);
        if clean.is_empty() {
            continue;
        }
        check_token_confusables(clean, start, &mut issues);
        check_bound_noun_spacing(clean, start, &mut issues);
        check_auxiliary_verb_spacing(clean, start, &mut issues);
        check_token_josa_harmony(clean, start, start + clean.len(), &mut issues);
    }
    issues.sort_by_key(|i| (i.byte_start, i.byte_end));
    dedup_issues(issues)
}

fn tokenize_korean_spans(text: &str) -> Vec<(usize, usize, &str)> {
    let (mut out, mut cursor) = (Vec::new(), 0usize);
    for raw in text.split_whitespace() {
        if let Some(rel) = text[cursor..].find(raw) {
            let s = cursor + rel;
            out.push((s, s + raw.len(), raw));
            cursor = s + raw.len();
        }
    }
    out
}

fn trim_korean_punct(tok: &str) -> &str {
    tok.trim_end_matches([
        '.', ',', '!', '?', ';', ':', '。', '、', '”', '’', '"', '\'',
    ])
}

fn check_bound_noun_spacing(tok: &str, tok_start: usize, out: &mut Vec<KoreanLinguisticIssue>) {
    const BOUND_NOUNS: [&str; 11] = [
        "따름", "만큼", "대로", "것", "수", "때", "줄", "뿐", "지", "데", "바",
    ];
    const EXCLUSIONS: [&str; 22] = [
        "할수록",
        "그때",
        "한때",
        "이것",
        "그것",
        "저것",
        "아무것",
        "어느것",
        "그대로",
        "이대로",
        "절대로",
        "반대로",
        "마음대로",
        "그만큼",
        "이만큼",
        "그뿐",
        "너뿐",
        "나뿐",
        "그런데",
        "한데",
        "수업",
        "시간",
    ];
    if EXCLUSIONS.iter().any(|&ex| tok.starts_with(ex)) {
        return;
    }
    for &bn in &BOUND_NOUNS {
        if let Some(issue) = match_adnominal_bound_noun(tok, tok_start, bn) {
            out.push(issue);
            return;
        }
    }
}

fn match_adnominal_bound_noun(
    tok: &str,
    tok_start: usize,
    bn: &str,
) -> Option<KoreanLinguisticIssue> {
    let pos = tok.find(bn)?;
    if pos == 0 {
        return None;
    }
    let (before, after) = (&tok[..pos], &tok[pos + bn.len()..]);
    let prev_ch = before.chars().last()?;
    let prev_syl = decompose_syllable(prev_ch)?;
    let is_adnom =
        prev_syl.jongseong == 8 || prev_syl.jongseong == 4 || prev_ch == '는' || prev_ch == '던';
    if !is_adnom || !bound_noun_context_valid(bn, after) {
        return None;
    }
    let replacement = format!("{} {}", before, &tok[pos..]);
    Some(KoreanLinguisticIssue {
        kind: KoreanLinguisticKind::BoundNounSpacing,
        byte_start: tok_start,
        byte_end: tok_start + tok.len(),
        rule_id: "KO_BOUND_NOUN_SPACE",
        message: format!("관형어 뒤 의존명사 '{}' 띄어쓰기 -> '{}'", bn, replacement),
        replacement,
    })
}

fn bound_noun_context_valid(bn: &str, after: &str) -> bool {
    let prefixes: &[&str] = match bn {
        "수" => &["있", "없"],
        "것" => &["같", "은", "을", "이"],
        "지" => &["가", "도"],
        "데" => &["가", "에"],
        "바" => &["가", "를", "있", "없"],
        "때" => &["에", "는", "마다", "부터"],
        "줄" => &["알", "모", "을"],
        "뿐" => &["이", "만", "아니"],
        "따름" => &["이"],
        _ => return true,
    };
    after.is_empty() || prefixes.iter().any(|&p| after.starts_with(p))
}

fn check_auxiliary_verb_spacing(tok: &str, tok_start: usize, out: &mut Vec<KoreanLinguisticIssue>) {
    const AUX: [(&str, &str); 10] = [
        ("해야한다", "해야 한다"),
        ("해야합니다", "해야 합니다"),
        ("해야된다", "해야 된다"),
        ("먹어보다", "먹어 보다"),
        ("먹어봤다", "먹어 봤다"),
        ("알아두다", "알아 두다"),
        ("알아보다", "알아 보다"),
        ("잊어버렸다", "잊어 버렸다"),
        ("읽어주다", "읽어 주다"),
        ("해보았다", "해 보았다"),
    ];
    for &(bad, good) in &AUX {
        if let Some(pos) = tok.find(bad) {
            out.push(KoreanLinguisticIssue {
                kind: KoreanLinguisticKind::AuxiliaryVerbSpacing,
                byte_start: tok_start + pos,
                byte_end: tok_start + pos + bad.len(),
                rule_id: "KO_AUX_VERB_SPACE",
                message: format!("보조용언 띄어쓰기 권장: '{}' -> '{}'", bad, good),
                replacement: good.to_string(),
            });
            return;
        }
    }
}

fn check_token_confusables(tok: &str, tok_start: usize, out: &mut Vec<KoreanLinguisticIssue>) {
    const RULES: [(&str, &str, &str, &str); 18] = [
        (
            "안되요",
            "안 돼요",
            "KO_CONF_DOE_DWAE",
            "'되어요'의 준말은 '돼요'",
        ),
        (
            "되요",
            "돼요",
            "KO_CONF_DOE_DWAE",
            "'되어요'의 준말은 '돼요'",
        ),
        (
            "되서",
            "돼서",
            "KO_CONF_DOE_DWAE",
            "'되어서'의 준말은 '돼서'",
        ),
        (
            "되야",
            "돼야",
            "KO_CONF_DOE_DWAE",
            "'되어야'의 준말은 '돼야'",
        ),
        ("됬", "됐", "KO_CONF_DOE_DWAE", "'되었'의 준말은 '됐'"),
        (
            "돼면",
            "되면",
            "KO_CONF_DOE_DWAE",
            "어미 '-면' 앞에서는 '되-' 사용",
        ),
        (
            "돼고",
            "되고",
            "KO_CONF_DOE_DWAE",
            "어미 '-고' 앞에서는 '되-' 사용",
        ),
        (
            "왠일",
            "웬일",
            "KO_CONF_WEN_WAEN",
            "'어찌 된'의 뜻은 '웬일'",
        ),
        (
            "왠만",
            "웬만",
            "KO_CONF_WEN_WAEN",
            "'어지간한'의 뜻은 '웬만'",
        ),
        ("왠걸", "웬걸", "KO_CONF_WEN_WAEN", "감탄사/명사는 '웬걸'"),
        (
            "웬지",
            "왠지",
            "KO_CONF_WEN_WAEN",
            "'왜인지'의 준말은 '왠지'",
        ),
        (
            "무엇이던지",
            "무엇이든지",
            "KO_CONF_DEUN_DEON",
            "선택·무관 표현은 '-든지'",
        ),
        (
            "누구던지",
            "누구든지",
            "KO_CONF_DEUN_DEON",
            "선택·무관 표현은 '-든지'",
        ),
        (
            "어디던지",
            "어디든지",
            "KO_CONF_DEUN_DEON",
            "선택·무관 표현은 '-든지'",
        ),
        (
            "언제던지",
            "언제든지",
            "KO_CONF_DEUN_DEON",
            "선택·무관 표현은 '-든지'",
        ),
        (
            "학생으로써",
            "학생으로서",
            "KO_CONF_ROSEO_ROSSEO",
            "지위·자격은 '-(으)로서'",
        ),
        (
            "대표로써",
            "대표로서",
            "KO_CONF_ROSEO_ROSSEO",
            "지위·자격은 '-(으)로서'",
        ),
        (
            "도구로서",
            "도구로써",
            "KO_CONF_ROSEO_ROSSEO",
            "수단·도구는 '-(으)로써'",
        ),
    ];
    for &(bad, good, rule_id, msg) in &RULES {
        if let Some(pos) = tok.find(bad) {
            if bad == "되요" && pos > 0 && tok[..pos].ends_with("안") {
                continue;
            }
            out.push(make_confusable(
                tok_start + pos,
                tok_start + pos + bad.len(),
                rule_id,
                &format!("{}: '{}' -> '{}'", msg, bad, good),
                good,
            ));
            return;
        }
    }
}

fn check_confusable_phrases(tokens: &[(usize, usize, &str)], out: &mut Vec<KoreanLinguisticIssue>) {
    for idx in 0..tokens.len() {
        let (s0, _, raw0) = tokens[idx];
        let w0 = trim_korean_punct(raw0);
        if w0 == "어떻게"
            && (raw0.ends_with('?')
                || raw0.ends_with('.')
                || raw0.ends_with('!')
                || idx + 1 == tokens.len())
        {
            out.push(make_confusable(
                s0,
                s0 + w0.len(),
                "KO_CONF_EOTTEOK",
                "문장 종결 서술어는 '어떡해' 사용",
                "어떡해",
            ));
        }
        if let Some(&(s1, e1, raw1)) = tokens.get(idx + 1) {
            let w1 = trim_korean_punct(raw1);
            check_pair_neg_and_how((s0, w0), (s1, e1, w1), out);
            check_pair_matchu((w0, s1, w1), out);
        }
    }
}

fn check_pair_neg_and_how(
    (s0, w0): (usize, &str),
    (s1, e1, w1): (usize, usize, &str),
    out: &mut Vec<KoreanLinguisticIssue>,
) {
    if w0 == "어떡해" && !w1.is_empty() {
        out.push(make_confusable(
            s0,
            s0 + w0.len(),
            "KO_CONF_EOTTEOK",
            "뒤 용언을 꾸미는 부사는 '어떻게' 사용",
            "어떻게",
        ));
    } else if w0 == "않" {
        out.push(make_confusable(
            s0,
            s0 + w0.len(),
            "KO_CONF_AN_ANH",
            "용언 앞 부정 부사는 '안' 사용",
            "안",
        ));
    } else if w0 == "왠" {
        out.push(make_confusable(
            s0,
            s0 + w0.len(),
            "KO_CONF_WEN_WAEN",
            "명사를 꾸미는 관형사는 '웬' 사용",
            "웬",
        ));
    } else if w0.ends_with('지')
        && (w1.starts_with("안다") || w1.starts_with("안았") || w1.starts_with("안는"))
    {
        out.push(make_confusable(
            s1,
            e1,
            "KO_CONF_AN_ANH",
            "'-지' 뒤 보조용언은 '않-' 사용",
            &w1.replacen('안', "않", 1),
        ));
    }
}

fn check_pair_matchu((w0, s1, w1): (&str, usize, &str), out: &mut Vec<KoreanLinguisticIssue>) {
    if matches!(w0, "정답을" | "문제를" | "퀴즈를" | "과녁을" | "주사를") && w1.starts_with("맞추")
    {
        out.push(make_confusable(
            s1,
            s1 + w1.len(),
            "KO_CONF_MATCHU_MATHI",
            "적중·정답·주사는 '맞히다' 사용",
            &w1.replacen("맞추", "맞히", 1),
        ));
    } else if matches!(w0, "시간을" | "눈을" | "호흡을" | "발을" | "시계를")
        && w1.starts_with("맞히")
    {
        out.push(make_confusable(
            s1,
            s1 + w1.len(),
            "KO_CONF_MATCHU_MATHI",
            "조정·일치는 '맞추다' 사용",
            &w1.replacen("맞히", "맞추", 1),
        ));
    }
}

fn make_confusable(
    byte_start: usize,
    byte_end: usize,
    rule_id: &'static str,
    msg: &str,
    repl: &str,
) -> KoreanLinguisticIssue {
    KoreanLinguisticIssue {
        kind: KoreanLinguisticKind::ConfusableOrthography,
        byte_start,
        byte_end,
        rule_id,
        message: msg.to_string(),
        replacement: repl.to_string(),
    }
}

fn check_token_josa_harmony(
    tok: &str,
    tok_start: usize,
    tok_end: usize,
    out: &mut Vec<KoreanLinguisticIssue>,
) {
    const SUFFIXES: [&str; 12] = [
        "이에요",
        "예요",
        "이랑",
        "으로",
        "이라",
        "이나",
        "은",
        "는",
        "을",
        "를",
        "과",
        "와",
    ];
    for &suffix in &SUFFIXES {
        let Some(stem) = tok.strip_suffix(suffix) else {
            continue;
        };
        if !is_safe_josa_stem(stem, suffix) {
            continue;
        }
        if let Some(ver) = verify_josa(stem, suffix) {
            if !ver.is_valid {
                out.push(KoreanLinguisticIssue {
                    kind: KoreanLinguisticKind::JosaHarmony,
                    byte_start: tok_start + stem.len(),
                    byte_end: tok_end,
                    rule_id: "KO_JOSA_HARMONY",
                    message: format!(
                        "조사 받침 불일치: '{}{}' -> '{}'",
                        stem, suffix, ver.corrected_form
                    ),
                    replacement: ver.expected.to_string(),
                });
                return;
            }
        }
    }
}

fn is_safe_josa_stem(stem: &str, suffix: &str) -> bool {
    if stem.is_empty() {
        return false;
    }
    if stem.chars().all(|c| c.is_ascii_alphanumeric()) || stem.ends_with(')') || stem.ends_with(']')
    {
        return true;
    }
    if matches!(suffix, "으로" | "이에요" | "예요" | "이랑" | "이라") {
        return stem.chars().count() >= 2 && !stem.ends_with('하') && !stem.ends_with('되');
    }
    const NOUNS: [&str; 20] = [
        "문서",
        "파일",
        "서울",
        "부산",
        "사과",
        "학교",
        "사람",
        "컴퓨터",
        "데이터",
        "서버",
        "엔진",
        "책",
        "집",
        "길",
        "물",
        "산",
        "바다",
        "하늘",
        "코드",
        "모델",
    ];
    NOUNS.contains(&stem)
}

fn dedup_issues(items: Vec<KoreanLinguisticIssue>) -> Vec<KoreanLinguisticIssue> {
    let mut out = Vec::new();
    for item in items {
        if !out.iter().any(|e: &KoreanLinguisticIssue| {
            e.byte_start == item.byte_start
                && e.byte_end == item.byte_end
                && e.rule_id == item.rule_id
        }) {
            out.push(item);
        }
    }
    out
}
