// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NumberFormatKind {
    Decimal,
    UpperRoman,
    LowerRoman,
    UpperLetter,
    LowerLetter,
    Ordinal,
    CardinalText,
    OrdinalText,
    Hex,
    Chicago,
    IdeographDigital,
    JapaneseCounting,
    Aiueo,
    Iroha,
    DecimalFullWidth,
    DecimalHalfWidth,
    JapaneseLegal,
    JapaneseDigitalTenThousand,
    DecimalEnclosedCircle,
    Ganada,
    Chosung,
    KoreanDigital,
    KoreanCounting,
    KoreanLegal,
    KoreanDigital2,
    TaiwaneseCounting,
    ChineseCounting,
    ChineseCountingThousand,
    ChineseLegalSimplified,
    IdeographTraditional,
    IdeographZodiac,
    Bullet,
    None,
    DecimalZero,
    ArabicAlpha,
    ArabicAbjad,
    Hebrew1,
    Hebrew2,
    HindiVowels,
    HindiConsonants,
    ThaiLetters,
    RussianLower,
    RussianUpper,
}

impl NumberFormatKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "decimal" => Some(Self::Decimal),
            "upperRoman" => Some(Self::UpperRoman),
            "lowerRoman" => Some(Self::LowerRoman),
            "upperLetter" => Some(Self::UpperLetter),
            "lowerLetter" => Some(Self::LowerLetter),
            "ordinal" => Some(Self::Ordinal),
            "cardinalText" => Some(Self::CardinalText),
            "ordinalText" => Some(Self::OrdinalText),
            "hex" => Some(Self::Hex),
            "chicago" => Some(Self::Chicago),
            "ideographDigital" => Some(Self::IdeographDigital),
            "japaneseCounting" => Some(Self::JapaneseCounting),
            "aiueo" => Some(Self::Aiueo),
            "iroha" => Some(Self::Iroha),
            "decimalFullWidth" => Some(Self::DecimalFullWidth),
            "decimalHalfWidth" => Some(Self::DecimalHalfWidth),
            "japaneseLegal" => Some(Self::JapaneseLegal),
            "japaneseDigitalTenThousand" => Some(Self::JapaneseDigitalTenThousand),
            "decimalEnclosedCircle" => Some(Self::DecimalEnclosedCircle),
            "ganada" => Some(Self::Ganada),
            "chosung" => Some(Self::Chosung),
            "koreanDigital" => Some(Self::KoreanDigital),
            "koreanCounting" => Some(Self::KoreanCounting),
            "koreanLegal" => Some(Self::KoreanLegal),
            "koreanDigital2" => Some(Self::KoreanDigital2),
            "taiwaneseCounting" => Some(Self::TaiwaneseCounting),
            "chineseCounting" => Some(Self::ChineseCounting),
            "chineseCountingThousand" => Some(Self::ChineseCountingThousand),
            "chineseLegalSimplified" => Some(Self::ChineseLegalSimplified),
            "ideographTraditional" => Some(Self::IdeographTraditional),
            "ideographZodiac" => Some(Self::IdeographZodiac),
            "bullet" => Some(Self::Bullet),
            "none" => Some(Self::None),
            "decimalZero" => Some(Self::DecimalZero),
            "arabicAlpha" => Some(Self::ArabicAlpha),
            "arabicAbjad" => Some(Self::ArabicAbjad),
            "hebrew1" => Some(Self::Hebrew1),
            "hebrew2" => Some(Self::Hebrew2),
            "hindiVowels" => Some(Self::HindiVowels),
            "hindiConsonants" => Some(Self::HindiConsonants),
            "thaiLetters" => Some(Self::ThaiLetters),
            "russianLower" => Some(Self::RussianLower),
            "russianUpper" => Some(Self::RussianUpper),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Decimal => "decimal",
            Self::UpperRoman => "upperRoman",
            Self::LowerRoman => "lowerRoman",
            Self::UpperLetter => "upperLetter",
            Self::LowerLetter => "lowerLetter",
            Self::Ordinal => "ordinal",
            Self::CardinalText => "cardinalText",
            Self::OrdinalText => "ordinalText",
            Self::Hex => "hex",
            Self::Chicago => "chicago",
            Self::IdeographDigital => "ideographDigital",
            Self::JapaneseCounting => "japaneseCounting",
            Self::Aiueo => "aiueo",
            Self::Iroha => "iroha",
            Self::DecimalFullWidth => "decimalFullWidth",
            Self::DecimalHalfWidth => "decimalHalfWidth",
            Self::JapaneseLegal => "japaneseLegal",
            Self::JapaneseDigitalTenThousand => "japaneseDigitalTenThousand",
            Self::DecimalEnclosedCircle => "decimalEnclosedCircle",
            Self::Ganada => "ganada",
            Self::Chosung => "chosung",
            Self::KoreanDigital => "koreanDigital",
            Self::KoreanCounting => "koreanCounting",
            Self::KoreanLegal => "koreanLegal",
            Self::KoreanDigital2 => "koreanDigital2",
            Self::TaiwaneseCounting => "taiwaneseCounting",
            Self::ChineseCounting => "chineseCounting",
            Self::ChineseCountingThousand => "chineseCountingThousand",
            Self::ChineseLegalSimplified => "chineseLegalSimplified",
            Self::IdeographTraditional => "ideographTraditional",
            Self::IdeographZodiac => "ideographZodiac",
            Self::Bullet => "bullet",
            Self::None => "none",
            Self::DecimalZero => "decimalZero",
            Self::ArabicAlpha => "arabicAlpha",
            Self::ArabicAbjad => "arabicAbjad",
            Self::Hebrew1 => "hebrew1",
            Self::Hebrew2 => "hebrew2",
            Self::HindiVowels => "hindiVowels",
            Self::HindiConsonants => "hindiConsonants",
            Self::ThaiLetters => "thaiLetters",
            Self::RussianLower => "russianLower",
            Self::RussianUpper => "russianUpper",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_number_format_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match NumberFormatKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            NumberFormatKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized number_format_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LevelSuffixKind {
    Tab,
    Space,
    Nothing,
}

