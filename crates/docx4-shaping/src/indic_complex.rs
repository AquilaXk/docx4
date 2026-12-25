// SPDX-License-Identifier: MIT OR Apache-2.0
//! Complex script syllable state machines for Indic (Devanagari, Bengali, Tamil),
//! Southeast Asian (Thai, Lao, Khmer, Myanmar), and Hangul Jamo NFC/NFD composition.

/// Complex script family supported by the syllable shaper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComplexScript {
    Devanagari,
    Bengali,
    Tamil,
    Thai,
    Lao,
    Khmer,
    Myanmar,
    Hangul,
    Other,
}

/// Fine-grained Indic syllabic category used by the Devanagari/Bengali/Tamil state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndicCategory {
    Consonant,
    Ra,
    IndependentVowel,
    Nukta,
    Halant,
    PreMatra,
    PostMatra,
    AboveMatra,
    BelowMatra,
    TwoPartMatra,
    AnusvaraOrVisarga,
    Joiner,
    NonJoiner,
    Other,
}

/// Positional glyph tag assigned to each codepoint in a shaped Indic or SEA syllable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyllableFeatureRole {
    PreBaseMatra,
    Reph,
    Kinzi,
    HalfForm,
    BaseConsonant,
    Nukta,
    BelowBaseForm,
    PostBaseForm,
    Medial,
    SubscriptCoeng,
    VowelSign,
    ToneOrModifier,
    DottedCircleRepair,
    Plain,
}

/// Single reordered glyph within a complex orthographic syllable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedSyllableGlyph {
    pub ch: char,
    pub logical_index: usize,
    pub role: SyllableFeatureRole,
}

/// Shaped syllable span for Indic or Southeast Asian text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComplexSyllable {
    pub script: ComplexScript,
    pub byte_start: usize,
    pub byte_end: usize,
    pub glyphs: Vec<ShapedSyllableGlyph>,
    pub has_reph: bool,
    pub has_kinzi: bool,
    pub repaired_with_dotted_circle: bool,
}

impl ComplexSyllable {
    /// Collects the reordered visual characters of this syllable into a `String`.
    pub fn visual_text(&self) -> String {
        self.glyphs.iter().map(|g| g.ch).collect()
    }
}

/// Decomposed parts of a modern Hangul syllable (`U+AC00..=U+D7A3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HangulSyllableParts {
    pub leading: char,
    pub vowel: char,
    pub trailing: Option<char>,
    pub leading_index: u8,
    pub vowel_index: u8,
    pub trailing_index: u8,
}

const HANGUL_S_BASE: u32 = 0xAC00;
const HANGUL_L_BASE: u32 = 0x1100;
const HANGUL_V_BASE: u32 = 0x1161;
const HANGUL_T_BASE: u32 = 0x11A7;
const HANGUL_L_COUNT: u32 = 19;
const HANGUL_V_COUNT: u32 = 21;
const HANGUL_T_COUNT: u32 = 28;
const HANGUL_N_COUNT: u32 = HANGUL_V_COUNT * HANGUL_T_COUNT;
const HANGUL_S_COUNT: u32 = HANGUL_L_COUNT * HANGUL_N_COUNT;

/// Identifies the complex script family of a Unicode scalar value.
pub(crate) fn detect_complex_script(ch: char) -> ComplexScript {
    match ch as u32 {
        0x0900..=0x097F => ComplexScript::Devanagari,
        0x0980..=0x09FF => ComplexScript::Bengali,
        0x0B80..=0x0BFF => ComplexScript::Tamil,
        0x0E00..=0x0E7F => ComplexScript::Thai,
        0x0E80..=0x0EFF => ComplexScript::Lao,
        0x1780..=0x17FF => ComplexScript::Khmer,
        0x1000..=0x109F | 0xAA60..=0xAA7F => ComplexScript::Myanmar,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => {
            ComplexScript::Hangul
        }
        _ => ComplexScript::Other,
    }
}

