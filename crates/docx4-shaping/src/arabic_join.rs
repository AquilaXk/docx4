// SPDX-License-Identifier: MIT OR Apache-2.0
//! Contextual Arabic cursive shaper (`isol`/`init`/`medi`/`fina`), `Lam-Alef` ligature composer,
//! and kashida (`Tatweel`) justification slot detector.

use crate::arabic_data::{
    arabic_joining_type, lam_alef_ligature, lookup_arabic_forms, ArabicJoiningType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArabicPositionalForm {
    Isolated,
    Initial,
    Medial,
    Final,
}

impl ArabicPositionalForm {
    pub fn opentype_feature_tag(self) -> [u8; 4] {
        match self {
            Self::Isolated => *b"isol",
            Self::Initial => *b"init",
            Self::Medial => *b"medi",
            Self::Final => *b"fina",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedArabicChar {
    pub logical_char_offset: usize,
    pub original_char: char,
    pub shaped_char: char,
    pub form: ArabicPositionalForm,
    pub kashida_after: bool,
}

pub fn shape_arabic_logical_run(text: &str) -> Vec<ShapedArabicChar> {
    let raw_chars: Vec<char> = text.chars().collect();
    if raw_chars.is_empty() {
        return Vec::new();
    }

    let mut collapsed: Vec<(usize, char, bool)> = Vec::with_capacity(raw_chars.len());
    let mut i = 0usize;
    while i < raw_chars.len() {
        let ch = raw_chars[i];
        if ch == '\u{0644}' {
            let mut next_non_trans = i + 1;
            while next_non_trans < raw_chars.len()
                && arabic_joining_type(raw_chars[next_non_trans]) == ArabicJoiningType::Transparent
            {
                next_non_trans += 1;
            }
            if next_non_trans < raw_chars.len() {
                let cand_alef = raw_chars[next_non_trans] as u32;
                if matches!(cand_alef, 0x0622 | 0x0623 | 0x0625 | 0x0627) {
                    let prev_joins_left = find_prev_non_transparent_collapsed(&collapsed)
                        .map(joins_to_following)
                        .unwrap_or(false);
                    if let Some(lig) = lam_alef_ligature(cand_alef, prev_joins_left) {
                        collapsed.push((i, lig, true));
                        for &mark in &raw_chars[i + 1..next_non_trans] {
                            collapsed.push((i + 1, mark, false));
                        }
                        i = next_non_trans + 1;
                        continue;
                    }
                }
            }
        }
        collapsed.push((i, ch, false));
        i += 1;
    }

    let m = collapsed.len();
    let jtypes: Vec<ArabicJoiningType> = collapsed
        .iter()
        .map(|&(_, ch, is_lam_alef)| {
            if is_lam_alef {
                ArabicJoiningType::RightJoining
            } else {
                arabic_joining_type(ch)
            }
        })
        .collect();

    let mut out = Vec::with_capacity(m);
    for idx in 0..m {
        let (orig_off, ch, is_lam_alef) = collapsed[idx];
        let jt = jtypes[idx];
        if jt == ArabicJoiningType::Transparent || jt == ArabicJoiningType::NonJoining {
            out.push(ShapedArabicChar {
                logical_char_offset: orig_off,
                original_char: ch,
                shaped_char: ch,
                form: ArabicPositionalForm::Isolated,
                kashida_after: false,
            });
            continue;
        }

        let prev_jt = (0..idx)
            .rev()
            .map(|p| jtypes[p])
            .find(|&t| t != ArabicJoiningType::Transparent);
        let next_jt = ((idx + 1)..m)
            .map(|p| jtypes[p])
            .find(|&t| t != ArabicJoiningType::Transparent);

        let joins_prev = prev_jt.map(joins_type_to_following).unwrap_or(false)
            && matches!(
                jt,
                ArabicJoiningType::RightJoining
                    | ArabicJoiningType::DualJoining
                    | ArabicJoiningType::JoinCausing
            );
        let joins_next = matches!(
            jt,
            ArabicJoiningType::DualJoining | ArabicJoiningType::JoinCausing
        ) && next_jt.map(joins_type_to_preceding).unwrap_or(false);

        let form = match (joins_prev, joins_next) {
            (false, false) => ArabicPositionalForm::Isolated,
            (false, true) => ArabicPositionalForm::Initial,
            (true, true) => ArabicPositionalForm::Medial,
            (true, false) => ArabicPositionalForm::Final,
        };

        let shaped_char = if is_lam_alef {
            ch
        } else if let Some(entry) = lookup_arabic_forms(ch) {
            let cp = match form {
                ArabicPositionalForm::Isolated => entry.isolated,
                ArabicPositionalForm::Initial => entry.initial,
                ArabicPositionalForm::Medial => entry.medial,
                ArabicPositionalForm::Final => entry.final_form,
            };
            char::from_u32(cp).unwrap_or(ch)
        } else {
            ch
        };

        let kashida_after = joins_next
            && matches!(
                ch,
                '\u{0628}'
                    | '\u{062A}'
                    | '\u{062B}'
                    | '\u{0633}'
                    | '\u{0634}'
                    | '\u{0635}'
                    | '\u{0636}'
                    | '\u{0637}'
                    | '\u{0638}'
                    | '\u{0641}'
                    | '\u{0642}'
                    | '\u{0643}'
                    | '\u{0644}'
                    | '\u{0645}'
                    | '\u{0646}'
                    | '\u{064A}'
            );

        out.push(ShapedArabicChar {
            logical_char_offset: orig_off,
            original_char: ch,
            shaped_char,
            form,
            kashida_after,
        });
    }
    out
}

fn find_prev_non_transparent_collapsed(collapsed: &[(usize, char, bool)]) -> Option<char> {
    for &(_, ch, is_la) in collapsed.iter().rev() {
        if is_la {
            return Some(ch);
        }
        if arabic_joining_type(ch) != ArabicJoiningType::Transparent {
            return Some(ch);
        }
    }
    None
}

fn joins_to_following(ch: char) -> bool {
    joins_type_to_following(arabic_joining_type(ch))
}

fn joins_type_to_following(jt: ArabicJoiningType) -> bool {
    matches!(
        jt,
        ArabicJoiningType::DualJoining | ArabicJoiningType::JoinCausing
    )
}

fn joins_type_to_preceding(jt: ArabicJoiningType) -> bool {
    matches!(
        jt,
        ArabicJoiningType::RightJoining
            | ArabicJoiningType::DualJoining
            | ArabicJoiningType::JoinCausing
    )
}