impl LevelSuffixKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "tab" => Some(Self::Tab),
            "space" => Some(Self::Space),
            "nothing" => Some(Self::Nothing),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Tab => "tab",
            Self::Space => "space",
            Self::Nothing => "nothing",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_level_suffix_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match LevelSuffixKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            LevelSuffixKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized level_suffix_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MultiLevelKind {
    SingleLevel,
    Multilevel,
    HybridMultilevel,
}

impl MultiLevelKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "singleLevel" => Some(Self::SingleLevel),
            "multilevel" => Some(Self::Multilevel),
            "hybridMultilevel" => Some(Self::HybridMultilevel),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::SingleLevel => "singleLevel",
            Self::Multilevel => "multilevel",
            Self::HybridMultilevel => "hybridMultilevel",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_multi_level_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match MultiLevelKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            MultiLevelKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized multi_level_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FieldCharKind {
    Begin,
    Separate,
    End,
}

impl FieldCharKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "begin" => Some(Self::Begin),
            "separate" => Some(Self::Separate),
            "end" => Some(Self::End),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Begin => "begin",
            Self::Separate => "separate",
            Self::End => "end",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_field_char_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match FieldCharKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            FieldCharKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized field_char_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SdtLockMode {
    Locked,
    SdtLocked,
    ContentLocked,
    Unlocked,
}

