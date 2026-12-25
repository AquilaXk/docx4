// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListCounterFormat {
    Decimal,
    DecimalZero,
    UpperRoman,
    LowerRoman,
    UpperLetter,
    LowerLetter,
    Ordinal,
    CardinalText,
    OrdinalText,
    Hex,
    Chicago,
    DecimalFullWidth,
    DecimalEnclosedCircle,
    KoreanGanada,
    KoreanChosung,
    KoreanDigital,
    KoreanCounting,
    KoreanLegal,
    JapaneseCounting,
    JapaneseAiueo,
    JapaneseIroha,
    ChineseCounting,
    ChineseLegalSimplified,
    IdeographZodiac,
    ArabicAlpha,
    RussianLower,
    RussianUpper,
    Bullet,
    NoneEmpty,
}

impl ListCounterFormat {
    pub fn from_ooxml(raw: &str) -> Self {
        match raw.trim() {
            "decimalZero" => Self::DecimalZero,
            "upperRoman" => Self::UpperRoman,
            "lowerRoman" => Self::LowerRoman,
            "upperLetter" => Self::UpperLetter,
            "lowerLetter" => Self::LowerLetter,
            "ordinal" => Self::Ordinal,
            "cardinalText" => Self::CardinalText,
            "ordinalText" => Self::OrdinalText,
            "hex" => Self::Hex,
            "chicago" => Self::Chicago,
            "decimalFullWidth" => Self::DecimalFullWidth,
            "decimalEnclosedCircle" => Self::DecimalEnclosedCircle,
            "ganada" => Self::KoreanGanada,
            "chosung" => Self::KoreanChosung,
            "koreanDigital" | "koreanDigital2" => Self::KoreanDigital,
            "koreanCounting" | "koreanLegal" => Self::KoreanCounting,
            "japaneseCounting" | "japaneseLegal" | "ideographDigital" => Self::JapaneseCounting,
            "aiueo" => Self::JapaneseAiueo,
            "iroha" => Self::JapaneseIroha,
            "chineseCounting" | "chineseCountingThousand" | "taiwaneseCounting" => {
                Self::ChineseCounting
            }
            "chineseLegalSimplified" => Self::ChineseLegalSimplified,
            "ideographZodiac" => Self::IdeographZodiac,
            "arabicAlpha" | "arabicAbjad" => Self::ArabicAlpha,
            "russianLower" => Self::RussianLower,
            "russianUpper" => Self::RussianUpper,
            "bullet" => Self::Bullet,
            "none" => Self::NoneEmpty,
            _ => Self::Decimal,
        }
    }
}

