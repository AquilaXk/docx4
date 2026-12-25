// SPDX-License-Identifier: MIT OR Apache-2.0
//! Complete ECMA-376 Part 1 §17.18.59 `ST_NumberFormat` counter formatting algorithms.

/// ECMA-376 Part 1 §17.18.59 numbering format identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NumFmt {
    Decimal,
    DecimalZero,
    UpperRoman,
    LowerRoman,
    UpperLetter,
    LowerLetter,
    Ordinal,
    OrdinalText,
    CardinalText,
    Bullet,
    KoreanGanada,
    KoreanChosung,
    KoreanDigital,
    KoreanDigital2,
    KoreanCounting,
    KoreanLegal,
    IdeographTraditional,
    ChineseCounting,
    ChineseLegalSimplified,
    TaiwaneseCounting,
    IdeographEnclosedCircle,
    Aiueo,
    Iroha,
    JapaneseCounting,
    JapaneseDigitalTenThousand,
    Hebrew1,
    Hebrew2,
    ArabicAlpha,
    ArabicAbjad,
    LowerGreek,
    UpperGreek,
    RussianLower,
    RussianUpper,
    Chicago,
    DecimalEnclosedCircle,
    DecimalEnclosedFullstop,
    DecimalEnclosedParen,
    None,
}

impl NumFmt {
    /// Parses an OOXML `w:numFmt/@w:val` string into a `NumFmt`.
    pub fn parse(val: &str) -> Self {
        Self::parse_latin_or_cjk(val)
            .or_else(|| Self::parse_scripts_or_enclosed(val))
            .unwrap_or(Self::Decimal)
    }

    fn parse_latin_or_cjk(val: &str) -> Option<Self> {
        Some(match val {
            "decimal" => Self::Decimal,
            "decimalZero" => Self::DecimalZero,
            "upperRoman" => Self::UpperRoman,
            "lowerRoman" => Self::LowerRoman,
            "upperLetter" => Self::UpperLetter,
            "lowerLetter" => Self::LowerLetter,
            "ordinal" => Self::Ordinal,
            "ordinalText" => Self::OrdinalText,
            "cardinalText" => Self::CardinalText,
            "bullet" => Self::Bullet,
            "ganada" => Self::KoreanGanada,
            "chosung" => Self::KoreanChosung,
            "koreanDigital" => Self::KoreanDigital,
            "koreanDigital2" => Self::KoreanDigital2,
            "koreanCounting" => Self::KoreanCounting,
            "koreanLegal" => Self::KoreanLegal,
            "ideographTraditional" => Self::IdeographTraditional,
            "chineseCounting" | "chineseCountingThousand" => Self::ChineseCounting,
            "chineseLegalSimplified" => Self::ChineseLegalSimplified,
            "taiwaneseCounting" | "taiwaneseCountingThousand" => Self::TaiwaneseCounting,
            "ideographEnclosedCircle" => Self::IdeographEnclosedCircle,
            _ => return None,
        })
    }

    fn parse_scripts_or_enclosed(val: &str) -> Option<Self> {
        Some(match val {
            "aiueo" | "aiueoFullWidth" => Self::Aiueo,
            "iroha" | "irohaFullWidth" => Self::Iroha,
            "japaneseCounting" => Self::JapaneseCounting,
            "japaneseDigitalTenThousand" => Self::JapaneseDigitalTenThousand,
            "hebrew1" => Self::Hebrew1,
            "hebrew2" => Self::Hebrew2,
            "arabicAlpha" => Self::ArabicAlpha,
            "arabicAbjad" => Self::ArabicAbjad,
            "lowerGreek" => Self::LowerGreek,
            "upperGreek" => Self::UpperGreek,
            "russianLower" => Self::RussianLower,
            "russianUpper" => Self::RussianUpper,
            "chicago" => Self::Chicago,
            "decimalEnclosedCircle" | "decimalEnclosedCircleChinese" => Self::DecimalEnclosedCircle,
            "decimalEnclosedFullstop" => Self::DecimalEnclosedFullstop,
            "decimalEnclosedParen" => Self::DecimalEnclosedParen,
            "none" => Self::None,
            _ => return None,
        })
    }