/// Classifies an Indic character (Devanagari, Bengali, or Tamil) into [`IndicCategory`].
pub fn classify_indic_char(ch: char) -> IndicCategory {
    let cp = ch as u32;
    match cp {
        0x200D => IndicCategory::Joiner,
        0x200C => IndicCategory::NonJoiner,
        0x0930 | 0x09B0 | 0x0BB0 => IndicCategory::Ra,
        0x094D | 0x09CD | 0x0BCD => IndicCategory::Halant,
        0x093C | 0x09BC => IndicCategory::Nukta,
        0x093F | 0x09BF | 0x09C7 | 0x09C8 | 0x0BC6 | 0x0BC7 | 0x0BC8 => IndicCategory::PreMatra,
        0x09CB | 0x09CC | 0x0BCA | 0x0BCB | 0x0BCC => IndicCategory::TwoPartMatra,
        _ => classify_indic_secondary(cp),
    }
}

fn classify_indic_secondary(cp: u32) -> IndicCategory {
    if matches!(cp, 0x0901..=0x0903 | 0x0981..=0x0983 | 0x0B82 | 0x0B83) {
        return IndicCategory::AnusvaraOrVisarga;
    }
    if matches!(cp, 0x0915..=0x0939 | 0x0958..=0x095F | 0x0995..=0x09B9 | 0x09DC..=0x09DF | 0x0B95..=0x0BB9)
    {
        return IndicCategory::Consonant;
    }
    if matches!(cp, 0x0904..=0x0914 | 0x0985..=0x0994 | 0x0B85..=0x0B94) {
        return IndicCategory::IndependentVowel;
    }
    if matches!(cp, 0x0945..=0x0948 | 0x0951..=0x0954) {
        return IndicCategory::AboveMatra;
    }
    if matches!(cp, 0x0941..=0x0944 | 0x0962..=0x0963 | 0x09C1..=0x09C4 | 0x0BC1 | 0x0BC2) {
        return IndicCategory::BelowMatra;
    }
    if matches!(cp, 0x093E | 0x0940 | 0x0949..=0x094C | 0x09BE | 0x09C0 | 0x09D7 | 0x0BBE..=0x0BC0 | 0x0BD7)
    {
        return IndicCategory::PostMatra;
    }
    IndicCategory::Other
}

/// Decomposes two-part Indic and Khmer vowel signs into `(pre_part, post_part)`.
pub fn decompose_split_vowel(ch: char) -> Option<(char, char)> {
    match ch {
        '\u{09CB}' => Some(('\u{09C7}', '\u{09BE}')),
        '\u{09CC}' => Some(('\u{09C7}', '\u{09D7}')),
        '\u{0BCA}' => Some(('\u{0BC6}', '\u{0BBE}')),
        '\u{0BCB}' => Some(('\u{0BC7}', '\u{0BBE}')),
        '\u{0BCC}' => Some(('\u{0BC6}', '\u{0BD7}')),
        '\u{17BE}' => Some(('\u{17C1}', '\u{17BE}')),
        '\u{17BF}' => Some(('\u{17C1}', '\u{17BF}')),
        '\u{17C0}' => Some(('\u{17C1}', '\u{17C0}')),
        '\u{17C4}' => Some(('\u{17C1}', '\u{17B6}')),
        '\u{17C5}' => Some(('\u{17C1}', '\u{17B7}')),
        _ => None,
    }
}

/// Shapes Indic (Devanagari, Bengali, Tamil) and SEA (Thai, Lao, Khmer, Myanmar) syllables.
pub fn shape_complex_syllables(text: &str) -> Vec<ComplexSyllable> {
    let indexed: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < indexed.len() {
        let script = detect_complex_script(indexed[i].1);
        let (syllable, next_i) = match script {
            ComplexScript::Devanagari | ComplexScript::Bengali | ComplexScript::Tamil => {
                parse_indic_syllable(&indexed, i, text.len(), script)
            }
            ComplexScript::Thai | ComplexScript::Lao => {
                parse_thai_lao_cluster(&indexed, i, text.len(), script)
            }
            ComplexScript::Khmer => parse_khmer_cluster(&indexed, i, text.len()),
            ComplexScript::Myanmar => parse_myanmar_cluster(&indexed, i, text.len()),
            _ => parse_plain_unit(&indexed, i, text.len(), script),
        };
        out.push(syllable);
        i = next_i.max(i + 1);
    }
    out
}