pub fn format_list_counter(fmt: ListCounterFormat, value: i32) -> String {
    if fmt == ListCounterFormat::NoneEmpty {
        return String::new();
    }
    if fmt == ListCounterFormat::Bullet {
        return "\u{2022}".to_string();
    }
    let n = value.max(1) as usize;
    match fmt {
        ListCounterFormat::Decimal => n.to_string(),
        ListCounterFormat::DecimalZero => {
            if n < 10 {
                format!("0{}", n)
            } else {
                n.to_string()
            }
        }
        ListCounterFormat::UpperRoman => to_roman(n, true),
        ListCounterFormat::LowerRoman => to_roman(n, false),
        ListCounterFormat::UpperLetter => to_alpha_repeat(n, b'A'),
        ListCounterFormat::LowerLetter => to_alpha_repeat(n, b'a'),
        ListCounterFormat::Ordinal => {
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
        ListCounterFormat::CardinalText => to_english_cardinal(n),
        ListCounterFormat::OrdinalText => to_english_ordinal(n),
        ListCounterFormat::Hex => format!("{:X}", n),
        ListCounterFormat::Chicago => {
            const SYMS: [char; 4] = ['*', '\u{2020}', '\u{2021}', '\u{00A7}'];
            let sym = SYMS[(n - 1) % 4];
            let rep = ((n - 1) / 4) + 1;
            std::iter::repeat_n(sym, rep).collect()
        }
        ListCounterFormat::DecimalFullWidth => n
            .to_string()
            .chars()
            .map(|c| char::from_u32(0xFF10 + (c as u32 - '0' as u32)).unwrap_or(c))
            .collect(),
        ListCounterFormat::DecimalEnclosedCircle => {
            if (1..=20).contains(&n) {
                char::from_u32(0x245F + (n as u32))
                    .unwrap_or('1')
                    .to_string()
            } else {
                n.to_string()
            }
        }
        ListCounterFormat::KoreanGanada => {
            const GANADA: [char; 14] = [
                '가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하',
            ];
            GANADA[(n - 1) % GANADA.len()].to_string()
        }
        ListCounterFormat::KoreanChosung => {
            const CHO: [char; 14] = [
                'ㄱ', 'ㄴ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
            ];
            CHO[(n - 1) % CHO.len()].to_string()
        }
        ListCounterFormat::KoreanDigital => {
            const DIG: [char; 10] = ['영', '일', '이', '삼', '사', '오', '육', '칠', '팔', '구'];
            n.to_string()
                .chars()
                .map(|c| DIG[(c as usize) - ('0' as usize)])
                .collect()
        }
        ListCounterFormat::KoreanCounting | ListCounterFormat::KoreanLegal => {
            to_korean_positional(n)
        }
        ListCounterFormat::JapaneseCounting | ListCounterFormat::ChineseCounting => {
            to_cjk_positional(
                n,
                &['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'],
                &['十', '百', '千', '万'],
            )
        }
        ListCounterFormat::ChineseLegalSimplified => to_cjk_positional(
            n,
            &['零', '壹', '贰', '叁', '肆', '伍', '陆', '柒', '捌', '玖'],
            &['拾', '佰', '仟', '万'],
        ),
        ListCounterFormat::JapaneseAiueo => {
            const AIU: [char; 46] = [
                'あ', 'い', 'う', 'え', 'お', 'か', 'き', 'く', 'け', 'こ', 'さ', 'し', 'す', 'せ',
                'そ', 'た', 'ち', 'つ', 'て', 'と', 'な', 'に', 'ぬ', 'ね', 'の', 'は', 'ひ', 'ふ',
                'へ', 'ほ', 'ま', 'み', 'む', 'め', 'も', 'や', 'ゆ', 'よ', 'ら', 'り', 'る', 'れ',
                'ろ', 'わ', 'を', 'ん',
            ];
            AIU[(n - 1) % AIU.len()].to_string()
        }
        ListCounterFormat::JapaneseIroha => {
            const IRO: [char; 47] = [
                'い', 'ろ', 'は', 'に', 'ほ', 'へ', 'と', 'ち', 'り', 'ぬ', 'る', 'を', 'わ', 'か',
                'よ', 'た', 'れ', 'そ', 'つ', 'ね', 'な', 'ら', 'む', 'う', 'ゐ', 'の', 'お', 'く',
                'や', 'ま', 'け', 'ふ', 'こ', 'え', 'て', 'あ', 'さ', 'き', 'ゆ', 'め', 'み', 'し',
                'ゑ', 'ひ', 'も', 'せ', 'す',
            ];
            IRO[(n - 1) % IRO.len()].to_string()
        }
        ListCounterFormat::IdeographZodiac => {
            const ZOD: [char; 12] = [
                '子', '丑', '寅', '卯', '辰', '巳', '午', '未', '申', '酉', '戌', '亥',
            ];
            ZOD[(n - 1) % ZOD.len()].to_string()
        }
        ListCounterFormat::ArabicAlpha => {
            const AR: [char; 28] = [
                'أ', 'ب', 'ت', 'ث', 'ج', 'ح', 'خ', 'د', 'ذ', 'ر', 'ز', 'س', 'ش', 'ص', 'ض', 'ط',
                'ظ', 'ع', 'غ', 'ف', 'ق', 'ك', 'ل', 'م', 'ن', 'ه', 'و', 'ي',
            ];
            AR[(n - 1) % AR.len()].to_string()
        }
        ListCounterFormat::RussianLower => {
            const RU: [char; 32] = [
                'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'к', 'л', 'м', 'н', 'о', 'п', 'р',
                'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я', 'ё',
            ];
            RU[(n - 1) % RU.len()].to_string()
        }
        ListCounterFormat::RussianUpper => {
            const RU: [char; 32] = [
                'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З', 'И', 'К', 'Л', 'М', 'Н', 'О', 'П', 'Р',
                'С', 'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ', 'Ы', 'Ь', 'Э', 'Ю', 'Я', 'Ё',
            ];
            RU[(n - 1) % RU.len()].to_string()
        }
        ListCounterFormat::Bullet | ListCounterFormat::NoneEmpty => String::new(),
    }
}

pub fn expand_multilevel_pattern(
    lvl_text: &str,
    counters_0_to_8: &[i32; 9],
    formats_0_to_8: &[ListCounterFormat; 9],
    current_ilvl: usize,
    is_legal_all_decimal: bool,
) -> String {
    let chars: Vec<char> = lvl_text.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '%' && i + 1 < chars.len() && ('1'..='9').contains(&chars[i + 1]) {
            let slot = (chars[i + 1] as usize) - ('1' as usize);
            let fmt = if is_legal_all_decimal && slot < current_ilvl {
                ListCounterFormat::Decimal
            } else {
                formats_0_to_8[slot]
            };
            out.push_str(&format_list_counter(fmt, counters_0_to_8[slot]));
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn to_roman(mut n: usize, upper: bool) -> String {
    const TABLE: [(usize, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut s = String::new();
    n = n.min(3999);
    for &(val, sym) in &TABLE {
        while n >= val {
            s.push_str(sym);
            n -= val;
        }
    }
    if upper {
        s
    } else {
        s.to_ascii_lowercase()
    }
}

fn to_alpha_repeat(n: usize, base: u8) -> String {
    let idx = (n - 1) % 26;
    let rep = ((n - 1) / 26) + 1;
    let ch = (base + (idx as u8)) as char;
    std::iter::repeat_n(ch, rep).collect()
}

fn to_english_cardinal(n: usize) -> String {
    const ONES: [&str; 20] = [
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
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    if n < 20 {
        return ONES[n].to_string();
    }
    if n < 100 {
        let t = n / 10;
        let r = n % 10;
        return if r == 0 {
            TENS[t].to_string()
        } else {
            format!("{}-{}", TENS[t], ONES[r])
        };
    }
    if n < 1000 {
        let h = n / 100;
        let r = n % 100;
        return if r == 0 {
            format!("{} hundred", ONES[h])
        } else {
            format!("{} hundred {}", ONES[h], to_english_cardinal(r))
        };
    }
    n.to_string()
}

fn to_english_ordinal(n: usize) -> String {
    let card = to_english_cardinal(n);
    if let Some(stem) = card.strip_suffix("one") {
        format!("{}first", stem)
    } else if let Some(stem) = card.strip_suffix("two") {
        format!("{}second", stem)
    } else if let Some(stem) = card.strip_suffix("three") {
        format!("{}third", stem)
    } else if let Some(stem) = card.strip_suffix("five") {
        format!("{}fifth", stem)
    } else if let Some(stem) = card.strip_suffix("eight") {
        format!("{}eighth", stem)
    } else if let Some(stem) = card.strip_suffix("nine") {
        format!("{}ninth", stem)
    } else if let Some(stem) = card.strip_suffix("twelve") {
        format!("{}twelfth", stem)
    } else if let Some(stem) = card.strip_suffix('y') {
        format!("{}ieth", stem)
    } else {
        format!("{}th", card)
    }
}

fn to_korean_positional(n: usize) -> String {
    const DIG: [char; 10] = ['영', '일', '이', '삼', '사', '오', '육', '칠', '팔', '구'];
    if n >= 10_000 {
        return n.to_string();
    }
    let units = [(1000, '천'), (100, '백'), (10, '십')];
    let mut rem = n;
    let mut s = String::new();
    for &(u, uch) in &units {
        let d = rem / u;
        rem %= u;
        if d > 0 {
            if d > 1 {
                s.push(DIG[d]);
            }
            s.push(uch);
        }
    }
    if rem > 0 || s.is_empty() {
        s.push(DIG[rem]);
    }
    s
}

fn to_cjk_positional(n: usize, digs: &[char; 10], units: &[char; 4]) -> String {
    if n >= 10_000 {
        return n.to_string();
    }
    let pairs = [(1000, units[2]), (100, units[1]), (10, units[0])];
    let mut rem = n;
    let mut s = String::new();
    for &(u, uch) in &pairs {
        let d = rem / u;
        rem %= u;
        if d > 0 {
            if !(u == 10 && d == 1 && s.is_empty()) {
                s.push(digs[d]);
            }
            s.push(uch);
        }
    }
    if rem > 0 || s.is_empty() {
        s.push(digs[rem]);
    }
    s
}
