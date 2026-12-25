// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 font substitution engine (`METRIC_TWINS`), calibrated `Aptos`/`Calibri`/`Times` metric tables,
//! legacy Windows charset suffix stripping, `Symbol` & `Wingdings` PUA remapping, and bounded `FallbackListMemo`.

use std::collections::{BTreeMap, VecDeque};

use docx4_units::{HalfPt, Twip};

pub const FAMILY_CACHE_MAX: usize = 4096;
pub const FAMILY_KEY_MAX: usize = 256;

pub static METRIC_TWIN_GROUPS: &[&[&str]] = &[
    &["Calibri", "Carlito"],
    &["Calibri Light", "Carlito"],
    &["Aptos", "Inter", "Carlito"],
    &["Aptos Display", "Inter", "Carlito"],
    &["Aptos Narrow", "Liberation Sans Narrow", "Carlito"],
    &["Aptos Serif", "Caladea", "Liberation Serif", "Tinos"],
    &["Aptos Mono", "Cousine", "Liberation Mono"],
    &["Cambria", "Caladea"],
    &[
        "Cambria Math",
        "STIX Two Math",
        "Latin Modern Math",
        "Caladea",
    ],
    &[
        "Arial",
        "Liberation Sans",
        "Arimo",
        "Helvetica",
        "Nimbus Sans",
    ],
    &[
        "Arial Narrow",
        "Liberation Sans Narrow",
        "Nimbus Sans Narrow",
    ],
    &["Arial Black", "Liberation Sans", "Arimo"],
    &[
        "Times New Roman",
        "Liberation Serif",
        "Tinos",
        "Times",
        "Nimbus Roman",
    ],
    &[
        "Courier New",
        "Liberation Mono",
        "Cousine",
        "Courier",
        "Nimbus Mono PS",
    ],
    &["Georgia", "Gelasio", "Liberation Serif", "Tinos"],
    &[
        "Palatino Linotype",
        "Book Antiqua",
        "Palatino",
        "TeX Gyre Pagella",
        "P052",
    ],
    &[
        "Garamond",
        "EB Garamond",
        "URW Garamond",
        "Liberation Serif",
    ],
    &["Century Schoolbook", "C059", "TeX Gyre Schola"],
    &["Avant Garde", "URW Gothic", "TeX Gyre Adventor"],
    &["Bookman Old Style", "URW Bookman", "TeX Gyre Bonum"],
    &["Segoe UI", "Noto Sans", "Carlito", "Helvetica Neue"],
    &["Tahoma", "Verdana", "DejaVu Sans", "Liberation Sans"],
    &["Trebuchet MS", "Ubuntu", "Carlito"],
    &[
        "Consolas",
        "Cascadia Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Cousine",
    ],
    &[
        "Malgun Gothic",
        "맑은 고딕",
        "Noto Sans CJK KR",
        "Apple SD Gothic Neo",
    ],
    &[
        "Batang",
        "바탕",
        "BatangChe",
        "Noto Serif CJK KR",
        "AppleMyungjo",
    ],
    &[
        "Gulim",
        "굴림",
        "Dotum",
        "돋움",
        "Noto Sans CJK KR",
        "Apple SD Gothic Neo",
    ],
    &[
        "MS Mincho",
        "ＭＳ 明朝",
        "Yu Mincho",
        "Noto Serif CJK JP",
        "Hiragino Mincho ProN",
    ],
    &[
        "MS Gothic",
        "ＭＳ ゴシック",
        "Yu Gothic",
        "Meiryo",
        "Noto Sans CJK JP",
    ],
    &[
        "SimSun",
        "宋体",
        "NSimSun",
        "Noto Serif CJK SC",
        "Songti SC",
    ],
    &[
        "Microsoft YaHei",
        "微软雅黑",
        "SimHei",
        "Noto Sans CJK SC",
        "PingFang SC",
    ],
    &["PMingLiU", "新細明體", "MingLiU", "Noto Serif CJK TC"],
    &[
        "Microsoft JhengHei",
        "微軟正黑體",
        "Noto Sans CJK TC",
        "PingFang TC",
    ],
    &[
        "TH Sarabun New",
        "TH SarabunPSK",
        "Sarabun",
        "Noto Serif Thai",
    ],
    &["Cordia New", "Angsana New", "Noto Sans Thai"],
    &[
        "David",
        "FrankRuehl",
        "Noto Serif Hebrew",
        "Noto Sans Hebrew",
    ],
    &[
        "Traditional Arabic",
        "Simplified Arabic",
        "Amiri",
        "Noto Naskh Arabic",
    ],
    &["Mangal", "Nirmala UI", "Noto Sans Devanagari"],
];

const LEGACY_CHARSET_SUFFIXES: &[&str] = &[
    " CE",
    " Cyr",
    " CYR",
    " Greek",
    " Tur",
    " TUR",
    " Baltic",
    " BALTIC",
    " Arabic",
    " Hebrew",
    " Viet",
    " Thai",
    " Western",
    " Central European",
];