fn glyph(ch: char, logical_index: usize, role: SyllableFeatureRole) -> ShapedSyllableGlyph {
    ShapedSyllableGlyph {
        ch,
        logical_index,
        role,
    }
}

fn make_syllable(
    script: ComplexScript,
    byte_start: usize,
    byte_end: usize,
    glyphs: Vec<ShapedSyllableGlyph>,
    has_reph: bool,
    has_kinzi: bool,
    repaired_with_dotted_circle: bool,
) -> ComplexSyllable {
    ComplexSyllable {
        script,
        byte_start,
        byte_end,
        glyphs,
        has_reph,
        has_kinzi,
        repaired_with_dotted_circle,
    }
}

fn parse_plain_unit(
    indexed: &[(usize, char)],
    start: usize,
    total_bytes: usize,
    script: ComplexScript,
) -> (ComplexSyllable, usize) {
    let (b_start, ch) = indexed[start];
    let b_end = indexed.get(start + 1).map(|x| x.0).unwrap_or(total_bytes);
    (
        make_syllable(
            script,
            b_start,
            b_end,
            vec![glyph(ch, start, SyllableFeatureRole::Plain)],
            false,
            false,
            false,
        ),
        start + 1,
    )
}

fn is_indic_consonant_like(cat: IndicCategory) -> bool {
    matches!(cat, IndicCategory::Consonant | IndicCategory::Ra)
}

fn is_indic_dependent(cat: IndicCategory) -> bool {
    matches!(
        cat,
        IndicCategory::Nukta
            | IndicCategory::Halant
            | IndicCategory::PreMatra
            | IndicCategory::PostMatra
            | IndicCategory::AboveMatra
            | IndicCategory::BelowMatra
            | IndicCategory::TwoPartMatra
            | IndicCategory::AnusvaraOrVisarga
    )
}

fn parse_indic_syllable(
    indexed: &[(usize, char)],
    start: usize,
    total_bytes: usize,
    script: ComplexScript,
) -> (ComplexSyllable, usize) {
    let (b_start, ch0) = indexed[start];
    let cat0 = classify_indic_char(ch0);
    if is_indic_dependent(cat0) {
        let b_end = indexed.get(start + 1).map(|x| x.0).unwrap_or(total_bytes);
        return (
            build_dotted_circle_syllable(script, b_start, b_end, ch0, start),
            start + 1,
        );
    }
    if !is_indic_consonant_like(cat0) && cat0 != IndicCategory::IndependentVowel {
        return parse_plain_unit(indexed, start, total_bytes, script);
    }
    let end = scan_indic_syllable_end(indexed, start, script);
    let b_end = indexed.get(end).map(|x| x.0).unwrap_or(total_bytes);
    let (glyphs, has_reph) = reorder_indic_syllable(&indexed[start..end], start, script);
    (
        make_syllable(script, b_start, b_end, glyphs, has_reph, false, false),
        end,
    )
}

fn build_dotted_circle_syllable(
    script: ComplexScript,
    byte_start: usize,
    byte_end: usize,
    ch: char,
    logical_index: usize,
) -> ComplexSyllable {
    let glyphs = vec![
        glyph(
            '\u{25CC}',
            logical_index,
            SyllableFeatureRole::DottedCircleRepair,
        ),
        glyph(ch, logical_index, SyllableFeatureRole::VowelSign),
    ];
    make_syllable(script, byte_start, byte_end, glyphs, false, false, true)
}