impl SdtLockMode {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "locked" => Some(Self::Locked),
            "sdtLocked" => Some(Self::SdtLocked),
            "contentLocked" => Some(Self::ContentLocked),
            "unlocked" => Some(Self::Unlocked),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Locked => "locked",
            Self::SdtLocked => "sdtLocked",
            Self::ContentLocked => "contentLocked",
            Self::Unlocked => "unlocked",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_sdt_lock_mode_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match SdtLockMode::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            SdtLockMode::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized sdt_lock_mode enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeaderFooterSlot {
    Default,
    First,
    Even,
}

impl HeaderFooterSlot {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "default" => Some(Self::Default),
            "first" => Some(Self::First),
            "even" => Some(Self::Even),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::First => "first",
            Self::Even => "even",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_header_footer_slot_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match HeaderFooterSlot::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            HeaderFooterSlot::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized header_footer_slot enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotePlacementKind {
    PageBottom,
    BeneathText,
    SectEnd,
    DocEnd,
}

impl NotePlacementKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "pageBottom" => Some(Self::PageBottom),
            "beneathText" => Some(Self::BeneathText),
            "sectEnd" => Some(Self::SectEnd),
            "docEnd" => Some(Self::DocEnd),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::PageBottom => "pageBottom",
            Self::BeneathText => "beneathText",
            Self::SectEnd => "sectEnd",
            Self::DocEnd => "docEnd",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_note_placement_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match NotePlacementKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            NotePlacementKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized note_placement_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoteSpecialKind {
    Normal,
    Separator,
    ContinuationSeparator,
    ContinuationNotice,
}

impl NoteSpecialKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "normal" => Some(Self::Normal),
            "separator" => Some(Self::Separator),
            "continuationSeparator" => Some(Self::ContinuationSeparator),
            "continuationNotice" => Some(Self::ContinuationNotice),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Separator => "separator",
            Self::ContinuationSeparator => "continuationSeparator",
            Self::ContinuationNotice => "continuationNotice",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_note_special_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match NoteSpecialKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            NoteSpecialKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized note_special_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RubyAlignMode {
    Center,
    DistributeLetter,
    DistributeSpace,
    Left,
    Right,
    RightVertical,
}

impl RubyAlignMode {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "center" => Some(Self::Center),
            "distributeLetter" => Some(Self::DistributeLetter),
            "distributeSpace" => Some(Self::DistributeSpace),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "rightVertical" => Some(Self::RightVertical),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::DistributeLetter => "distributeLetter",
            Self::DistributeSpace => "distributeSpace",
            Self::Left => "left",
            Self::Right => "right",
            Self::RightVertical => "rightVertical",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_ruby_align_mode_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match RubyAlignMode::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            RubyAlignMode::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized ruby_align_mode enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DropCapMode {
    None,
    Drop,
    Margin,
}

impl DropCapMode {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "drop" => Some(Self::Drop),
            "margin" => Some(Self::Margin),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Drop => "drop",
            Self::Margin => "margin",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_drop_cap_mode_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match DropCapMode::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            DropCapMode::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized drop_cap_mode enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WrapTextSide {
    BothSides,
    Left,
    Right,
    Largest,
}

impl WrapTextSide {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "bothSides" => Some(Self::BothSides),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "largest" => Some(Self::Largest),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::BothSides => "bothSides",
            Self::Left => "left",
            Self::Right => "right",
            Self::Largest => "largest",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_wrap_text_side_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match WrapTextSide::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            WrapTextSide::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized wrap_text_side enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AnchorRelFromH {
    Margin,
    Page,
    Column,
    Character,
    LeftMargin,
    RightMargin,
    InsideMargin,
    OutsideMargin,
}

impl AnchorRelFromH {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "margin" => Some(Self::Margin),
            "page" => Some(Self::Page),
            "column" => Some(Self::Column),
            "character" => Some(Self::Character),
            "leftMargin" => Some(Self::LeftMargin),
            "rightMargin" => Some(Self::RightMargin),
            "insideMargin" => Some(Self::InsideMargin),
            "outsideMargin" => Some(Self::OutsideMargin),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Margin => "margin",
            Self::Page => "page",
            Self::Column => "column",
            Self::Character => "character",
            Self::LeftMargin => "leftMargin",
            Self::RightMargin => "rightMargin",
            Self::InsideMargin => "insideMargin",
            Self::OutsideMargin => "outsideMargin",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_anchor_rel_from_h_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match AnchorRelFromH::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            AnchorRelFromH::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized anchor_rel_from_h enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AnchorRelFromV {
    Margin,
    Page,
    Paragraph,
    Line,
    TopMargin,
    BottomMargin,
    InsideMargin,
    OutsideMargin,
}

impl AnchorRelFromV {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "margin" => Some(Self::Margin),
            "page" => Some(Self::Page),
            "paragraph" => Some(Self::Paragraph),
            "line" => Some(Self::Line),
            "topMargin" => Some(Self::TopMargin),
            "bottomMargin" => Some(Self::BottomMargin),
            "insideMargin" => Some(Self::InsideMargin),
            "outsideMargin" => Some(Self::OutsideMargin),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Margin => "margin",
            Self::Page => "page",
            Self::Paragraph => "paragraph",
            Self::Line => "line",
            Self::TopMargin => "topMargin",
            Self::BottomMargin => "bottomMargin",
            Self::InsideMargin => "insideMargin",
            Self::OutsideMargin => "outsideMargin",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_anchor_rel_from_v_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match AnchorRelFromV::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            AnchorRelFromV::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized anchor_rel_from_v enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DrawingDashPreset {
    Solid,
    Dot,
    Dash,
    LgDash,
    DashDot,
    LgDashDot,
    LgDashDotDot,
    SysDash,
    SysDot,
    SysDashDot,
    SysDashDotDot,
}

impl DrawingDashPreset {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "solid" => Some(Self::Solid),
            "dot" => Some(Self::Dot),
            "dash" => Some(Self::Dash),
            "lgDash" => Some(Self::LgDash),
            "dashDot" => Some(Self::DashDot),
            "lgDashDot" => Some(Self::LgDashDot),
            "lgDashDotDot" => Some(Self::LgDashDotDot),
            "sysDash" => Some(Self::SysDash),
            "sysDot" => Some(Self::SysDot),
            "sysDashDot" => Some(Self::SysDashDot),
            "sysDashDotDot" => Some(Self::SysDashDotDot),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dot => "dot",
            Self::Dash => "dash",
            Self::LgDash => "lgDash",
            Self::DashDot => "dashDot",
            Self::LgDashDot => "lgDashDot",
            Self::LgDashDotDot => "lgDashDotDot",
            Self::SysDash => "sysDash",
            Self::SysDot => "sysDot",
            Self::SysDashDot => "sysDashDot",
            Self::SysDashDotDot => "sysDashDotDot",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_drawing_dash_preset_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match DrawingDashPreset::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            DrawingDashPreset::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized drawing_dash_preset enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DrawingArrowKind {
    None,
    Triangle,
    Stealth,
    Diamond,
    Oval,
    Arrow,
}

impl DrawingArrowKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "triangle" => Some(Self::Triangle),
            "stealth" => Some(Self::Stealth),
            "diamond" => Some(Self::Diamond),
            "oval" => Some(Self::Oval),
            "arrow" => Some(Self::Arrow),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Triangle => "triangle",
            Self::Stealth => "stealth",
            Self::Diamond => "diamond",
            Self::Oval => "oval",
            Self::Arrow => "arrow",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_drawing_arrow_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match DrawingArrowKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            DrawingArrowKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized drawing_arrow_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChartGroupingKind {
    PercentStacked,
    Clustered,
    Standard,
    Stacked,
}

impl ChartGroupingKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "percentStacked" => Some(Self::PercentStacked),
            "clustered" => Some(Self::Clustered),
            "standard" => Some(Self::Standard),
            "stacked" => Some(Self::Stacked),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::PercentStacked => "percentStacked",
            Self::Clustered => "clustered",
            Self::Standard => "standard",
            Self::Stacked => "stacked",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_chart_grouping_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match ChartGroupingKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            ChartGroupingKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized chart_grouping_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChartBarDirection {
    Bar,
    Col,
}

impl ChartBarDirection {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "bar" => Some(Self::Bar),
            "col" => Some(Self::Col),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Col => "col",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_chart_bar_direction_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match ChartBarDirection::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            ChartBarDirection::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized chart_bar_direction enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChartLegendSide {
    B,
    Tr,
    L,
    R,
    T,
}

impl ChartLegendSide {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "b" => Some(Self::B),
            "tr" => Some(Self::Tr),
            "l" => Some(Self::L),
            "r" => Some(Self::R),
            "t" => Some(Self::T),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::B => "b",
            Self::Tr => "tr",
            Self::L => "l",
            Self::R => "r",
            Self::T => "t",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_chart_legend_side_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match ChartLegendSide::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            ChartLegendSide::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized chart_legend_side enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MathJustification {
    Left,
    Right,
    Center,
    CenterGroup,
}

impl MathJustification {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "center" => Some(Self::Center),
            "centerGroup" => Some(Self::CenterGroup),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Center => "center",
            Self::CenterGroup => "centerGroup",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_math_justification_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match MathJustification::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            MathJustification::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized math_justification enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MathFractionKind {
    Bar,
    Skw,
    Lin,
    NoBar,
}

impl MathFractionKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "bar" => Some(Self::Bar),
            "skw" => Some(Self::Skw),
            "lin" => Some(Self::Lin),
            "noBar" => Some(Self::NoBar),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Skw => "skw",
            Self::Lin => "lin",
            Self::NoBar => "noBar",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_math_fraction_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match MathFractionKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            MathFractionKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized math_fraction_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MathStyleKind {
    P,
    B,
    I,
    Bi,
}

impl MathStyleKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "p" => Some(Self::P),
            "b" => Some(Self::B),
            "i" => Some(Self::I),
            "bi" => Some(Self::Bi),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::P => "p",
            Self::B => "b",
            Self::I => "i",
            Self::Bi => "bi",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_math_style_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match MathStyleKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            MathStyleKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized math_style_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MathScriptKind {
    Roman,
    Script,
    Fraktur,
    DoubleStruck,
    SansSerif,
    Monospace,
}

impl MathScriptKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "roman" => Some(Self::Roman),
            "script" => Some(Self::Script),
            "fraktur" => Some(Self::Fraktur),
            "double-struck" => Some(Self::DoubleStruck),
            "sans-serif" => Some(Self::SansSerif),
            "monospace" => Some(Self::Monospace),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Roman => "roman",
            Self::Script => "script",
            Self::Fraktur => "fraktur",
            Self::DoubleStruck => "double-struck",
            Self::SansSerif => "sans-serif",
            Self::Monospace => "monospace",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_math_script_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match MathScriptKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            MathScriptKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized math_script_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DocProtectEditMode {
    None,
    ReadOnly,
    Comments,
    TrackedChanges,
    Forms,
}

impl DocProtectEditMode {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "readOnly" => Some(Self::ReadOnly),
            "comments" => Some(Self::Comments),
            "trackedChanges" => Some(Self::TrackedChanges),
            "forms" => Some(Self::Forms),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ReadOnly => "readOnly",
            Self::Comments => "comments",
            Self::TrackedChanges => "trackedChanges",
            Self::Forms => "forms",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_doc_protect_edit_mode_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match DocProtectEditMode::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            DocProtectEditMode::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized doc_protect_edit_mode enumeration token"),
    }
}