pub fn strip_legacy_charset_suffix(family: &str) -> &str {
    let trimmed = family.trim();
    for &suf in LEGACY_CHARSET_SUFFIXES {
        if trimmed.len() > suf.len() && trimmed.ends_with(suf) {
            return trimmed[..trimmed.len() - suf.len()].trim_end();
        }
    }
    trimmed
}

#[derive(Debug, Clone)]
pub struct FallbackListMemo {
    order: VecDeque<String>,
    cache: BTreeMap<String, Vec<String>>,
}

impl Default for FallbackListMemo {
    fn default() -> Self {
        Self::new()
    }
}

impl FallbackListMemo {
    pub fn new() -> Self {
        Self {
            order: VecDeque::new(),
            cache: BTreeMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.cache.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }

    pub fn resolve_candidates(&mut self, requested_family: &str) -> Vec<String> {
        let stripped = strip_legacy_charset_suffix(requested_family);
        let key: String = stripped
            .chars()
            .take(FAMILY_KEY_MAX)
            .flat_map(|c| c.to_lowercase())
            .collect();

        if let Some(existing) = self.cache.get(&key) {
            return existing.clone();
        }

        let mut list = Vec::new();
        if !stripped.is_empty() {
            list.push(stripped.to_string());
        }
        for group in METRIC_TWIN_GROUPS {
            if group.iter().any(|g| g.eq_ignore_ascii_case(stripped)) {
                for &cand in *group {
                    if !list.iter().any(|x| x.eq_ignore_ascii_case(cand)) {
                        list.push(cand.to_string());
                    }
                }
            }
        }
        for universal in ["Carlito", "Noto Sans CJK KR", "Liberation Sans"] {
            if !list.iter().any(|x| x.eq_ignore_ascii_case(universal)) {
                list.push(universal.to_string());
            }
        }

        if self.cache.len() >= FAMILY_CACHE_MAX {
            if let Some(oldest) = self.order.pop_front() {
                self.cache.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.cache.insert(key, list.clone());
        list
    }
}

pub fn aptos_calibrated_advance_twip(ch: char, size_hps: HalfPt, bold: bool) -> Twip {
    let upem: i64 = 2048;
    let units_2048: i64 = match ch {
        ' ' | '\u{00A0}' => 424,
        'i' | 'l' | '!' | '|' | '\'' | '.' | ',' | ':' | ';' => 478,
        'I' | 'j' | 'f' | 't' | 'r' | '(' | ')' | '[' | ']' => 612,
        's' | 'c' | 'z' | 'v' | 'x' | 'y' | 'k' | 'J' => 918,
        'a' | 'b' | 'd' | 'e' | 'g' | 'h' | 'n' | 'o' | 'p' | 'q' | 'u' => 1068,
        '0'..='9' => 1094,
        'A' | 'B' | 'C' | 'D' | 'E' | 'F' | 'G' | 'H' | 'K' | 'L' | 'N' | 'O' | 'P' | 'Q' | 'R'
        | 'S' | 'T' | 'U' | 'V' | 'X' | 'Y' | 'Z' => 1280,
        'm' | 'w' => 1624,
        'M' | 'W' | '@' | '%' => 1768,
        c if (c as u32) >= 0x2E80 => 2048,
        _ => 1040,
    };
    let adjusted = if bold && (ch as u32) < 0x2E80 {
        (units_2048 * 104) / 100
    } else {
        units_2048
    };
    let size_tw = size_hps.to_twip().0 as i64;
    Twip(((adjusted * size_tw + upem / 2) / upem) as i32)
}

pub fn symbol_font_vertical_metrics(family: &str, size_hps: HalfPt) -> Option<(Twip, Twip, Twip)> {
    let lower = strip_legacy_charset_suffix(family);
    let (asc_ratio, desc_ratio) = if lower.eq_ignore_ascii_case("Symbol") {
        (1005i64, 216i64)
    } else if lower.eq_ignore_ascii_case("Wingdings")
        || lower.eq_ignore_ascii_case("Wingdings 2")
        || lower.eq_ignore_ascii_case("Wingdings 3")
        || lower.eq_ignore_ascii_case("Webdings")
    {
        (899i64, 205i64)
    } else {
        return None;
    };
    let em_tw = size_hps.to_twip().0 as i64;
    let asc = ((asc_ratio * em_tw + 500) / 1000) as i32;
    let desc = ((desc_ratio * em_tw + 500) / 1000) as i32;
    Some((Twip(asc), Twip(desc), Twip((asc + desc).max(20))))
}

pub fn remap_symbol_or_wingdings_char(family: &str, ch: char) -> char {
    let raw = ch as u32;
    let code = if (0xF020..=0xF0FF).contains(&raw) {
        (raw - 0xF000) as u8
    } else if (0x0020..=0x00FF).contains(&raw) {
        raw as u8
    } else {
        return ch;
    };

    let stripped = strip_legacy_charset_suffix(family);
    if stripped.eq_ignore_ascii_case("Symbol") {
        return SYMBOL_MAP[(code - 0x20) as usize];
    }
    if stripped.eq_ignore_ascii_case("Wingdings") {
        return WINGDINGS_MAP[(code - 0x20) as usize];
    }
    ch
}

pub static SYMBOL_MAP: [char; 224] = [
    ' ', '!', '∀', '#', '∃', '%', '&', '∋', '(', ')', '*', '+', ',', '−', '.', '/', '0', '1', '2',
    '3', '4', '5', '6', '7', '8', '9', ':', ';', '<', '=', '>', '?', '≅', 'Α', 'Β', 'Χ', 'Δ', 'Ε',
    'Φ', 'Γ', 'Η', 'Ι', 'ϑ', 'Κ', 'Λ', 'Μ', 'Ν', 'Ο', 'Π', 'Θ', 'Ρ', 'Σ', 'Τ', 'Υ', 'ς', 'Ω', 'Ξ',
    'Ψ', 'Ζ', '[', '∴', ']', '⊥', '_', '‾', 'α', 'β', 'χ', 'δ', 'ε', 'φ', 'γ', 'η', 'ι', 'ϕ', 'κ',
    'λ', 'μ', 'ν', 'ο', 'π', 'θ', 'ρ', 'σ', 'τ', 'υ', 'ϖ', 'ω', 'ξ', 'ψ', 'ζ', '{', '|', '}', '∼',
    ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ',
    ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', ' ', 'ϒ', '′', '≤', '⁄',
    '∞', 'ƒ', '♣', '♦', '♥', '♠', '↔', '←', '↑', '→', '↓', '°', '±', '″', '≥', '×', '∝', '∂', '•',
    '÷', '≠', '≡', '≈', '…', '⏐', '⎯', '↵', 'ℵ', 'ℑ', 'ℜ', '℘', '⊗', '⊕', '∅', '∩', '∪', '⊃', '⊇',
    '⊄', '⊂', '⊆', '∈', '∉', '∠', '∇', '®', '©', '™', '∏', '√', '⋅', '¬', '∧', '∨', '⇔', '⇐', '⇑',
    '⇒', '⇓', '◊', '⟨', '®', '©', '™', '∑', '⎛', '⎜', '⎝', '⎡', '⎢', '⎣', '⎧', '⎨', '⎩', '⎪', '€',
    '⟩', '∫', '⌠', '⎮', '⌡', '⎞', '⎟', '⎠', '⎤', '⎥', '⎦', '⎫', '⎬', '⎭', ' ',
];

pub static WINGDINGS_MAP: [char; 224] = [
    ' ', '✏', '✂', '✁', '👓', '🔔', '📖', '🕯', '☎', '✆', '✉', '📫', '📪', '📬', '📭', '📁', '📂',
    '📄', '📃', '📑', '🗄', '⌛', '⌨', '🖱', '🖲', '🗂', '💿', '💾', '🏳', '🚩', '✈', '☀', '💧', '❄',
    '🕆', '✞', '☪', '✡', '☸', '☯', 'ॐ', '☺', '😐', '☹', '💣', '☠', '🏳', '⚑', '✈', '☀', '💧', '❄',
    '✝', '✟', '✠', '✡', '✴', '✶', '✵', '✹', '✺', '✻', '✼', '✽', '✌', '👌', '👍', '👎', '☜', '☞',
    '☝', '☟', '✋', '☺', '😐', '☹', '💣', '☠', '⚐', '⚑', '☀', '💧', '❄', '✝', '✞', '✟', '✠', '✡',
    '☸', '☯', 'ॐ', '❂', '♈', '♉', '♊', '♋', '₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉',
    '❿', '➀', '➁', '➂', '➃', '➄', '➅', '➆', '➇', '➈', '➉', '➊', '➋', '➌', '➍', '➎', '➏', '➐', '➑',
    '➒', '➓', '·', '♌', '♍', '♎', '♏', '♐', '♑', '♒', '♓', '&', '&', '●', '❍', '■', '□',
    '▢', '▣', '▤', '▥', '▦', '▧', '▨', '▩', '▪', '▫', '▬', '▭', '▮', '▯', '▰', '▱', '▲', '△', '▴',
    '▵', '▶', '▷', '▸', '▹', '►', '▻', '▼', '▽', '▾', '▿', '◀', '◁', '◂', '◃', '◄', '◅', '◆', '◇',
    '◈', '◉', '◊', '○', '◌', '◍', '◎', '●', '◐', '◑', '◒', '◓', '◔', '◕', '◖', '◗', '◘', '◙', '◚',
    '◛', '◜', '◝', '◞', '◟', '◠', '◡', '◢', '◣', '◤', '◥', '◦', '◧', '◨', '◩', '◪', '◫', '◬', '◭',
    '◮', '◯', '✓', '✗', '☑', '☒',
];