fn scan_indic_syllable_end(
    indexed: &[(usize, char)],
    start: usize,
    script: ComplexScript,
) -> usize {
    let mut j = start + 1;
    if classify_indic_char(indexed[start].1) == IndicCategory::IndependentVowel {
        return scan_indic_trailing_marks(indexed, j, script);
    }
    if j < indexed.len() && classify_indic_char(indexed[j].1) == IndicCategory::Nukta {
        j += 1;
    }
    while j < indexed.len() && classify_indic_char(indexed[j].1) == IndicCategory::Halant {
        let mut next_pos = j + 1;
        if next_pos < indexed.len()
            && matches!(
                classify_indic_char(indexed[next_pos].1),
                IndicCategory::Joiner | IndicCategory::NonJoiner
            )
        {
            next_pos += 1;
        }
        if next_pos < indexed.len()
            && detect_complex_script(indexed[next_pos].1) == script
            && is_indic_consonant_like(classify_indic_char(indexed[next_pos].1))
        {
            j = next_pos + 1;
            if j < indexed.len() && classify_indic_char(indexed[j].1) == IndicCategory::Nukta {
                j += 1;
            }
            continue;
        }
        j += 1;
        break;
    }
    scan_indic_trailing_marks(indexed, j, script)
}

fn scan_indic_trailing_marks(
    indexed: &[(usize, char)],
    mut j: usize,
    script: ComplexScript,
) -> usize {
    while j < indexed.len() && detect_complex_script(indexed[j].1) == script {
        let cat = classify_indic_char(indexed[j].1);
        if matches!(
            cat,
            IndicCategory::Nukta
                | IndicCategory::PreMatra
                | IndicCategory::PostMatra
                | IndicCategory::AboveMatra
                | IndicCategory::BelowMatra
                | IndicCategory::TwoPartMatra
                | IndicCategory::AnusvaraOrVisarga
                | IndicCategory::Joiner
                | IndicCategory::NonJoiner
        ) {
            j += 1;
        } else {
            break;
        }
    }
    j
}

struct IndicBuckets {
    pre_matras: Vec<ShapedSyllableGlyph>,
    core_glyphs: Vec<ShapedSyllableGlyph>,
    post_matras: Vec<ShapedSyllableGlyph>,
    modifiers: Vec<ShapedSyllableGlyph>,
}

fn reorder_indic_syllable(
    slice: &[(usize, char)],
    base_logical_offset: usize,
    script: ComplexScript,
) -> (Vec<ShapedSyllableGlyph>, bool) {
    let has_reph = detect_indic_reph(slice, script);
    let start = if has_reph { 2 } else { 0 };
    let mut buckets = IndicBuckets {
        pre_matras: Vec::new(),
        core_glyphs: Vec::new(),
        post_matras: Vec::new(),
        modifiers: Vec::new(),
    };
    let last_c = (start..slice.len())
        .rev()
        .find(|&k| is_indic_consonant_like(classify_indic_char(slice[k].1)));
    for (rel, &(_, ch)) in slice.iter().enumerate().skip(start) {
        push_indic_glyph(ch, base_logical_offset + rel, rel, last_c, &mut buckets);
    }
    let mut out = Vec::with_capacity(slice.len() + 2);
    out.extend(buckets.pre_matras);
    out.extend(buckets.core_glyphs);
    out.extend(buckets.post_matras);
    if has_reph {
        out.push(glyph(
            slice[0].1,
            base_logical_offset,
            SyllableFeatureRole::Reph,
        ));
        out.push(glyph(
            slice[1].1,
            base_logical_offset + 1,
            SyllableFeatureRole::Reph,
        ));
    }
    out.extend(buckets.modifiers);
    (out, has_reph)
}

fn detect_indic_reph(slice: &[(usize, char)], script: ComplexScript) -> bool {
    if !matches!(script, ComplexScript::Devanagari | ComplexScript::Bengali) || slice.len() < 3 {
        return false;
    }
    classify_indic_char(slice[0].1) == IndicCategory::Ra
        && classify_indic_char(slice[1].1) == IndicCategory::Halant
        && is_indic_consonant_like(classify_indic_char(slice[2].1))
}

