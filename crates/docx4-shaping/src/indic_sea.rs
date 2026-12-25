// SPDX-License-Identifier: MIT OR Apache-2.0
//! South and Southeast Asian orthographic syllable analyzer and visual reorderer
//! (Devanagari, Bengali, Tamil, Thai, Lao, Khmer, Myanmar) with dotted-circle validation.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrahmicCategory {
    Consonant,
    IndependentVowel,
    DependentPreVowel,
    DependentTwoPartVowel,
    DependentPostVowel,
    Virama,
    Nukta,
    ToneOrAnusvara,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndicSyllableSpan {
    pub byte_start: usize,
    pub byte_end: usize,
    pub visual_chars: Vec<char>,
    pub has_dotted_circle_repair: bool,
}

pub(crate) fn classify_brahmic_or_sea(ch: char) -> BrahmicCategory {
    let cp = ch as u32;
    if matches!(
        cp,
        0x093F | 0x09BF | 0x09C7 | 0x09C8 | 0x0BC6 | 0x0BC7 | 0x0BC8 | 0x0E40..=0x0E44 | 0x0EC0..=0x0EC4 | 0x17C1..=0x17C3 | 0x1031
    ) {
        return BrahmicCategory::DependentPreVowel;
    }
    if matches!(
        cp,
        0x09CB | 0x09CC | 0x0BCA | 0x0BCB | 0x0BCC | 0x17BE..=0x17C0 | 0x17C4 | 0x17C5
    ) {
        return BrahmicCategory::DependentTwoPartVowel;
    }
    if matches!(cp, 0x094D | 0x09CD | 0x0BCD | 0x0E3A | 0x17D2 | 0x1039) {
        return BrahmicCategory::Virama;
    }
    if matches!(cp, 0x093C | 0x09BC) {
        return BrahmicCategory::Nukta;
    }
    if matches!(
        cp,
        0x0901..=0x0903 | 0x0981..=0x0983 | 0x0B82 | 0x0E48..=0x0E4C | 0x0EC8..=0x0ECC | 0x17C6..=0x17CB | 0x1036..=0x1038
    ) {
        return BrahmicCategory::ToneOrAnusvara;
    }
    if (0x0915..=0x0939).contains(&cp)
        || (0x0995..=0x09B9).contains(&cp)
        || (0x0B95..=0x0BB9).contains(&cp)
        || (0x0E01..=0x0E2E).contains(&cp)
        || (0x0E81..=0x0EAE).contains(&cp)
        || (0x1780..=0x17A2).contains(&cp)
        || (0x1000..=0x1021).contains(&cp)
    {
        return BrahmicCategory::Consonant;
    }
    if (0x0904..=0x0914).contains(&cp)
        || (0x0985..=0x0994).contains(&cp)
        || (0x0B85..=0x0B94).contains(&cp)
        || (0x17A3..=0x17B3).contains(&cp)
        || (0x1023..=0x102A).contains(&cp)
    {
        return BrahmicCategory::IndependentVowel;
    }
    if (0x093A..=0x094C).contains(&cp)
        || (0x09BE..=0x09CC).contains(&cp)
        || (0x0BBE..=0x0BCC).contains(&cp)
        || (0x0E30..=0x0E39).contains(&cp)
        || (0x0EB0..=0x0EB9).contains(&cp)
        || (0x17B6..=0x17BD).contains(&cp)
        || (0x102B..=0x1035).contains(&cp)
    {
        return BrahmicCategory::DependentPostVowel;
    }
    BrahmicCategory::Other
}

fn split_two_part_matra(ch: char) -> Option<(char, char)> {
    match ch {
        '\u{09CB}' => Some(('\u{09C7}', '\u{09BE}')),
        '\u{09CC}' => Some(('\u{09C7}', '\u{09D7}')),
        '\u{0BCA}' => Some(('\u{0BC6}', '\u{0BBE}')),
        '\u{0BCB}' => Some(('\u{0BC7}', '\u{0BBE}')),
        '\u{0BCC}' => Some(('\u{0BC6}', '\u{0BD7}')),
        '\u{17C4}' => Some(('\u{17C1}', '\u{17B6}')),
        '\u{17C5}' => Some(('\u{17C1}', '\u{17B7}')),
        _ => None,
    }
}

