// SPDX-License-Identifier: MIT OR Apache-2.0
//! OpenType Registered Feature Catalog (`142` tags), BCP-47 `<w:lang>` -> OpenType `LangSys` router,
//! WordprocessingML `<w14:ligatures>` / `<w14:numForm>` / `<w14:numSpacing>` / `<w14:stylisticSets>` compiler,
//! and Apple `sbix` embedded PNG color-bitmap glyph strike extractor.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenTypeFeatureSpec {
    pub tag: [u8; 4],
    pub title: &'static str,
    pub default_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bcp47LangSysMap {
    pub bcp47: &'static str,
    pub lang_sys: [u8; 4],
    pub primary_script: [u8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordLigatureSetting {
    None,
    Standard,
    Contextual,
    Historical,
    Discretionary,
    StandardContextual,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordNumFormSetting {
    Default,
    Lining,
    OldStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordNumSpacingSetting {
    Default,
    Proportional,
    Tabular,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordTypographyOptions {
    pub ligatures: WordLigatureSetting,
    pub num_form: WordNumFormSetting,
    pub num_spacing: WordNumSpacingSetting,
    pub stylistic_sets_mask: u32,
    pub use_contextual_alternates: bool,
    pub vertical_writing: bool,
    pub small_caps: bool,
    pub ruby: bool,
}

impl Default for WordTypographyOptions {
    fn default() -> Self {
        Self {
            ligatures: WordLigatureSetting::Standard,
            num_form: WordNumFormSetting::Default,
            num_spacing: WordNumSpacingSetting::Default,
            stylistic_sets_mask: 0,
            use_contextual_alternates: false,
            vertical_writing: false,
            small_caps: false,
            ruby: false,
        }
    }
}

#[rustfmt::skip]
pub const OPENTYPE_FEATURES: [OpenTypeFeatureSpec; 142] = [
    OpenTypeFeatureSpec { tag: *b"aalt", title: "Access All Alternates", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"abvf", title: "Above-base Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"abvm", title: "Above-base Mark Positioning", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"abvs", title: "Above-base Substitutions", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"afrc", title: "Alternative Fractions", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"akhn", title: "Akhand", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"blwf", title: "Below-base Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"blwm", title: "Below-base Mark Positioning", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"blws", title: "Below-base Substitutions", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"calt", title: "Contextual Alternates", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"case", title: "Case-Sensitive Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ccmp", title: "Glyph Composition/Decomposition", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"cfar", title: "Conjunct Form After Ro", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"chws", title: "Contextual Half-width Spacing", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"cjct", title: "Conjunct Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"clig", title: "Contextual Ligatures", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"cpct", title: "Centered CJK Punctuation", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"cpsp", title: "Capital Spacing", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"cswh", title: "Contextual Swash", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"curs", title: "Cursive Positioning", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"c2pc", title: "Petite Capitals From Capitals", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"c2sc", title: "Small Capitals From Capitals", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"dist", title: "Distances", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"dlig", title: "Discretionary Ligatures", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"dnom", title: "Denominators", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"dtls", title: "Dotless Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"expt", title: "Expert Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"falt", title: "Final Glyph on Line Alternates", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"fin2", title: "Terminal Forms #2", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"fin3", title: "Terminal Forms #3", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"fina", title: "Terminal Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"flac", title: "Flattened accent forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"frac", title: "Fractions", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"fwid", title: "Full Widths", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"half", title: "Half Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"haln", title: "Halant Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"halt", title: "Alternate Half Widths", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"hist", title: "Historical Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"hkna", title: "Horizontal Kana Alternates", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"hlig", title: "Historical Ligatures", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"hngl", title: "Hangul", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"hojo", title: "Hojo Kanji Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"hwid", title: "Half Widths", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"init", title: "Initial Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"isol", title: "Isolated Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"ital", title: "Italics", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"jalt", title: "Justification Alternates", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"jp78", title: "JIS78 Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"jp83", title: "JIS83 Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"jp90", title: "JIS90 Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"jp04", title: "JIS2004 Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"kern", title: "Kerning", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"lfbd", title: "Left Bounds", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"liga", title: "Standard Ligatures", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"ljmo", title: "Leading Jamo Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"lnum", title: "Lining Figures", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"locl", title: "Localized Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"ltra", title: "Left-to-right alternates", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ltrm", title: "Left-to-right mirrored forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"mark", title: "Mark Positioning", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"med2", title: "Medial Forms #2", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"medi", title: "Medial Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"mgrk", title: "Mathematical Greek", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"mkmk", title: "Mark to Mark Positioning", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"mset", title: "Mark Positioning via Substitution", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"nalt", title: "Alternate Annotation Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"nlck", title: "NLC Kanji Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"nukt", title: "Nukta Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"numr", title: "Numerators", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"onum", title: "Oldstyle Figures", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"opbd", title: "Optical Bounds", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ordn", title: "Ordinals", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ornm", title: "Ornaments", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"palt", title: "Proportional Alternate Widths", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"pcap", title: "Petite Capitals", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"pkna", title: "Proportional Kana", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"pnum", title: "Proportional Figures", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"pref", title: "Pre-Base Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"pres", title: "Pre-base Substitutions", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"pstf", title: "Post-base Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"psts", title: "Post-base Substitutions", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"pwid", title: "Proportional Widths", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"qwid", title: "Quarter Widths", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"rand", title: "Randomize", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"rclt", title: "Required Contextual Alternates", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"rkrf", title: "Rakar Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"rlig", title: "Required Ligatures", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"rphf", title: "Reph Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"rtbd", title: "Right Bounds", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"rtla", title: "Right-to-left alternates", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"rtlm", title: "Right-to-left mirrored forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"ruby", title: "Ruby Notation Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"rvrn", title: "Required Variation Alternates", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"salt", title: "Stylistic Alternates", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"sinf", title: "Scientific Inferiors", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"size", title: "Optical size", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"smcp", title: "Small Capitals", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"smpl", title: "Simplified Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss01", title: "Stylistic Set 1", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss02", title: "Stylistic Set 2", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss03", title: "Stylistic Set 3", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss04", title: "Stylistic Set 4", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss05", title: "Stylistic Set 5", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss06", title: "Stylistic Set 6", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss07", title: "Stylistic Set 7", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss08", title: "Stylistic Set 8", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss09", title: "Stylistic Set 9", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss10", title: "Stylistic Set 10", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss11", title: "Stylistic Set 11", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss12", title: "Stylistic Set 12", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss13", title: "Stylistic Set 13", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss14", title: "Stylistic Set 14", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss15", title: "Stylistic Set 15", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss16", title: "Stylistic Set 16", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss17", title: "Stylistic Set 17", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss18", title: "Stylistic Set 18", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss19", title: "Stylistic Set 19", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ss20", title: "Stylistic Set 20", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"ssty", title: "Math script style alternates", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"stch", title: "Stretching Glyph Decomposition", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"subs", title: "Subscript", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"sups", title: "Superscript", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"swsh", title: "Swash", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"titl", title: "Titling", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"tjmo", title: "Trailing Jamo Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"tnam", title: "Traditional Name Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"tnum", title: "Tabular Figures", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"trad", title: "Traditional Forms", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"twid", title: "Third Widths", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"unic", title: "Unicase", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"valt", title: "Alternate Vertical Metrics", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"vatu", title: "Vattu Variants", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"vchw", title: "Vertical Contextual Half-width Spacing", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"vert", title: "Vertical Writing", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"vhal", title: "Alternate Vertical Half Metrics", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"vjmo", title: "Vowel Jamo Forms", default_enabled: true, },
    OpenTypeFeatureSpec { tag: *b"vkna", title: "Vertical Kana Alternates", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"vkrn", title: "Vertical Kerning", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"vpal", title: "Proportional Alternate Vertical Metrics", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"vrt2", title: "Vertical Alternates and Rotation", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"vrtr", title: "Vertical Alternates for Rotation", default_enabled: false, },
    OpenTypeFeatureSpec { tag: *b"zero", title: "Slashed Zero", default_enabled: false, },
];

#[rustfmt::skip]
pub const BCP47_TO_OPENTYPE_LANGSYS: [Bcp47LangSysMap; 40] = [
    Bcp47LangSysMap { bcp47: "ko-KR", lang_sys: *b"KOR ", primary_script: *b"hang", },
    Bcp47LangSysMap { bcp47: "ko", lang_sys: *b"KOR ", primary_script: *b"hang", },
    Bcp47LangSysMap { bcp47: "ja-JP", lang_sys: *b"JAN ", primary_script: *b"kana", },
    Bcp47LangSysMap { bcp47: "ja", lang_sys: *b"JAN ", primary_script: *b"kana", },
    Bcp47LangSysMap { bcp47: "zh-CN", lang_sys: *b"ZHS ", primary_script: *b"hani", },
    Bcp47LangSysMap { bcp47: "zh-SG", lang_sys: *b"ZHS ", primary_script: *b"hani", },
    Bcp47LangSysMap { bcp47: "zh-TW", lang_sys: *b"ZHT ", primary_script: *b"hani", },
    Bcp47LangSysMap { bcp47: "zh-HK", lang_sys: *b"ZHH ", primary_script: *b"hani", },
    Bcp47LangSysMap { bcp47: "en-US", lang_sys: *b"ENG ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "en-GB", lang_sys: *b"ENG ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "fr-FR", lang_sys: *b"FRA ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "de-DE", lang_sys: *b"DEU ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "es-ES", lang_sys: *b"ESP ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "it-IT", lang_sys: *b"ITA ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "pt-BR", lang_sys: *b"PTG ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "nl-NL", lang_sys: *b"NLD ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "pl-PL", lang_sys: *b"PLK ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "tr-TR", lang_sys: *b"TRK ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "vi-VN", lang_sys: *b"VIT ", primary_script: *b"latn", },
    Bcp47LangSysMap { bcp47: "ru-RU", lang_sys: *b"RUS ", primary_script: *b"cyrl", },
    Bcp47LangSysMap { bcp47: "uk-UA", lang_sys: *b"UKR ", primary_script: *b"cyrl", },
    Bcp47LangSysMap { bcp47: "el-GR", lang_sys: *b"ELL ", primary_script: *b"grek", },
    Bcp47LangSysMap { bcp47: "ar-SA", lang_sys: *b"ARA ", primary_script: *b"arab", },
    Bcp47LangSysMap { bcp47: "ar-EG", lang_sys: *b"ARA ", primary_script: *b"arab", },
    Bcp47LangSysMap { bcp47: "fa-IR", lang_sys: *b"FAR ", primary_script: *b"arab", },
    Bcp47LangSysMap { bcp47: "ur-PK", lang_sys: *b"URD ", primary_script: *b"arab", },
    Bcp47LangSysMap { bcp47: "he-IL", lang_sys: *b"IWR ", primary_script: *b"hebr", },
    Bcp47LangSysMap { bcp47: "hi-IN", lang_sys: *b"HIN ", primary_script: *b"deva", },
    Bcp47LangSysMap { bcp47: "mr-IN", lang_sys: *b"MAR ", primary_script: *b"deva", },
    Bcp47LangSysMap { bcp47: "ne-NP", lang_sys: *b"NEP ", primary_script: *b"deva", },
    Bcp47LangSysMap { bcp47: "bn-BD", lang_sys: *b"BEN ", primary_script: *b"beng", },
    Bcp47LangSysMap { bcp47: "bn-IN", lang_sys: *b"BEN ", primary_script: *b"beng", },
    Bcp47LangSysMap { bcp47: "ta-IN", lang_sys: *b"TAM ", primary_script: *b"taml", },
    Bcp47LangSysMap { bcp47: "te-IN", lang_sys: *b"TEL ", primary_script: *b"telu", },
    Bcp47LangSysMap { bcp47: "kn-IN", lang_sys: *b"KAN ", primary_script: *b"knda", },
    Bcp47LangSysMap { bcp47: "ml-IN", lang_sys: *b"MAL ", primary_script: *b"mlym", },
    Bcp47LangSysMap { bcp47: "th-TH", lang_sys: *b"THA ", primary_script: *b"thai", },
    Bcp47LangSysMap { bcp47: "lo-LA", lang_sys: *b"LAO ", primary_script: *b"laoo", },
    Bcp47LangSysMap { bcp47: "km-KH", lang_sys: *b"KHM ", primary_script: *b"khmr", },
    Bcp47LangSysMap { bcp47: "my-MM", lang_sys: *b"BRM ", primary_script: *b"mymr", },
];

pub fn lookup_opentype_feature(tag: &[u8; 4]) -> Option<OpenTypeFeatureSpec> {
    OPENTYPE_FEATURES.iter().copied().find(|f| &f.tag == tag)
}

pub fn resolve_bcp47_lang_sys(bcp47: &str) -> ([u8; 4], [u8; 4]) {
    let norm = bcp47.trim();
    for entry in &BCP47_TO_OPENTYPE_LANGSYS {
        if entry.bcp47.eq_ignore_ascii_case(norm) {
            return (entry.lang_sys, entry.primary_script);
        }
    }
    if let Some((prefix, _)) = norm.split_once('-') {
        for entry in &BCP47_TO_OPENTYPE_LANGSYS {
            if entry.bcp47.eq_ignore_ascii_case(prefix) {
                return (entry.lang_sys, entry.primary_script);
            }
        }
    }
    (*b"dflt", *b"DFLT")
}

pub fn compile_word_feature_pipeline(
    script: &[u8; 4],
    opts: &WordTypographyOptions,
) -> Vec<[u8; 4]> {
    let mut tags = vec![*b"rvrn", *b"locl", *b"ccmp"];
    match script {
        b"arab" => {
            tags.extend_from_slice(&[
                *b"isol", *b"init", *b"medi", *b"fina", *b"rlig", *b"calt", *b"curs", *b"mark",
                *b"mkmk",
            ]);
        }
        b"hang" => {
            tags.extend_from_slice(&[*b"ljmo", *b"vjmo", *b"tjmo"]);
        }
        b"deva" | b"beng" | b"taml" | b"telu" | b"knda" | b"mlym" => {
            tags.extend_from_slice(&[
                *b"nukt", *b"akhn", *b"rphf", *b"rkrf", *b"pref", *b"blwf", *b"half", *b"pstf",
                *b"vatu", *b"cjct", *b"pres", *b"abvs", *b"blws", *b"psts", *b"haln", *b"dist",
                *b"abvm", *b"blwm",
            ]);
        }
        _ => {}
    }

    match opts.ligatures {
        WordLigatureSetting::None => {}
        WordLigatureSetting::Standard => tags.push(*b"liga"),
        WordLigatureSetting::Contextual => tags.push(*b"clig"),
        WordLigatureSetting::Historical => tags.push(*b"hlig"),
        WordLigatureSetting::Discretionary => tags.push(*b"dlig"),
        WordLigatureSetting::StandardContextual => {
            tags.push(*b"liga");
            tags.push(*b"clig");
        }
        WordLigatureSetting::All => {
            tags.extend_from_slice(&[*b"liga", *b"clig", *b"dlig", *b"hlig"]);
        }
    }

    if opts.use_contextual_alternates && !tags.contains(b"calt") {
        tags.push(*b"calt");
    }
    match opts.num_form {
        WordNumFormSetting::Default => {}
        WordNumFormSetting::Lining => tags.push(*b"lnum"),
        WordNumFormSetting::OldStyle => tags.push(*b"onum"),
    }
    match opts.num_spacing {
        WordNumSpacingSetting::Default => {}
        WordNumSpacingSetting::Proportional => tags.push(*b"pnum"),
        WordNumSpacingSetting::Tabular => tags.push(*b"tnum"),
    }
    if opts.small_caps {
        tags.push(*b"smcp");
    }
    if opts.ruby {
        tags.push(*b"ruby");
    }
    for idx in 1..=20u32 {
        if (opts.stylistic_sets_mask & (1u32 << (idx - 1))) != 0 {
            let d1 = b'0' + ((idx / 10) as u8);
            let d0 = b'0' + ((idx % 10) as u8);
            tags.push([b's', b's', d1, d0]);
        }
    }
    if opts.vertical_writing {
        tags.push(*b"vert");
        tags.push(*b"vrt2");
        tags.push(*b"vkrn");
    } else {
        tags.push(*b"kern");
    }
    if !tags.contains(b"mark") {
        tags.push(*b"mark");
    }
    if !tags.contains(b"mkmk") {
        tags.push(*b"mkmk");
    }
    tags
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbixGlyphBitmap<'a> {
    pub ppem: u16,
    pub ppi: u16,
    pub origin_offset_x: i16,
    pub origin_offset_y: i16,
    pub graphic_type: [u8; 4],
    pub payload: &'a [u8],
}

pub fn extract_sbix_glyph_bitmap<'a>(
    sbix_data: &'a [u8],
    num_glyphs: u16,
    glyph_id: u16,
    target_ppem: u16,
) -> Option<SbixGlyphBitmap<'a>> {
    if sbix_data.len() < 8 || glyph_id >= num_glyphs {
        return None;
    }
    let num_strikes =
        u32::from_be_bytes([sbix_data[4], sbix_data[5], sbix_data[6], sbix_data[7]]) as usize;
    if sbix_data.len() < 8 + num_strikes * 4 {
        return None;
    }
    let mut chosen_strike_off: Option<usize> = None;
    let mut best_ppem_diff = u32::MAX;
    for s in 0..num_strikes {
        let off_pos = 8 + s * 4;
        let s_off = u32::from_be_bytes([
            sbix_data[off_pos],
            sbix_data[off_pos + 1],
            sbix_data[off_pos + 2],
            sbix_data[off_pos + 3],
        ]) as usize;
        if s_off + 4 > sbix_data.len() {
            continue;
        }
        let ppem = u16::from_be_bytes([sbix_data[s_off], sbix_data[s_off + 1]]);
        let diff = (ppem as i32 - target_ppem as i32).unsigned_abs();
        if diff < best_ppem_diff {
            best_ppem_diff = diff;
            chosen_strike_off = Some(s_off);
        }
    }
    let s_off = chosen_strike_off?;
    let offsets_count = (num_glyphs as usize) + 1;
    if s_off + 4 + offsets_count * 4 > sbix_data.len() {
        return None;
    }
    let ppem = u16::from_be_bytes([sbix_data[s_off], sbix_data[s_off + 1]]);
    let ppi = u16::from_be_bytes([sbix_data[s_off + 2], sbix_data[s_off + 3]]);
    let g_pos0 = s_off + 4 + (glyph_id as usize) * 4;
    let g_pos1 = g_pos0 + 4;
    let rel0 = u32::from_be_bytes([
        sbix_data[g_pos0],
        sbix_data[g_pos0 + 1],
        sbix_data[g_pos0 + 2],
        sbix_data[g_pos0 + 3],
    ]) as usize;
    let rel1 = u32::from_be_bytes([
        sbix_data[g_pos1],
        sbix_data[g_pos1 + 1],
        sbix_data[g_pos1 + 2],
        sbix_data[g_pos1 + 3],
    ]) as usize;
    if rel1 <= rel0 + 8 || s_off + rel1 > sbix_data.len() {
        return None;
    }
    let rec = &sbix_data[s_off + rel0..s_off + rel1];
    let origin_offset_x = i16::from_be_bytes([rec[0], rec[1]]);
    let origin_offset_y = i16::from_be_bytes([rec[2], rec[3]]);
    let graphic_type = [rec[4], rec[5], rec[6], rec[7]];
    Some(SbixGlyphBitmap {
        ppem,
        ppi,
        origin_offset_x,
        origin_offset_y,
        graphic_type,
        payload: &rec[8..],
    })
}