    /// Returns the canonical ECMA-376 `w:numFmt/@w:val` token for XML serialization.
    pub const fn as_ooxml_str(self) -> &'static str {
        match self {
            Self::Decimal => "decimal",
            Self::DecimalZero => "decimalZero",
            Self::UpperRoman => "upperRoman",
            Self::LowerRoman => "lowerRoman",
            Self::UpperLetter => "upperLetter",
            Self::LowerLetter => "lowerLetter",
            Self::Ordinal => "ordinal",
            Self::OrdinalText => "ordinalText",
            Self::CardinalText => "cardinalText",
            Self::Bullet => "bullet",
            Self::KoreanGanada => "ganada",
            Self::KoreanChosung => "chosung",
            Self::KoreanDigital => "koreanDigital",
            Self::KoreanDigital2 => "koreanDigital2",
            Self::KoreanCounting => "koreanCounting",
            Self::KoreanLegal => "koreanLegal",
            Self::IdeographTraditional => "ideographTraditional",
            Self::ChineseCounting => "chineseCounting",
            Self::ChineseLegalSimplified => "chineseLegalSimplified",
            Self::TaiwaneseCounting => "taiwaneseCounting",
            Self::IdeographEnclosedCircle => "ideographEnclosedCircle",
            Self::Aiueo => "aiueo",
            Self::Iroha => "iroha",
            Self::JapaneseCounting => "japaneseCounting",
            Self::JapaneseDigitalTenThousand => "japaneseDigitalTenThousand",
            Self::Hebrew1 => "hebrew1",
            Self::Hebrew2 => "hebrew2",
            Self::ArabicAlpha => "arabicAlpha",
            Self::ArabicAbjad => "arabicAbjad",
            Self::LowerGreek => "lowerGreek",
            Self::UpperGreek => "upperGreek",
            Self::RussianLower => "russianLower",
            Self::RussianUpper => "russianUpper",
            Self::Chicago => "chicago",
            Self::DecimalEnclosedCircle => "decimalEnclosedCircle",
            Self::DecimalEnclosedFullstop => "decimalEnclosedFullstop",
            Self::DecimalEnclosedParen => "decimalEnclosedParen",
            Self::None => "none",
        }
    }

    /// Returns `true` when this format represents a bulleted or non-numeric marker.
    #[inline]
    pub const fn is_non_numeric(self) -> bool {
        matches!(self, Self::Bullet | Self::None)
    }
}

/// Formats an integer counter value using the specified ECMA-376 numbering format.
pub fn format_number_value(val: i32, fmt: NumFmt) -> String {
    let n = val.max(0) as u32;
    match fmt {
        NumFmt::Decimal => val.to_string(),
        NumFmt::DecimalZero => format_decimal_zero(val),
        NumFmt::UpperRoman => to_roman(n, true),
        NumFmt::LowerRoman => to_roman(n, false),
        NumFmt::UpperLetter => to_repeated_alpha(n, true),
        NumFmt::LowerLetter => to_repeated_alpha(n, false),
        NumFmt::Ordinal => format_english_ordinal(n),
        NumFmt::OrdinalText => format_english_ordinal_text(n),
        NumFmt::CardinalText => format_english_cardinal_text(n),
        NumFmt::Bullet => "•".to_string(),
        NumFmt::None => String::new(),
        other => format_non_latin_value(n, other),
    }
}