pub(crate) fn decompose_thai_lao_sara_am(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '\u{0E33}' => {
                out.push('\u{0E4D}');
                out.push('\u{0E32}');
            }
            '\u{0EB3}' => {
                out.push('\u{0ECD}');
                out.push('\u{0EB2}');
            }
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn shape_indic_and_sea_syllables(text: &str) -> Vec<IndicSyllableSpan> {
    let normalized = decompose_thai_lao_sara_am(text);
    let indexed: Vec<(usize, char)> = normalized.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < indexed.len() {
        let (b_start, ch0) = indexed[i];
        let cat0 = classify_brahmic_or_sea(ch0);

        if matches!(
            cat0,
            BrahmicCategory::DependentPreVowel
                | BrahmicCategory::DependentTwoPartVowel
                | BrahmicCategory::DependentPostVowel
                | BrahmicCategory::Virama
                | BrahmicCategory::Nukta
                | BrahmicCategory::ToneOrAnusvara
        ) {
            if matches!(ch0 as u32, 0x0E40..=0x0E44 | 0x0EC0..=0x0EC4)
                && i + 1 < indexed.len()
                && classify_brahmic_or_sea(indexed[i + 1].1) == BrahmicCategory::Consonant
            {
                let mut vis = vec![ch0, indexed[i + 1].1];
                let mut j = i + 2;
                while j < indexed.len()
                    && matches!(
                        classify_brahmic_or_sea(indexed[j].1),
                        BrahmicCategory::DependentPostVowel | BrahmicCategory::ToneOrAnusvara
                    )
                {
                    vis.push(indexed[j].1);
                    j += 1;
                }
                let b_end = if j < indexed.len() {
                    indexed[j].0
                } else {
                    normalized.len()
                };
                out.push(IndicSyllableSpan {
                    byte_start: b_start,
                    byte_end: b_end,
                    visual_chars: vis,
                    has_dotted_circle_repair: false,
                });
                i = j;
                continue;
            }
            let b_end = b_start + ch0.len_utf8();
            out.push(IndicSyllableSpan {
                byte_start: b_start,
                byte_end: b_end,
                visual_chars: vec!['\u{25CC}', ch0],
                has_dotted_circle_repair: true,
            });
            i += 1;
            continue;
        }

        if matches!(
            cat0,
            BrahmicCategory::Consonant | BrahmicCategory::IndependentVowel
        ) {
            let mut base_cluster = vec![ch0];
            let mut j = i + 1;
            if j < indexed.len() && classify_brahmic_or_sea(indexed[j].1) == BrahmicCategory::Nukta
            {
                base_cluster.push(indexed[j].1);
                j += 1;
            }
            while j + 1 < indexed.len()
                && classify_brahmic_or_sea(indexed[j].1) == BrahmicCategory::Virama
                && classify_brahmic_or_sea(indexed[j + 1].1) == BrahmicCategory::Consonant
            {
                base_cluster.push(indexed[j].1);
                base_cluster.push(indexed[j + 1].1);
                j += 2;
                if j < indexed.len()
                    && classify_brahmic_or_sea(indexed[j].1) == BrahmicCategory::Nukta
                {
                    base_cluster.push(indexed[j].1);
                    j += 1;
                }
            }

            let mut pre_vowels = Vec::new();
            let mut post_marks = Vec::new();
            while j < indexed.len() {
                let m = indexed[j].1;
                match classify_brahmic_or_sea(m) {
                    BrahmicCategory::DependentPreVowel => {
                        pre_vowels.push(m);
                        j += 1;
                    }
                    BrahmicCategory::DependentTwoPartVowel => {
                        if let Some((pre_m, post_m)) = split_two_part_matra(m) {
                            pre_vowels.push(pre_m);
                            post_marks.push(post_m);
                        } else {
                            post_marks.push(m);
                        }
                        j += 1;
                    }
                    BrahmicCategory::DependentPostVowel
                    | BrahmicCategory::ToneOrAnusvara
                    | BrahmicCategory::Virama => {
                        post_marks.push(m);
                        j += 1;
                    }
                    _ => break,
                }
            }

            let mut visual =
                Vec::with_capacity(pre_vowels.len() + base_cluster.len() + post_marks.len());
            visual.extend(pre_vowels);
            visual.extend(base_cluster);
            visual.extend(post_marks);
            let b_end = if j < indexed.len() {
                indexed[j].0
            } else {
                normalized.len()
            };
            out.push(IndicSyllableSpan {
                byte_start: b_start,
                byte_end: b_end,
                visual_chars: visual,
                has_dotted_circle_repair: false,
            });
            i = j;
        } else {
            let b_end = b_start + ch0.len_utf8();
            out.push(IndicSyllableSpan {
                byte_start: b_start,
                byte_end: b_end,
                visual_chars: vec![ch0],
                has_dotted_circle_repair: false,
            });
            i += 1;
        }
    }
    out
}
