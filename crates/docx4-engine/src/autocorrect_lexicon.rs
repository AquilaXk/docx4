// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MathAutoCorrectRule {
    pub trigger: &'static str,
    pub replacement: &'static str,
}

pub const MATH_AUTOCORRECT_CORE: &[MathAutoCorrectRule] = &[
    MathAutoCorrectRule {
        trigger: "\\alpha",
        replacement: "\u{03B1}",
    },
    MathAutoCorrectRule {
        trigger: "\\beta",
        replacement: "\u{03B2}",
    },
    MathAutoCorrectRule {
        trigger: "\\gamma",
        replacement: "\u{03B3}",
    },
    MathAutoCorrectRule {
        trigger: "\\delta",
        replacement: "\u{03B4}",
    },
    MathAutoCorrectRule {
        trigger: "\\pi",
        replacement: "\u{03C0}",
    },
    MathAutoCorrectRule {
        trigger: "\\sigma",
        replacement: "\u{03C3}",
    },
    MathAutoCorrectRule {
        trigger: "\\omega",
        replacement: "\u{03C9}",
    },
    MathAutoCorrectRule {
        trigger: "\\infty",
        replacement: "\u{221E}",
    },
    MathAutoCorrectRule {
        trigger: "\\leq",
        replacement: "\u{2264}",
    },
    MathAutoCorrectRule {
        trigger: "\\geq",
        replacement: "\u{2265}",
    },
    MathAutoCorrectRule {
        trigger: "\\neq",
        replacement: "\u{2260}",
    },
    MathAutoCorrectRule {
        trigger: "\\approx",
        replacement: "\u{2248}",
    },
    MathAutoCorrectRule {
        trigger: "\\times",
        replacement: "\u{00D7}",
    },
    MathAutoCorrectRule {
        trigger: "\\pm",
        replacement: "\u{00B1}",
    },
    MathAutoCorrectRule {
        trigger: "\\rightarrow",
        replacement: "\u{2192}",
    },
    MathAutoCorrectRule {
        trigger: "\\Rightarrow",
        replacement: "\u{21D2}",
    },
];

pub fn expand_math_autocorrect(input: &str) -> String {
    let mut out = input.to_string();
    for rule in MATH_AUTOCORRECT_CORE {
        if out.contains(rule.trigger) {
            out = out.replace(rule.trigger, rule.replacement);
        }
    }
    out
}

pub fn lookup_autotext_expansion(locale: &str, token: &str) -> Option<&'static str> {
    let is_ko = locale.starts_with("ko");
    match token.trim() {
        "attn" => Some(if is_ko {
            "수신 참조:"
        } else {
            "Attention:"
        }),
        "conf" => Some(if is_ko {
            "대외비 문서"
        } else {
            "CONFIDENTIAL"
        }),
        "regards" => Some(if is_ko {
            "감사합니다."
        } else {
            "Best regards,"
        }),
        "sincerely" => Some(if is_ko {
            "귀하의 건승을 빕니다."
        } else {
            "Sincerely,"
        }),
        _ => None,
    }
}

pub fn apply_locale_case_fold(locale: &str, text: &str, uppercase: bool) -> String {
    let turkic = locale.starts_with("tr") || locale.starts_with("az");
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if turkic {
            match (uppercase, ch) {
                (true, 'i') => {
                    out.push('\u{0130}');
                    continue;
                }
                (true, '\u{0131}') => {
                    out.push('I');
                    continue;
                }
                (false, 'I') => {
                    out.push('\u{0131}');
                    continue;
                }
                (false, '\u{0130}') => {
                    out.push('i');
                    continue;
                }
                _ => {}
            }
        }
        if uppercase {
            for u in ch.to_uppercase() {
                out.push(u);
            }
        } else {
            for l in ch.to_lowercase() {
                out.push(l);
            }
        }
    }
    out
}
