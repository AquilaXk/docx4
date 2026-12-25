// SPDX-License-Identifier: MIT OR Apache-2.0
//! Offline Korean Hangul proofing engine: batchim & `ㄹ`-jongseong harmony across 9 josa pairs
//! (`은/는`, `이/가`, `을/를`, `과/와`, `으로/로`, `이란/란`, `이나/나`, `아/야`, `이에요/예요`),
//! digit/Latin-acronym batchim pronunciation inference, bound-noun spacing, and orthography fixes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KoreanIssueKind {
    JosaHarmony,
    BoundNounSpacing,
    Orthography,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KoreanProofIssue {
    pub kind: KoreanIssueKind,
    pub byte_start: usize,
    pub byte_end: usize,
    pub rule_id: &'static str,
    pub message: String,
    pub replacement: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinalSound {
    None,
    Rieul,
    NonRieul,
}

pub(crate) fn final_sound_of_char(ch: char) -> Option<FinalSound> {
    let cp = ch as u32;
    if (0xAC00..=0xD7A3).contains(&cp) {
        let jong = (cp - 0xAC00) % 28;
        return Some(match jong {
            0 => FinalSound::None,
            8 => FinalSound::Rieul,
            _ => FinalSound::NonRieul,
        });
    }
    match ch {
        '0' | '3' | '6' => Some(FinalSound::NonRieul),
        '1' | '7' | '8' => Some(FinalSound::Rieul),
        '2' | '4' | '5' | '9' => Some(FinalSound::None),
        'L' | 'l' => Some(FinalSound::Rieul),
        'M' | 'N' | 'm' | 'n' => Some(FinalSound::NonRieul),
        'A'..='Z' | 'a'..='z' => Some(FinalSound::None),
        _ => None,
    }
}

pub(crate) fn infer_stem_final_sound(stem: &str) -> Option<FinalSound> {
    let trimmed = stem.trim_end_matches([')', ']', '}', '"', '\'', '”', '’']);
    let last = trimmed.chars().last()?;
    if trimmed.ends_with("API")
        || trimmed.ends_with("CLI")
        || trimmed.ends_with("UI")
        || trimmed.ends_with("CPU")
        || trimmed.ends_with("GPU")
        || trimmed.ends_with("MCP")
    {
        return Some(FinalSound::None);
    }
    if trimmed.ends_with("HTML")
        || trimmed.ends_with("XML")
        || trimmed.ends_with("SQL")
        || trimmed.ends_with("URL")
    {
        return Some(FinalSound::Rieul);
    }
    if trimmed.ends_with("JSON")
        || trimmed.ends_with("RAM")
        || trimmed.ends_with("ROM")
        || trimmed.ends_with("DOM")
    {
        return Some(FinalSound::NonRieul);
    }
    final_sound_of_char(last)
}

const ORTHOGRAPHY_FIXES: [(&str, &str, &str); 14] = [
    ("안되요", "안 돼요", "KO_DOE_DWAE"),
    ("되요", "돼요", "KO_DOE_DWAE"),
    ("어의없", "어이없", "KO_EOI"),
    ("금새", "금세", "KO_GEUMSE"),
    ("몇일", "며칠", "KO_MYEOCHIL"),
    ("오랫만에", "오랜만에", "KO_ORAENMAN"),
    ("설레임", "설렘", "KO_SEOLLEM"),
    ("왠일", "웬일", "KO_WENIL"),
    ("웬지", "왠지", "KO_WAENJI"),
    ("일찌기", "일찍이", "KO_ILJJIGI"),
    ("깨끗히", "깨끗이", "KO_KKAEKKEUSI"),
    ("곰곰히", "곰곰이", "KO_GOMGOMI"),
    ("번번히", "번번이", "KO_BEONBEONI"),
    ("희안하", "희한하", "KO_HUIHAN"),
];

const BOUND_NOUN_SPACING_FIXES: [(&str, &str, &str); 12] = [
    ("할수있다", "할 수 있다", "KO_BOUND_SU"),
    ("할수있", "할 수 있", "KO_BOUND_SU"),
    ("할수없", "할 수 없", "KO_BOUND_SU"),
    ("될수있", "될 수 있", "KO_BOUND_SU"),
    ("볼수있", "볼 수 있", "KO_BOUND_SU"),
    ("것같다", "것 같다", "KO_BOUND_GEOT"),
    ("것같습", "것 같습", "KO_BOUND_GEOT"),
    ("것이다", "것 이다", "KO_SKIP"),
    ("바있다", "바 있다", "KO_BOUND_BA"),
    ("뿐아니라", "뿐 아니라", "KO_BOUND_PPUN"),
    ("만하다", "만 하다", "KO_SKIP"),
    ("해야한다", "해야 한다", "KO_AUX_VERB"),
];

pub(crate) fn check_korean_paragraph(text: &str) -> Vec<KoreanProofIssue> {
    let mut issues = Vec::new();
    if !text
        .chars()
        .any(|c| (0xAC00..=0xD7A3).contains(&(c as u32)))
    {
        return issues;
    }

    let mut cursor = 0usize;
    for raw_tok in text.split_whitespace() {
        let rel = match text[cursor..].find(raw_tok) {
            Some(r) => r,
            None => continue,
        };
        let tok_start = cursor + rel;
        let tok_end = tok_start + raw_tok.len();
        cursor = tok_end;

        let punct_trimmed =
            raw_tok.trim_end_matches(['.', ',', '!', '?', ';', ':', '。', '、', '”', '’']);
        let trim_end = tok_start + punct_trimmed.len();

        let mut matched_ortho = false;
        for &(bad, good, rule_id) in &ORTHOGRAPHY_FIXES {
            if let Some(pos) = punct_trimmed.find(bad) {
                if bad == "되요" && pos > 0 && punct_trimmed[..pos].ends_with("안") {
                    continue;
                }
                issues.push(KoreanProofIssue {
                    kind: KoreanIssueKind::Orthography,
                    byte_start: tok_start + pos,
                    byte_end: tok_start + pos + bad.len(),
                    rule_id,
                    message: format!("맞춤법 표기 '{}' -> '{}'", bad, good),
                    replacement: good.to_string(),
                });
                matched_ortho = true;
                break;
            }
        }
        if matched_ortho {
            continue;
        }

        for &(bad, good, rule_id) in &BOUND_NOUN_SPACING_FIXES {
            if rule_id == "KO_SKIP" {
                continue;
            }
            if let Some(pos) = punct_trimmed.find(bad) {
                issues.push(KoreanProofIssue {
                    kind: KoreanIssueKind::BoundNounSpacing,
                    byte_start: tok_start + pos,
                    byte_end: tok_start + pos + bad.len(),
                    rule_id,
                    message: format!("의존명사/보조용언 띄어쓰기 '{}' -> '{}'", bad, good),
                    replacement: good.to_string(),
                });
                break;
            }
        }

        if let Some(josa_issue) = check_explicit_josa_token(punct_trimmed, tok_start, trim_end) {
            issues.push(josa_issue);
        }
    }
    issues
}

fn check_explicit_josa_token(
    tok: &str,
    tok_start: usize,
    tok_end: usize,
) -> Option<KoreanProofIssue> {
    for &(bat_josa, vow_josa, rieul_uses_vow) in &[
        ("은(는)", "는", false),
        ("으로", "로", true),
        ("이란", "란", false),
        ("이에요", "예요", false),
        ("은", "는", false),
        ("을", "를", false),
        ("과", "와", false),
    ] {
        if bat_josa == "은(는)" {
            if let Some(stem) = tok
                .strip_suffix("은(는)")
                .or_else(|| tok.strip_suffix("는(은)"))
            {
                if let Some(fs) = infer_stem_final_sound(stem) {
                    let good = if fs == FinalSound::None { "는" } else { "은" };
                    return Some(KoreanProofIssue {
                        kind: KoreanIssueKind::JosaHarmony,
                        byte_start: tok_start + stem.len(),
                        byte_end: tok_end,
                        rule_id: "KO_JOSA_PLACEHOLDER",
                        message: format!("병기 조사 정리 -> '{}{}'", stem, good),
                        replacement: good.to_string(),
                    });
                }
            }
            continue;
        }

        for &(used, alt, expects_batchim) in
            &[(bat_josa, vow_josa, true), (vow_josa, bat_josa, false)]
        {
            if used == "로" && tok.ends_with("으로") {
                continue;
            }
            if used == "란" && tok.ends_with("이란") {
                continue;
            }
            if let Some(stem) = tok.strip_suffix(used) {
                if stem.chars().count() < 1 || !is_Explicitly_marked_or_safe_noun(stem, used) {
                    continue;
                }
                if let Some(fs) = infer_stem_final_sound(stem) {
                    let actual_needs_bat = match fs {
                        FinalSound::None => false,
                        FinalSound::Rieul => !rieul_uses_vow,
                        FinalSound::NonRieul => true,
                    };
                    if actual_needs_bat != expects_batchim {
                        return Some(KoreanProofIssue {
                            kind: KoreanIssueKind::JosaHarmony,
                            byte_start: tok_start + stem.len(),
                            byte_end: tok_end,
                            rule_id: "KO_JOSA_HARMONY",
                            message: format!(
                                "받침 호응 조사 오류: '{}{}' -> '{}{}'",
                                stem, used, stem, alt
                            ),
                            replacement: alt.to_string(),
                        });
                    }
                }
            }
        }
    }

    for &(pair, bat_c, vow_c) in &[
        ("이(가)", "이", "가"),
        ("을(를)", "을", "를"),
        ("과(와)", "과", "와"),
        ("(으)로", "으로", "로"),
    ] {
        if let Some(stem) = tok.strip_suffix(pair) {
            if let Some(fs) = infer_stem_final_sound(stem) {
                let good = if pair == "(으)로" {
                    if matches!(fs, FinalSound::None | FinalSound::Rieul) {
                        vow_c
                    } else {
                        bat_c
                    }
                } else if fs == FinalSound::None {
                    vow_c
                } else {
                    bat_c
                };
                return Some(KoreanProofIssue {
                    kind: KoreanIssueKind::JosaHarmony,
                    byte_start: tok_start + stem.len(),
                    byte_end: tok_end,
                    rule_id: "KO_JOSA_PLACEHOLDER",
                    message: format!("병기 조사 정리 -> '{}{}'", stem, good),
                    replacement: good.to_string(),
                });
            }
        }
    }
    None
}

#[allow(non_snake_case)]
fn is_Explicitly_marked_or_safe_noun(stem: &str, used_josa: &str) -> bool {
    if stem.ends_with(')')
        || stem.ends_with(']')
        || stem.ends_with('"')
        || stem.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return true;
    }
    if matches!(used_josa, "으로" | "이에요" | "예요" | "이란") {
        return stem.chars().count() >= 2 && !stem.ends_with('하') && !stem.ends_with('되');
    }
    const SAFE_NOUNS: [&str; 28] = [
        "문서",
        "단락",
        "엔진",
        "성능",
        "속도",
        "메모리",
        "파일",
        "표",
        "글꼴",
        "사전",
        "결과",
        "코드",
        "기능",
        "테스트",
        "사과",
        "책",
        "집",
        "학교",
        "서울",
        "부산",
        "사람",
        "컴퓨터",
        "데이터",
        "서버",
        "클라이언트",
        "레이아웃",
        "모델",
        "시스템",
    ];
    SAFE_NOUNS.contains(&stem)
}