fn push_indic_glyph(
    ch: char,
    log_idx: usize,
    rel: usize,
    last_consonant: Option<usize>,
    b: &mut IndicBuckets,
) {
    match classify_indic_char(ch) {
        IndicCategory::PreMatra => {
            b.pre_matras
                .push(glyph(ch, log_idx, SyllableFeatureRole::PreBaseMatra))
        }
        IndicCategory::TwoPartMatra => {
            if let Some((pre_c, post_c)) = decompose_split_vowel(ch) {
                b.pre_matras
                    .push(glyph(pre_c, log_idx, SyllableFeatureRole::PreBaseMatra));
                b.post_matras
                    .push(glyph(post_c, log_idx, SyllableFeatureRole::VowelSign));
            } else {
                b.post_matras
                    .push(glyph(ch, log_idx, SyllableFeatureRole::VowelSign));
            }
        }
        IndicCategory::PostMatra | IndicCategory::AboveMatra | IndicCategory::BelowMatra => {
            b.post_matras
                .push(glyph(ch, log_idx, SyllableFeatureRole::VowelSign));
        }
        IndicCategory::AnusvaraOrVisarga => {
            b.modifiers
                .push(glyph(ch, log_idx, SyllableFeatureRole::ToneOrModifier))
        }
        IndicCategory::Nukta => b
            .core_glyphs
            .push(glyph(ch, log_idx, SyllableFeatureRole::Nukta)),
        cat => {
            let role = if Some(rel) == last_consonant {
                SyllableFeatureRole::BaseConsonant
            } else if is_indic_consonant_like(cat) || cat == IndicCategory::Halant {
                SyllableFeatureRole::HalfForm
            } else {
                SyllableFeatureRole::Plain
            };
            b.core_glyphs.push(glyph(ch, log_idx, role));
        }
    }
}

fn is_thai_lao_consonant(cp: u32) -> bool {
    (0x0E01..=0x0E2E).contains(&cp) || (0x0E81..=0x0EAE).contains(&cp)
}

fn is_thai_lao_leading_vowel(cp: u32) -> bool {
    (0x0E40..=0x0E44).contains(&cp) || (0x0EC0..=0x0EC4).contains(&cp)
}

fn is_thai_lao_combining(cp: u32) -> bool {
    matches!(cp, 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x0EB1 | 0x0EB4..=0x0EBC | 0x0EC8..=0x0ECD)
}

fn is_thai_lao_following_vowel(cp: u32) -> bool {
    matches!(
        cp,
        0x0E30 | 0x0E32 | 0x0E33 | 0x0E45 | 0x0EB0 | 0x0EB2 | 0x0EB3
    )
}

fn parse_thai_lao_cluster(
    indexed: &[(usize, char)],
    start: usize,
    total_bytes: usize,
    script: ComplexScript,
) -> (ComplexSyllable, usize) {
    let (b_start, ch0) = indexed[start];
    let cp0 = ch0 as u32;
    if is_thai_lao_combining(cp0) {
        let b_end = indexed.get(start + 1).map(|x| x.0).unwrap_or(total_bytes);
        return (
            build_dotted_circle_syllable(script, b_start, b_end, ch0, start),
            start + 1,
        );
    }
    let mut glyphs = Vec::new();
    let mut j = start;
    if is_thai_lao_leading_vowel(cp0) {
        glyphs.push(glyph(ch0, j, SyllableFeatureRole::PreBaseMatra));
        j += 1;
    }
    if j < indexed.len() && is_thai_lao_consonant(indexed[j].1 as u32) {
        glyphs.push(glyph(indexed[j].1, j, SyllableFeatureRole::BaseConsonant));
        j = collect_thai_lao_marks(indexed, j + 1, &mut glyphs);
    } else if glyphs.is_empty() {
        return parse_plain_unit(indexed, start, total_bytes, script);
    }
    let b_end = indexed.get(j).map(|x| x.0).unwrap_or(total_bytes);
    (
        make_syllable(script, b_start, b_end, glyphs, false, false, false),
        j,
    )
}

fn collect_thai_lao_marks(
    indexed: &[(usize, char)],
    mut j: usize,
    glyphs: &mut Vec<ShapedSyllableGlyph>,
) -> usize {
    while j < indexed.len() {
        let ch = indexed[j].1;
        let cp = ch as u32;
        if cp == 0x0E33 || cp == 0x0EB3 {
            let (nikhahit, sara_aa) = if cp == 0x0E33 {
                ('\u{0E4D}', '\u{0E32}')
            } else {
                ('\u{0ECD}', '\u{0EB2}')
            };
            glyphs.push(glyph(nikhahit, j, SyllableFeatureRole::ToneOrModifier));
            glyphs.push(glyph(sara_aa, j, SyllableFeatureRole::VowelSign));
            j += 1;
        } else if is_thai_lao_combining(cp) {
            glyphs.push(glyph(ch, j, SyllableFeatureRole::ToneOrModifier));
            j += 1;
        } else if is_thai_lao_following_vowel(cp) {
            glyphs.push(glyph(ch, j, SyllableFeatureRole::VowelSign));
            j += 1;
            break;
        } else {
            break;
        }
    }
    j
}