fn format_non_latin_value(n: u32, fmt: NumFmt) -> String {
    match fmt {
        NumFmt::KoreanGanada => format_cyclic_table(n, &GANADA_CHARS),
        NumFmt::KoreanChosung => format_cyclic_table(n, &CHOSUNG_CHARS),
        NumFmt::KoreanDigital => format_positional_digits(n, &KO_HANGUL_DIGITS),
        NumFmt::KoreanDigital2 => format_positional_digits(n, &CJK_LOWER_DIGITS),
        NumFmt::KoreanCounting => format_korean_counting(n, false),
        NumFmt::KoreanLegal => format_korean_counting(n, true),
        NumFmt::IdeographTraditional => format_cyclic_table(n, &HEAVENLY_STEMS),
        NumFmt::ChineseCounting => format_cjk_myriad(n, &CHINESE_COUNTING_PROFILE),
        NumFmt::ChineseLegalSimplified => format_cjk_myriad(n, &CHINESE_LEGAL_SIMPLIFIED_PROFILE),
        NumFmt::TaiwaneseCounting => format_cjk_myriad(n, &TAIWANESE_COUNTING_PROFILE),
        NumFmt::IdeographEnclosedCircle => format_ideograph_enclosed_circle(n),
        NumFmt::Aiueo => format_cyclic_table(n, &AIUEO_CHARS),
        NumFmt::Iroha => format_cyclic_table(n, &IROHA_CHARS),
        NumFmt::JapaneseCounting => format_cjk_myriad(n, &JAPANESE_COUNTING_PROFILE),
        NumFmt::JapaneseDigitalTenThousand => format_japanese_digital_ten_thousand(n),
        NumFmt::Hebrew1 => format_hebrew_gematria(n),
        NumFmt::Hebrew2 => format_cyclic_table(n, &HEBREW_ALPHABET),
        NumFmt::ArabicAlpha => format_cyclic_table(n, &ARABIC_ALPHA_CHARS),
        NumFmt::ArabicAbjad => format_arabic_abjad(n),
        NumFmt::LowerGreek => format_repeated_table(n, &GREEK_LOWER_CHARS),
        NumFmt::UpperGreek => format_repeated_table(n, &GREEK_UPPER_CHARS),
        NumFmt::RussianLower => format_repeated_table(n, &RUSSIAN_LOWER_CHARS),
        NumFmt::RussianUpper => format_repeated_table(n, &RUSSIAN_UPPER_CHARS),
        NumFmt::Chicago => format_chicago(n),
        NumFmt::DecimalEnclosedCircle => format_enclosed_circle(n),
        NumFmt::DecimalEnclosedFullstop => format_enclosed_fullstop(n),
        NumFmt::DecimalEnclosedParen => format_enclosed_paren(n),
        _ => n.to_string(),
    }
}

fn format_decimal_zero(val: i32) -> String {
    if (0..10).contains(&val) {
        format!("0{}", val)
    } else {
        val.to_string()
    }
}

fn format_cyclic_table(n: u32, table: &[char]) -> String {
    if n == 0 || table.is_empty() {
        return "0".to_string();
    }
    let idx = ((n - 1) as usize) % table.len();
    table[idx].to_string()
}

fn format_repeated_table(n: u32, table: &[char]) -> String {
    if n == 0 || table.is_empty() {
        return "0".to_string();
    }
    let len = table.len() as u32;
    let idx = ((n - 1) % len) as usize;
    let repeat = (((n - 1) / len) + 1) as usize;
    std::iter::repeat_n(table[idx], repeat).collect()
}

fn format_positional_digits(n: u32, digits: &[&str; 10]) -> String {
    if n < 10 {
        return digits[n as usize].to_string();
    }
    let mut rev_idx = Vec::with_capacity(10);
    let mut cur = n;
    while cur > 0 {
        rev_idx.push((cur % 10) as usize);
        cur /= 10;
    }
    let mut out = String::new();
    for idx in rev_idx.into_iter().rev() {
        out.push_str(digits[idx]);
    }
    out
}

fn to_roman(mut n: u32, upper: bool) -> String {
    if n == 0 || n > 3999 {
        return n.to_string();
    }
    const TABLE: [(u32, &str, &str); 13] = [
        (1000, "M", "m"),
        (900, "CM", "cm"),
        (500, "D", "d"),
        (400, "CD", "cd"),
        (100, "C", "c"),
        (90, "XC", "xc"),
        (50, "L", "l"),
        (40, "XL", "xl"),
        (10, "X", "x"),
        (9, "IX", "ix"),
        (5, "V", "v"),
        (4, "IV", "iv"),
        (1, "I", "i"),
    ];
    let mut s = String::new();
    for &(val, up, lo) in &TABLE {
        while n >= val {
            s.push_str(if upper { up } else { lo });
            n -= val;
        }
    }
    s
}

