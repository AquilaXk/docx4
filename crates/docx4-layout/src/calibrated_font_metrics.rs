// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalibratedFamilyMetrics {
    pub canonical_family: &'static str,
    pub upem: u16,
    pub ascent_permille: i32,
    pub descent_permille: i32,
    pub line_gap_permille: i32,
    pub avg_latin_permille: i32,
    pub cjk_fullwidth_permille: i32,
    pub is_monospace: bool,
}

pub const CALIBRATED_OFFICE_FAMILIES: &[CalibratedFamilyMetrics] = &[
    CalibratedFamilyMetrics {
        canonical_family: "Calibri",
        upem: 2048,
        ascent_permille: 952,
        descent_permille: 269,
        line_gap_permille: 0,
        avg_latin_permille: 507,
        cjk_fullwidth_permille: 1000,
        is_monospace: false,
    },
    CalibratedFamilyMetrics {
        canonical_family: "Aptos",
        upem: 2048,
        ascent_permille: 966,
        descent_permille: 254,
        line_gap_permille: 0,
        avg_latin_permille: 521,
        cjk_fullwidth_permille: 1000,
        is_monospace: false,
    },
    CalibratedFamilyMetrics {
        canonical_family: "Cambria",
        upem: 2048,
        ascent_permille: 950,
        descent_permille: 222,
        line_gap_permille: 0,
        avg_latin_permille: 538,
        cjk_fullwidth_permille: 1000,
        is_monospace: false,
    },
    CalibratedFamilyMetrics {
        canonical_family: "Times New Roman",
        upem: 2048,
        ascent_permille: 891,
        descent_permille: 216,
        line_gap_permille: 47,
        avg_latin_permille: 492,
        cjk_fullwidth_permille: 1000,
        is_monospace: false,
    },
    CalibratedFamilyMetrics {
        canonical_family: "Arial",
        upem: 2048,
        ascent_permille: 905,
        descent_permille: 212,
        line_gap_permille: 33,
        avg_latin_permille: 528,
        cjk_fullwidth_permille: 1000,
        is_monospace: false,
    },
    CalibratedFamilyMetrics {
        canonical_family: "Courier New",
        upem: 2048,
        ascent_permille: 833,
        descent_permille: 300,
        line_gap_permille: 0,
        avg_latin_permille: 600,
        cjk_fullwidth_permille: 1000,
        is_monospace: true,
    },
    CalibratedFamilyMetrics {
        canonical_family: "Malgun Gothic",
        upem: 1000,
        ascent_permille: 952,
        descent_permille: 270,
        line_gap_permille: 105,
        avg_latin_permille: 515,
        cjk_fullwidth_permille: 1000,
        is_monospace: false,
    },
    CalibratedFamilyMetrics {
        canonical_family: "MS Mincho",
        upem: 1000,
        ascent_permille: 859,
        descent_permille: 141,
        line_gap_permille: 0,
        avg_latin_permille: 500,
        cjk_fullwidth_permille: 1000,
        is_monospace: false,
    },
];

pub(crate) fn lookup_calibrated_family(family: &str) -> CalibratedFamilyMetrics {
    let lower = family.trim().to_ascii_lowercase();
    let target = if lower.contains("aptos") {
        "Aptos"
    } else if lower.contains("cambria") || lower.contains("caladea") {
        "Cambria"
    } else if lower.contains("times") || lower.contains("tinos") || lower.contains("serif") {
        "Times New Roman"
    } else if lower.contains("arial") || lower.contains("arimo") || lower.contains("helvetica") {
        "Arial"
    } else if lower.contains("courier")
        || lower.contains("cousine")
        || lower.contains("consolas")
        || lower.contains("mono")
    {
        "Courier New"
    } else if lower.contains("malgun")
        || lower.contains("nanum")
        || lower.contains("gulim")
        || lower.contains("batang")
    {
        "Malgun Gothic"
    } else if lower.contains("mincho") || lower.contains("simsun") || lower.contains("mingliu") {
        "MS Mincho"
    } else {
        "Calibri"
    };
    CALIBRATED_OFFICE_FAMILIES
        .iter()
        .copied()
        .find(|m| m.canonical_family == target)
        .unwrap_or(CALIBRATED_OFFICE_FAMILIES[0])
}

pub(crate) fn calibrated_char_advance_twip(
    family: &str,
    ch: char,
    size_hps: i32,
    bold: bool,
) -> i32 {
    let m = lookup_calibrated_family(family);
    let size_twip = size_hps.max(2) * 10;
    let permille = if m.is_monospace && (ch as u32) < 0x1100 {
        m.avg_latin_permille
    } else if (ch as u32) >= 0x1100 && (ch as u32) <= 0xFFEF {
        m.cjk_fullwidth_permille
    } else {
        match ch {
            ' ' | '\u{00A0}' => 255,
            'i' | 'l' | '!' | '.' | ',' | ':' | ';' | '\'' | '|' => 260,
            'f' | 'j' | 'r' | 't' | '(' | ')' | '[' | ']' => 335,
            'm' | 'w' | 'M' | 'W' | '@' | '%' => 810,
            c if c.is_ascii_uppercase() => (m.avg_latin_permille * 122) / 100,
            _ => m.avg_latin_permille,
        }
    };
    let base = (size_twip * permille + 500) / 1000;
    if bold && !m.is_monospace {
        base + (size_twip * 22 + 500) / 1000
    } else {
        base
    }
}

pub(crate) fn calibrated_kern_delta_twip(
    family: &str,
    left: char,
    right: char,
    size_hps: i32,
) -> i32 {
    let m = lookup_calibrated_family(family);
    if m.is_monospace {
        return 0;
    }
    let kern_pm = match (left, right) {
        ('A', 'V') | ('V', 'A') | ('A', 'W') | ('W', 'A') => -70,
        ('T', 'o') | ('T', 'a') | ('T', 'e') | ('Y', 'o') => -65,
        ('L', 'T') | ('L', 'V') | ('P', '.') | ('F', '.') => -55,
        _ => 0,
    };
    (size_hps.max(2) * 10 * kern_pm) / 1000
}

pub(crate) fn calibrated_line_metrics_twip(family: &str, size_hps: i32) -> (i32, i32, i32) {
    let m = lookup_calibrated_family(family);
    let sz = size_hps.max(2) * 10;
    let asc = (sz * m.ascent_permille + 500) / 1000;
    let desc = (sz * m.descent_permille + 500) / 1000;
    let gap = (sz * m.line_gap_permille + 500) / 1000;
    (asc, desc, asc + desc + gap)
}