fn is_khmer_consonant(cp: u32) -> bool {
    (0x1780..=0x17A2).contains(&cp)
}

fn parse_khmer_cluster(
    indexed: &[(usize, char)],
    start: usize,
    total_bytes: usize,
) -> (ComplexSyllable, usize) {
    let (b_start, ch0) = indexed[start];
    let cp0 = ch0 as u32;
    if !is_khmer_consonant(cp0) && !(0x17A3..=0x17B3).contains(&cp0) {
        if matches!(cp0, 0x17B6..=0x17D3) {
            let b_end = indexed.get(start + 1).map(|x| x.0).unwrap_or(total_bytes);
            return (
                build_dotted_circle_syllable(ComplexScript::Khmer, b_start, b_end, ch0, start),
                start + 1,
            );
        }
        return parse_plain_unit(indexed, start, total_bytes, ComplexScript::Khmer);
    }
    let mut pre_vowels = Vec::new();
    let mut base_and_coengs = vec![glyph(ch0, start, SyllableFeatureRole::BaseConsonant)];
    let mut post_marks = Vec::new();
    let j = collect_khmer_coengs(indexed, start + 1, &mut pre_vowels, &mut base_and_coengs);
    let end = collect_khmer_vowels(indexed, j, &mut pre_vowels, &mut post_marks);

    let mut glyphs =
        Vec::with_capacity(pre_vowels.len() + base_and_coengs.len() + post_marks.len());
    glyphs.extend(pre_vowels);
    glyphs.extend(base_and_coengs);
    glyphs.extend(post_marks);
    let b_end = indexed.get(end).map(|x| x.0).unwrap_or(total_bytes);
    (
        make_syllable(
            ComplexScript::Khmer,
            b_start,
            b_end,
            glyphs,
            false,
            false,
            false,
        ),
        end,
    )
}

fn collect_khmer_coengs(
    indexed: &[(usize, char)],
    mut j: usize,
    pre_vowels: &mut Vec<ShapedSyllableGlyph>,
    base_and_coengs: &mut Vec<ShapedSyllableGlyph>,
) -> usize {
    while j + 1 < indexed.len()
        && indexed[j].1 == '\u{17D2}'
        && is_khmer_consonant(indexed[j + 1].1 as u32)
    {
        let is_coeng_ro = indexed[j + 1].1 == '\u{179A}';
        let (target, role) = if is_coeng_ro {
            (&mut *pre_vowels, SyllableFeatureRole::PreBaseMatra)
        } else {
            (&mut *base_and_coengs, SyllableFeatureRole::SubscriptCoeng)
        };
        target.push(glyph(indexed[j].1, j, role));
        target.push(glyph(indexed[j + 1].1, j + 1, role));
        j += 2;
    }
    j
}

fn collect_khmer_vowels(
    indexed: &[(usize, char)],
    mut j: usize,
    pre_vowels: &mut Vec<ShapedSyllableGlyph>,
    post_marks: &mut Vec<ShapedSyllableGlyph>,
) -> usize {
    while j < indexed.len() {
        let ch = indexed[j].1;
        let cp = ch as u32;
        if matches!(cp, 0x17C1..=0x17C3) {
            pre_vowels.push(glyph(ch, j, SyllableFeatureRole::PreBaseMatra));
        } else if let Some((pre_c, post_c)) = decompose_split_vowel(ch) {
            pre_vowels.push(glyph(pre_c, j, SyllableFeatureRole::PreBaseMatra));
            post_marks.push(glyph(post_c, j, SyllableFeatureRole::VowelSign));
        } else if matches!(cp, 0x17B6..=0x17BD | 0x17C6..=0x17D1 | 0x17D3) {
            post_marks.push(glyph(ch, j, SyllableFeatureRole::ToneOrModifier));
        } else {
            break;
        }
        j += 1;
    }
    j
}