/// ECMA-376 `upperLetter`/`lowerLetter` repeats single letter (`A..Z`, `AA..ZZ`, `AAA...` per ECMA-376 §17.9.17).
fn to_repeated_alpha(n: u32, upper: bool) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let idx0 = (n - 1) % 26;
    let repeat = ((n - 1) / 26) + 1;
    let base = if upper { b'A' } else { b'a' };
    let ch = (base + (idx0 as u8)) as char;
    std::iter::repeat_n(ch, repeat as usize).collect()
}

fn format_english_ordinal(n: u32) -> String {
    let rem100 = n % 100;
    let suf = if (11..=13).contains(&rem100) {
        "th"
    } else {
        match n % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{}{}", n, suf)
}

fn format_english_cardinal_text(n: u32) -> String {
    if n == 0 {
        return "zero".to_string();
    }
    let mut parts = Vec::new();
    let scales = [
        (1_000_000_000u32, "billion"),
        (1_000_000, "million"),
        (1_000, "thousand"),
    ];
    let mut rem = n;
    for (div, label) in scales {
        if rem >= div {
            let chunk = rem / div;
            parts.push(format!("{} {}", english_under_thousand(chunk), label));
            rem %= div;
        }
    }
    if rem > 0 {
        parts.push(english_under_thousand(rem));
    }
    parts.join(" ")
}

fn english_under_thousand(n: u32) -> String {
    let mut out = String::new();
    let hundreds = n / 100;
    let rem = n % 100;
    if hundreds > 0 {
        out.push_str(EN_ONES[hundreds as usize]);
        out.push_str(" hundred");
        if rem > 0 {
            out.push(' ');
        }
    }
    if rem >= 20 {
        out.push_str(EN_TENS[(rem / 10) as usize]);
        if !rem.is_multiple_of(10) {
            out.push('-');
            out.push_str(EN_ONES[(rem % 10) as usize]);
        }
    } else if rem > 0 {
        out.push_str(EN_ONES[rem as usize]);
    }
    out
}

fn format_english_ordinal_text(n: u32) -> String {
    let cardinal = format_english_cardinal_text(n);
    if let Some((prefix, last)) = split_last_word_sep(&cardinal) {
        let ord_last = english_word_to_ordinal(last);
        format!("{}{}", prefix, ord_last)
    } else {
        english_word_to_ordinal(&cardinal)
    }
}

fn split_last_word_sep(s: &str) -> Option<(&str, &str)> {
    let idx = s.rfind([' ', '-'])?;
    Some((&s[..=idx], &s[idx + 1..]))
}

fn english_word_to_ordinal(word: &str) -> String {
    match word {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        _ if word.ends_with('y') => format!("{}ieth", &word[..word.len() - 1]),
        _ => format!("{}th", word),
    }
}

fn format_korean_counting(n: u32, keep_unit_one: bool) -> String {
    if n == 0 {
        return "영".to_string();
    }
    let groups = [
        (n / 100_000_000, "억"),
        ((n / 10_000) % 10_000, "만"),
        (n % 10_000, ""),
    ];
    let mut out = String::new();
    for (val, unit) in groups {
        if val == 0 {
            continue;
        }
        if val == 1 && !unit.is_empty() && !keep_unit_one && out.is_empty() {
            out.push_str(unit);
        } else {
            out.push_str(&korean_group_under_10000(val, keep_unit_one));
            out.push_str(unit);
        }
    }
    out
}

fn korean_group_under_10000(val: u32, keep_unit_one: bool) -> String {
    const PLACES: [(u32, &str); 4] = [(1000, "천"), (100, "백"), (10, "십"), (1, "")];
    let mut out = String::new();
    let mut rem = val;
    for (div, unit) in PLACES {
        let d = rem / div;
        rem %= div;
        if d == 0 {
            continue;
        }
        if d > 1 || unit.is_empty() || keep_unit_one {
            out.push_str(KO_HANGUL_DIGITS[d as usize]);
        }
        out.push_str(unit);
    }
    out
}

struct CjkMyriadProfile {
    digits: [&'static str; 10],
    small_units: [&'static str; 4],
    myriad_units: [&'static str; 3],
    omit_leading_one_ten: bool,
    emit_inner_zero: bool,
}

fn format_cjk_myriad(n: u32, profile: &CjkMyriadProfile) -> String {
    if n == 0 {
        return profile.digits[0].to_string();
    }
    let chunks = [n / 100_000_000, (n / 10_000) % 10_000, n % 10_000];
    let mut out = String::new();
    let mut prev_nonzero = false;
    let mut need_zero = false;

    for (idx, &chunk) in chunks.iter().enumerate() {
        if chunk == 0 {
            if prev_nonzero {
                need_zero = true;
            }
            continue;
        }
        if prev_nonzero && (need_zero || chunk < 1000) && profile.emit_inner_zero {
            out.push_str(profile.digits[0]);
        }
        let is_leading_group = !prev_nonzero;
        out.push_str(&format_cjk_chunk(chunk, profile, is_leading_group));
        out.push_str(profile.myriad_units[idx]);
        prev_nonzero = true;
        need_zero = false;
    }
    out
}

fn format_cjk_chunk(chunk: u32, profile: &CjkMyriadProfile, is_leading_group: bool) -> String {
    let divs = [1000u32, 100, 10, 1];
    let mut out = String::new();
    let mut saw_nonzero = false;
    let mut pending_zero = false;

    for (pos, &div) in divs.iter().enumerate() {
        let d = (chunk / div) % 10;
        if d == 0 {
            if saw_nonzero {
                pending_zero = true;
            }
            continue;
        }
        if pending_zero && profile.emit_inner_zero {
            out.push_str(profile.digits[0]);
        }
        pending_zero = false;
        saw_nonzero = true;

        let omit_one =
            profile.omit_leading_one_ten && pos == 2 && d == 1 && chunk < 20 && is_leading_group;
        if !omit_one {
            out.push_str(profile.digits[d as usize]);
        }
        out.push_str(profile.small_units[pos]);
    }
    out
}

fn format_japanese_digital_ten_thousand(n: u32) -> String {
    if n == 0 {
        return "〇".to_string();
    }
    let chunks = [
        (n / 100_000_000, "億"),
        ((n / 10_000) % 10_000, "万"),
        (n % 10_000, ""),
    ];
    let mut out = String::new();
    for (chunk, unit) in chunks {
        if chunk == 0 {
            continue;
        }
        let mut s = format_positional_digits(chunk, &CJK_LOWER_DIGITS);
        if !out.is_empty() {
            let pad = 4usize.saturating_sub(s.chars().count());
            for _ in 0..pad {
                out.push('〇');
            }
        }
        out.push_str(&s);
        s.clear();
        out.push_str(unit);
    }
    out
}

fn format_hebrew_gematria(n: u32) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let mut out = String::new();
    let thousands = n / 1000;
    let rem = n % 1000;
    if thousands > 0 {
        out.push_str(&format_hebrew_under_1000(thousands));
        out.push('׳');
        if rem == 0 {
            return out;
        }
    }
    out.push_str(&format_hebrew_under_1000(rem));
    out
}

fn format_hebrew_under_1000(mut n: u32) -> String {
    const HUNDREDS: [(u32, char); 4] = [(400, 'ת'), (300, 'ש'), (200, 'ר'), (100, 'ק')];
    const TENS: [char; 9] = ['י', 'כ', 'ל', 'מ', 'נ', 'ס', 'ע', 'פ', 'צ'];
    const ONES: [char; 9] = ['א', 'ב', 'ג', 'ד', 'ה', 'ו', 'ז', 'ח', 'ט'];

    let mut out = String::new();
    for (val, ch) in HUNDREDS {
        while n >= val {
            out.push(ch);
            n -= val;
        }
    }
    if n == 15 {
        out.push_str("טו");
    } else if n == 16 {
        out.push_str("טז");
    } else {
        if n >= 10 {
            out.push(TENS[((n / 10) - 1) as usize]);
            n %= 10;
        }
        if n > 0 {
            out.push(ONES[(n - 1) as usize]);
        }
    }
    out
}

fn format_arabic_abjad(n: u32) -> String {
    if n == 0 {
        return "0".to_string();
    }
    if n <= ARABIC_ABJAD_ORDER.len() as u32 {
        return ARABIC_ABJAD_ORDER[(n - 1) as usize].to_string();
    }
    const ABJAD_VALUES: [(u32, char); 28] = [
        (1000, 'غ'),
        (900, 'ظ'),
        (800, 'ض'),
        (700, 'ذ'),
        (600, 'خ'),
        (500, 'ث'),
        (400, 'ت'),
        (300, 'ش'),
        (200, 'ر'),
        (100, 'ق'),
        (90, 'ص'),
        (80, 'ف'),
        (70, 'ع'),
        (60, 'س'),
        (50, 'ن'),
        (40, 'م'),
        (30, 'ل'),
        (20, 'ك'),
        (10, 'ي'),
        (9, 'ط'),
        (8, 'ح'),
        (7, 'ز'),
        (6, 'و'),
        (5, 'ه'),
        (4, 'د'),
        (3, 'ج'),
        (2, 'ب'),
        (1, 'أ'),
    ];
    let mut rem = n;
    let mut out = String::new();
    for (val, ch) in ABJAD_VALUES {
        while rem >= val {
            out.push(ch);
            rem -= val;
        }
    }
    out
}

fn format_chicago(n: u32) -> String {
    const SYMS: [char; 4] = ['*', '†', '‡', '§'];
    format_repeated_table(n, &SYMS)
}

fn format_enclosed_circle(n: u32) -> String {
    let cp = match n {
        0 => Some(0x24EA),
        1..=20 => Some(0x2460 + (n - 1)),
        21..=35 => Some(0x3251 + (n - 21)),
        36..=50 => Some(0x32B1 + (n - 36)),
        _ => None,
    };
    cp.and_then(char::from_u32)
        .map(|c| c.to_string())
        .unwrap_or_else(|| format!("({})", n))
}

fn format_enclosed_fullstop(n: u32) -> String {
    if (1..=20).contains(&n) {
        char::from_u32(0x2488 + (n - 1))
            .map(|c| c.to_string())
            .unwrap_or_else(|| format!("{}.", n))
    } else {
        format!("{}.", n)
    }
}

fn format_enclosed_paren(n: u32) -> String {
    if (1..=20).contains(&n) {
        char::from_u32(0x2474 + (n - 1))
            .map(|c| c.to_string())
            .unwrap_or_else(|| format!("({})", n))
    } else {
        format!("({})", n)
    }
}

fn format_ideograph_enclosed_circle(n: u32) -> String {
    if (1..=10).contains(&n) {
        char::from_u32(0x3280 + (n - 1))
            .map(|c| c.to_string())
            .unwrap_or_else(|| format!("({})", n))
    } else {
        format!("({})", format_cjk_myriad(n, &CHINESE_COUNTING_PROFILE))
    }
}

const EN_ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];

const EN_TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

const GANADA_CHARS: [char; 14] = [
    '가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하',
];

const CHOSUNG_CHARS: [char; 14] = [
    'ㄱ', 'ㄴ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];

const KO_HANGUL_DIGITS: [&str; 10] = ["영", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];

const CJK_LOWER_DIGITS: [&str; 10] = ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"];

const HEAVENLY_STEMS: [char; 10] = ['甲', '乙', '丙', '丁', '戊', '己', '庚', '辛', '壬', '癸'];

const AIUEO_CHARS: [char; 46] = [
    'ア', 'イ', 'ウ', 'エ', 'オ', 'カ', 'キ', 'ク', 'ケ', 'コ', 'サ', 'シ', 'ス', 'セ', 'ソ', 'タ',
    'チ', 'ツ', 'テ', 'ト', 'ナ', 'ニ', 'ヌ', 'ネ', 'ノ', 'ハ', 'ヒ', 'フ', 'ヘ', 'ホ', 'マ', 'ミ',
    'ム', 'メ', 'モ', 'ヤ', 'ユ', 'ヨ', 'ラ', 'リ', 'ル', 'レ', 'ロ', 'ワ', 'ヲ', 'ン',
];

const IROHA_CHARS: [char; 47] = [
    'イ', 'ロ', 'ハ', 'ニ', 'ホ', 'ヘ', 'ト', 'チ', 'リ', 'ヌ', 'ル', 'ヲ', 'ワ', 'カ', 'ヨ', 'タ',
    'レ', 'ソ', 'ツ', 'ネ', 'ナ', 'ラ', 'ム', 'ウ', 'ヰ', 'ノ', 'オ', 'ク', 'ヤ', 'マ', 'ケ', 'フ',
    'コ', 'エ', 'テ', 'ア', 'サ', 'キ', 'ユ', 'メ', 'ミ', 'シ', 'ヱ', 'ヒ', 'モ', 'セ', 'ス',
];

const HEBREW_ALPHABET: [char; 22] = [
    'א', 'ב', 'ג', 'ד', 'ה', 'ו', 'ז', 'ח', 'ט', 'י', 'כ', 'ל', 'מ', 'נ', 'ס', 'ע', 'פ', 'צ', 'ק',
    'ר', 'ש', 'ת',
];

const ARABIC_ALPHA_CHARS: [char; 28] = [
    'أ', 'ب', 'ت', 'ث', 'ج', 'ح', 'خ', 'د', 'ذ', 'ر', 'ز', 'س', 'ش', 'ص', 'ض', 'ط', 'ظ', 'ع', 'غ',
    'ف', 'ق', 'ك', 'ل', 'م', 'ن', 'ه', 'و', 'ي',
];

const ARABIC_ABJAD_ORDER: [char; 28] = [
    'أ', 'ب', 'ج', 'د', 'ه', 'و', 'ز', 'ح', 'ط', 'ي', 'ك', 'ل', 'م', 'ن', 'س', 'ع', 'ف', 'ص', 'ق',
    'ر', 'ش', 'ت', 'ث', 'خ', 'ذ', 'ض', 'ظ', 'غ',
];

const GREEK_LOWER_CHARS: [char; 24] = [
    'α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ', 'ν', 'ξ', 'ο', 'π', 'ρ', 'σ', 'τ',
    'υ', 'φ', 'χ', 'ψ', 'ω',
];

const GREEK_UPPER_CHARS: [char; 24] = [
    'Α', 'Β', 'Γ', 'Δ', 'Ε', 'Ζ', 'Η', 'Θ', 'Ι', 'Κ', 'Λ', 'Μ', 'Ν', 'Ξ', 'Ο', 'Π', 'Ρ', 'Σ', 'Τ',
    'Υ', 'Φ', 'Χ', 'Ψ', 'Ω',
];

const RUSSIAN_LOWER_CHARS: [char; 32] = [
    'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п', 'р', 'с', 'т',
    'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я',
];

const RUSSIAN_UPPER_CHARS: [char; 32] = [
    'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З', 'И', 'Й', 'К', 'Л', 'М', 'Н', 'О', 'П', 'Р', 'С', 'Т',
    'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ', 'Ы', 'Ь', 'Э', 'Ю', 'Я',
];

const CHINESE_COUNTING_PROFILE: CjkMyriadProfile = CjkMyriadProfile {
    digits: ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"],
    small_units: ["千", "百", "十", ""],
    myriad_units: ["亿", "万", ""],
    omit_leading_one_ten: true,
    emit_inner_zero: true,
};

const CHINESE_LEGAL_SIMPLIFIED_PROFILE: CjkMyriadProfile = CjkMyriadProfile {
    digits: ["零", "壹", "贰", "叁", "肆", "伍", "陆", "柒", "捌", "玖"],
    small_units: ["仟", "佰", "拾", ""],
    myriad_units: ["亿", "万", ""],
    omit_leading_one_ten: false,
    emit_inner_zero: true,
};

const TAIWANESE_COUNTING_PROFILE: CjkMyriadProfile = CjkMyriadProfile {
    digits: ["零", "一", "二", "三", "四", "五", "六", "七", "八", "九"],
    small_units: ["千", "百", "十", ""],
    myriad_units: ["億", "萬", ""],
    omit_leading_one_ten: true,
    emit_inner_zero: true,
};

const JAPANESE_COUNTING_PROFILE: CjkMyriadProfile = CjkMyriadProfile {
    digits: ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"],
    small_units: ["千", "百", "十", ""],
    myriad_units: ["億", "万", ""],
    omit_leading_one_ten: true,
    emit_inner_zero: false,
};