fn is_myanmar_consonant(cp: u32) -> bool {
    (0x1000..=0x1021).contains(&cp) || cp == 0x103F
}

struct MyanmarTail {
    pre_e: Vec<ShapedSyllableGlyph>,
    medials: Vec<ShapedSyllableGlyph>,
    stacked: Vec<ShapedSyllableGlyph>,
    post_marks: Vec<ShapedSyllableGlyph>,
}

fn parse_myanmar_cluster(
    indexed: &[(usize, char)],
    start: usize,
    total_bytes: usize,
) -> (ComplexSyllable, usize) {
    let b_start = indexed[start].0;
    let has_kinzi = start + 3 < indexed.len()
        && indexed[start].1 == '\u{1004}'
        && indexed[start + 1].1 == '\u{103A}'
        && indexed[start + 2].1 == '\u{1039}'
        && is_myanmar_consonant(indexed[start + 3].1 as u32);
    let base_idx = if has_kinzi { start + 3 } else { start };
    let base_ch = indexed[base_idx].1;
    if !is_myanmar_consonant(base_ch as u32) {
        if matches!(base_ch as u32, 0x102B..=0x103E) {
            let b_end = indexed.get(start + 1).map(|x| x.0).unwrap_or(total_bytes);
            return (
                build_dotted_circle_syllable(
                    ComplexScript::Myanmar,
                    b_start,
                    b_end,
                    base_ch,
                    start,
                ),
                start + 1,
            );
        }
        return parse_plain_unit(indexed, start, total_bytes, ComplexScript::Myanmar);
    }

    let (mut tail, end) = scan_myanmar_tail(indexed, base_idx + 1);
    tail.medials.sort_by_key(|g| g.ch as u32);
    let glyphs = assemble_myanmar_glyphs(indexed, start, base_idx, has_kinzi, tail);
    let b_end = indexed.get(end).map(|x| x.0).unwrap_or(total_bytes);
    (
        make_syllable(
            ComplexScript::Myanmar,
            b_start,
            b_end,
            glyphs,
            false,
            has_kinzi,
            false,
        ),
        end,
    )
}

fn assemble_myanmar_glyphs(
    indexed: &[(usize, char)],
    start: usize,
    base_idx: usize,
    has_kinzi: bool,
    tail: MyanmarTail,
) -> Vec<ShapedSyllableGlyph> {
    let mut glyphs = Vec::new();
    glyphs.extend(tail.pre_e);
    glyphs.push(glyph(
        indexed[base_idx].1,
        base_idx,
        SyllableFeatureRole::BaseConsonant,
    ));
    glyphs.extend(tail.stacked);
    glyphs.extend(tail.medials);
    if has_kinzi {
        for off in 0..3 {
            glyphs.push(glyph(
                indexed[start + off].1,
                start + off,
                SyllableFeatureRole::Kinzi,
            ));
        }
    }
    glyphs.extend(tail.post_marks);
    glyphs
}

fn scan_myanmar_tail(indexed: &[(usize, char)], mut j: usize) -> (MyanmarTail, usize) {
    let mut tail = MyanmarTail {
        pre_e: Vec::new(),
        medials: Vec::new(),
        stacked: Vec::new(),
        post_marks: Vec::new(),
    };
    while j + 1 < indexed.len()
        && indexed[j].1 == '\u{1039}'
        && is_myanmar_consonant(indexed[j + 1].1 as u32)
    {
        tail.stacked
            .push(glyph(indexed[j].1, j, SyllableFeatureRole::BelowBaseForm));
        tail.stacked.push(glyph(
            indexed[j + 1].1,
            j + 1,
            SyllableFeatureRole::BelowBaseForm,
        ));
        j += 2;
    }
    while j < indexed.len() {
        let ch = indexed[j].1;
        let cp = ch as u32;
        if (0x103B..=0x103E).contains(&cp) {
            tail.medials.push(glyph(ch, j, SyllableFeatureRole::Medial));
        } else if cp == 0x1031 {
            tail.pre_e
                .push(glyph(ch, j, SyllableFeatureRole::PreBaseMatra));
        } else if matches!(cp, 0x102B..=0x1030 | 0x1032..=0x1038 | 0x103A) {
            tail.post_marks
                .push(glyph(ch, j, SyllableFeatureRole::VowelSign));
        } else {
            break;
        }
        j += 1;
    }
    (tail, j)
}

/// Breaks a precomposed Hangul syllable (`U+AC00..=U+D7A3`) into its L, V, and optional T Jamo.
pub fn breakdown_hangul_syllable(ch: char) -> Option<HangulSyllableParts> {
    let cp = ch as u32;
    if !(HANGUL_S_BASE..HANGUL_S_BASE + HANGUL_S_COUNT).contains(&cp) {
        return None;
    }
    let s_index = cp - HANGUL_S_BASE;
    let l_idx = s_index / HANGUL_N_COUNT;
    let v_idx = (s_index % HANGUL_N_COUNT) / HANGUL_T_COUNT;
    let t_idx = s_index % HANGUL_T_COUNT;
    Some(HangulSyllableParts {
        leading: char::from_u32(HANGUL_L_BASE + l_idx)?,
        vowel: char::from_u32(HANGUL_V_BASE + v_idx)?,
        trailing: (t_idx != 0)
            .then(|| char::from_u32(HANGUL_T_BASE + t_idx))
            .flatten(),
        leading_index: l_idx as u8,
        vowel_index: v_idx as u8,
        trailing_index: t_idx as u8,
    })
}

/// Composes a single Hangul syllable from leading, vowel, and optional trailing Jamo.
pub fn compose_hangul_parts(leading: char, vowel: char, trailing: Option<char>) -> Option<char> {
    let l_cp = leading as u32;
    let v_cp = vowel as u32;
    if !(HANGUL_L_BASE..HANGUL_L_BASE + HANGUL_L_COUNT).contains(&l_cp)
        || !(HANGUL_V_BASE..HANGUL_V_BASE + HANGUL_V_COUNT).contains(&v_cp)
    {
        return None;
    }
    let t_idx = match trailing {
        None => 0,
        Some(t) => {
            let t_cp = t as u32;
            if !(HANGUL_T_BASE + 1..HANGUL_T_BASE + HANGUL_T_COUNT).contains(&t_cp) {
                return None;
            }
            t_cp - HANGUL_T_BASE
        }
    };
    let s = HANGUL_S_BASE
        + (l_cp - HANGUL_L_BASE) * HANGUL_N_COUNT
        + (v_cp - HANGUL_V_BASE) * HANGUL_T_COUNT
        + t_idx;
    char::from_u32(s)
}

/// Decomposes all Hangul syllables in `text` to canonical NFD Jamo sequences.
pub fn decompose_hangul_nfd(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if let Some(parts) = breakdown_hangul_syllable(ch) {
            out.push(parts.leading);
            out.push(parts.vowel);
            if let Some(t) = parts.trailing {
                out.push(t);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Canonically composes Hangul Jamo (`L+V` and `LV+T`) into NFC precomposed syllables.
pub fn compose_hangul_nfc(text: &str) -> String {
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(&prev) = out.last() {
            if let Some(lv) = compose_hangul_parts(prev, ch, None) {
                if let Some(slot) = out.last_mut() {
                    *slot = lv;
                    continue;
                }
            }
            let (prev_cp, ch_cp) = (prev as u32, ch as u32);
            if (HANGUL_S_BASE..HANGUL_S_BASE + HANGUL_S_COUNT).contains(&prev_cp)
                && (prev_cp - HANGUL_S_BASE).is_multiple_of(HANGUL_T_COUNT)
                && (HANGUL_T_BASE + 1..HANGUL_T_BASE + HANGUL_T_COUNT).contains(&ch_cp)
            {
                if let (Some(lvt), Some(slot)) = (
                    char::from_u32(prev_cp + (ch_cp - HANGUL_T_BASE)),
                    out.last_mut(),
                ) {
                    *slot = lvt;
                    continue;
                }
            }
        }
        out.push(ch);
    }
    out.into_iter().collect()
}
