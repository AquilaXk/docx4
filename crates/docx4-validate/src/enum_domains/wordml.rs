// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ParagraphAlign {
    Left,
    Start,
    Center,
    Right,
    End,
    Both,
    Distribute,
    NumTab,
    HighKashida,
    MediumKashida,
    LowKashida,
    ThaiDistribute,
}

impl ParagraphAlign {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "left" => Some(Self::Left),
            "start" => Some(Self::Start),
            "center" => Some(Self::Center),
            "right" => Some(Self::Right),
            "end" => Some(Self::End),
            "both" => Some(Self::Both),
            "distribute" => Some(Self::Distribute),
            "numTab" => Some(Self::NumTab),
            "highKashida" => Some(Self::HighKashida),
            "mediumKashida" => Some(Self::MediumKashida),
            "lowKashida" => Some(Self::LowKashida),
            "thaiDistribute" => Some(Self::ThaiDistribute),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Left => "start",
            Self::Start => "start",
            Self::Center => "center",
            Self::Right => "end",
            Self::End => "end",
            Self::Both => "both",
            Self::Distribute => "distribute",
            Self::NumTab => "numTab",
            Self::HighKashida => "highKashida",
            Self::MediumKashida => "mediumKashida",
            Self::LowKashida => "lowKashida",
            Self::ThaiDistribute => "thaiDistribute",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        matches!(raw.trim(), "left" | "right")
    }
}

pub(crate) fn validate_paragraph_align_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match ParagraphAlign::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            ParagraphAlign::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized paragraph_align enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BorderLineStyle {
    None,
    Nil,
    Single,
    Thick,
    Double,
    Dotted,
    Dashed,
    DotDash,
    DotDotDash,
    Triple,
    ThinThickSmallGap,
    ThickThinSmallGap,
    ThinThickThinSmallGap,
    ThinThickMediumGap,
    ThickThinMediumGap,
    ThinThickThinMediumGap,
    ThinThickLargeGap,
    ThickThinLargeGap,
    ThinThickThinLargeGap,
    Wave,
    DoubleWave,
    DashSmallGap,
    DashDotStroked,
    ThreeDEmboss,
    ThreeDEngrave,
    Outset,
    Inset,
}

impl BorderLineStyle {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "nil" => Some(Self::Nil),
            "single" => Some(Self::Single),
            "thick" => Some(Self::Thick),
            "double" => Some(Self::Double),
            "dotted" => Some(Self::Dotted),
            "dashed" => Some(Self::Dashed),
            "dotDash" => Some(Self::DotDash),
            "dotDotDash" => Some(Self::DotDotDash),
            "triple" => Some(Self::Triple),
            "thinThickSmallGap" => Some(Self::ThinThickSmallGap),
            "thickThinSmallGap" => Some(Self::ThickThinSmallGap),
            "thinThickThinSmallGap" => Some(Self::ThinThickThinSmallGap),
            "thinThickMediumGap" => Some(Self::ThinThickMediumGap),
            "thickThinMediumGap" => Some(Self::ThickThinMediumGap),
            "thinThickThinMediumGap" => Some(Self::ThinThickThinMediumGap),
            "thinThickLargeGap" => Some(Self::ThinThickLargeGap),
            "thickThinLargeGap" => Some(Self::ThickThinLargeGap),
            "thinThickThinLargeGap" => Some(Self::ThinThickThinLargeGap),
            "wave" => Some(Self::Wave),
            "doubleWave" => Some(Self::DoubleWave),
            "dashSmallGap" => Some(Self::DashSmallGap),
            "dashDotStroked" => Some(Self::DashDotStroked),
            "threeDEmboss" => Some(Self::ThreeDEmboss),
            "threeDEngrave" => Some(Self::ThreeDEngrave),
            "outset" => Some(Self::Outset),
            "inset" => Some(Self::Inset),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Nil => "nil",
            Self::Single => "single",
            Self::Thick => "thick",
            Self::Double => "double",
            Self::Dotted => "dotted",
            Self::Dashed => "dashed",
            Self::DotDash => "dotDash",
            Self::DotDotDash => "dotDotDash",
            Self::Triple => "triple",
            Self::ThinThickSmallGap => "thinThickSmallGap",
            Self::ThickThinSmallGap => "thickThinSmallGap",
            Self::ThinThickThinSmallGap => "thinThickThinSmallGap",
            Self::ThinThickMediumGap => "thinThickMediumGap",
            Self::ThickThinMediumGap => "thickThinMediumGap",
            Self::ThinThickThinMediumGap => "thinThickThinMediumGap",
            Self::ThinThickLargeGap => "thinThickLargeGap",
            Self::ThickThinLargeGap => "thickThinLargeGap",
            Self::ThinThickThinLargeGap => "thinThickThinLargeGap",
            Self::Wave => "wave",
            Self::DoubleWave => "doubleWave",
            Self::DashSmallGap => "dashSmallGap",
            Self::DashDotStroked => "dashDotStroked",
            Self::ThreeDEmboss => "threeDEmboss",
            Self::ThreeDEngrave => "threeDEngrave",
            Self::Outset => "outset",
            Self::Inset => "inset",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_border_line_style_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match BorderLineStyle::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            BorderLineStyle::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized border_line_style enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShadingPattern {
    Nil,
    Clear,
    Solid,
    HorzStripe,
    VertStripe,
    ReverseDiagStripe,
    DiagStripe,
    HorzCross,
    DiagCross,
    ThinHorzStripe,
    ThinVertStripe,
    ThinReverseDiagStripe,
    ThinDiagStripe,
    ThinHorzCross,
    ThinDiagCross,
    Pct5,
    Pct10,
    Pct12,
    Pct15,
    Pct20,
    Pct25,
    Pct30,
    Pct35,
    Pct37,
    Pct40,
    Pct45,
    Pct50,
    Pct55,
    Pct60,
    Pct62,
    Pct65,
    Pct70,
    Pct75,
    Pct80,
    Pct85,
    Pct87,
    Pct90,
    Pct95,
}

impl ShadingPattern {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "nil" => Some(Self::Nil),
            "clear" => Some(Self::Clear),
            "solid" => Some(Self::Solid),
            "horzStripe" => Some(Self::HorzStripe),
            "vertStripe" => Some(Self::VertStripe),
            "reverseDiagStripe" => Some(Self::ReverseDiagStripe),
            "diagStripe" => Some(Self::DiagStripe),
            "horzCross" => Some(Self::HorzCross),
            "diagCross" => Some(Self::DiagCross),
            "thinHorzStripe" => Some(Self::ThinHorzStripe),
            "thinVertStripe" => Some(Self::ThinVertStripe),
            "thinReverseDiagStripe" => Some(Self::ThinReverseDiagStripe),
            "thinDiagStripe" => Some(Self::ThinDiagStripe),
            "thinHorzCross" => Some(Self::ThinHorzCross),
            "thinDiagCross" => Some(Self::ThinDiagCross),
            "pct5" => Some(Self::Pct5),
            "pct10" => Some(Self::Pct10),
            "pct12" => Some(Self::Pct12),
            "pct15" => Some(Self::Pct15),
            "pct20" => Some(Self::Pct20),
            "pct25" => Some(Self::Pct25),
            "pct30" => Some(Self::Pct30),
            "pct35" => Some(Self::Pct35),
            "pct37" => Some(Self::Pct37),
            "pct40" => Some(Self::Pct40),
            "pct45" => Some(Self::Pct45),
            "pct50" => Some(Self::Pct50),
            "pct55" => Some(Self::Pct55),
            "pct60" => Some(Self::Pct60),
            "pct62" => Some(Self::Pct62),
            "pct65" => Some(Self::Pct65),
            "pct70" => Some(Self::Pct70),
            "pct75" => Some(Self::Pct75),
            "pct80" => Some(Self::Pct80),
            "pct85" => Some(Self::Pct85),
            "pct87" => Some(Self::Pct87),
            "pct90" => Some(Self::Pct90),
            "pct95" => Some(Self::Pct95),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Nil => "nil",
            Self::Clear => "clear",
            Self::Solid => "solid",
            Self::HorzStripe => "horzStripe",
            Self::VertStripe => "vertStripe",
            Self::ReverseDiagStripe => "reverseDiagStripe",
            Self::DiagStripe => "diagStripe",
            Self::HorzCross => "horzCross",
            Self::DiagCross => "diagCross",
            Self::ThinHorzStripe => "thinHorzStripe",
            Self::ThinVertStripe => "thinVertStripe",
            Self::ThinReverseDiagStripe => "thinReverseDiagStripe",
            Self::ThinDiagStripe => "thinDiagStripe",
            Self::ThinHorzCross => "thinHorzCross",
            Self::ThinDiagCross => "thinDiagCross",
            Self::Pct5 => "pct5",
            Self::Pct10 => "pct10",
            Self::Pct12 => "pct12",
            Self::Pct15 => "pct15",
            Self::Pct20 => "pct20",
            Self::Pct25 => "pct25",
            Self::Pct30 => "pct30",
            Self::Pct35 => "pct35",
            Self::Pct37 => "pct37",
            Self::Pct40 => "pct40",
            Self::Pct45 => "pct45",
            Self::Pct50 => "pct50",
            Self::Pct55 => "pct55",
            Self::Pct60 => "pct60",
            Self::Pct62 => "pct62",
            Self::Pct65 => "pct65",
            Self::Pct70 => "pct70",
            Self::Pct75 => "pct75",
            Self::Pct80 => "pct80",
            Self::Pct85 => "pct85",
            Self::Pct87 => "pct87",
            Self::Pct90 => "pct90",
            Self::Pct95 => "pct95",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_shading_pattern_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match ShadingPattern::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            ShadingPattern::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized shading_pattern enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TabStopKind {
    Clear,
    Left,
    Start,
    Center,
    Right,
    End,
    Decimal,
    Bar,
    Num,
}

impl TabStopKind {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "clear" => Some(Self::Clear),
            "left" => Some(Self::Left),
            "start" => Some(Self::Start),
            "center" => Some(Self::Center),
            "right" => Some(Self::Right),
            "end" => Some(Self::End),
            "decimal" => Some(Self::Decimal),
            "bar" => Some(Self::Bar),
            "num" => Some(Self::Num),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Left => "start",
            Self::Start => "start",
            Self::Center => "center",
            Self::Right => "end",
            Self::End => "end",
            Self::Decimal => "decimal",
            Self::Bar => "bar",
            Self::Num => "num",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        matches!(raw.trim(), "left" | "right")
    }
}

pub(crate) fn validate_tab_stop_kind_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match TabStopKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            TabStopKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized tab_stop_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TabLeaderKind {
    None,
    Dot,
    Hyphen,
    Underscore,
    Heavy,
    MiddleDot,
}

impl TabLeaderKind {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "dot" => Some(Self::Dot),
            "hyphen" => Some(Self::Hyphen),
            "underscore" => Some(Self::Underscore),
            "heavy" => Some(Self::Heavy),
            "middleDot" => Some(Self::MiddleDot),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Dot => "dot",
            Self::Hyphen => "hyphen",
            Self::Underscore => "underscore",
            Self::Heavy => "heavy",
            Self::MiddleDot => "middleDot",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_tab_leader_kind_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match TabLeaderKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            TabLeaderKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized tab_leader_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LineSpacingRule {
    Auto,
    Exact,
    AtLeast,
}

impl LineSpacingRule {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "auto" => Some(Self::Auto),
            "exact" => Some(Self::Exact),
            "atLeast" => Some(Self::AtLeast),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Exact => "exact",
            Self::AtLeast => "atLeast",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_line_spacing_rule_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match LineSpacingRule::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            LineSpacingRule::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized line_spacing_rule enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BreakKind {
    Page,
    Column,
    TextWrapping,
}

impl BreakKind {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "page" => Some(Self::Page),
            "column" => Some(Self::Column),
            "textWrapping" => Some(Self::TextWrapping),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Column => "column",
            Self::TextWrapping => "textWrapping",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_break_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match BreakKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            BreakKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized break_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BreakClearSide {
    None,
    Left,
    Right,
    All,
}

impl BreakClearSide {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Left => "left",
            Self::Right => "right",
            Self::All => "all",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_break_clear_side_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match BreakClearSide::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            BreakClearSide::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized break_clear_side enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SectionStartKind {
    Continuous,
    NextColumn,
    NextPage,
    EvenPage,
    OddPage,
}

impl SectionStartKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "continuous" => Some(Self::Continuous),
            "nextColumn" => Some(Self::NextColumn),
            "nextPage" => Some(Self::NextPage),
            "evenPage" => Some(Self::EvenPage),
            "oddPage" => Some(Self::OddPage),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Continuous => "continuous",
            Self::NextColumn => "nextColumn",
            Self::NextPage => "nextPage",
            Self::EvenPage => "evenPage",
            Self::OddPage => "oddPage",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PageOrientKind {
    Portrait,
    Landscape,
}

impl PageOrientKind {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "portrait" => Some(Self::Portrait),
            "landscape" => Some(Self::Landscape),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Portrait => "portrait",
            Self::Landscape => "landscape",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_page_orient_kind_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match PageOrientKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            PageOrientKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized page_orient_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextFlowDirection {
    LrTb,
    TbRl,
    BtLr,
    LrTbV,
    TbRlV,
    TbLrV,
    Lr,
    Tb,
    Rl,
    RlV,
    LrV,
}

impl TextFlowDirection {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "lrTb" => Some(Self::LrTb),
            "tbRl" => Some(Self::TbRl),
            "btLr" => Some(Self::BtLr),
            "lrTbV" => Some(Self::LrTbV),
            "tbRlV" => Some(Self::TbRlV),
            "tbLrV" => Some(Self::TbLrV),
            "lr" => Some(Self::Lr),
            "tb" => Some(Self::Tb),
            "rl" => Some(Self::Rl),
            "rlV" => Some(Self::RlV),
            "lrV" => Some(Self::LrV),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::LrTb => "lrTb",
            Self::TbRl => "tbRl",
            Self::BtLr => "btLr",
            Self::LrTbV => "lrTbV",
            Self::TbRlV => "tbRlV",
            Self::TbLrV => "tbLrV",
            Self::Lr => "lrTb",
            Self::Tb => "tbRl",
            Self::Rl => "tbRl",
            Self::RlV => "tbRlV",
            Self::LrV => "lrTbV",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        matches!(raw.trim(), "lr" | "tb" | "rl" | "rlV" | "lrV")
    }
}

pub(crate) fn validate_text_flow_direction_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match TextFlowDirection::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            TextFlowDirection::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized text_flow_direction enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VerticalJustify {
    Top,
    Center,
    Both,
    Bottom,
}

impl VerticalJustify {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "top" => Some(Self::Top),
            "center" => Some(Self::Center),
            "both" => Some(Self::Both),
            "bottom" => Some(Self::Bottom),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Center => "center",
            Self::Both => "both",
            Self::Bottom => "bottom",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_vertical_justify_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match VerticalJustify::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            VerticalJustify::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized vertical_justify enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableLayoutMode {
    Fixed,
    Autofit,
}

impl TableLayoutMode {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "fixed" => Some(Self::Fixed),
            "autofit" => Some(Self::Autofit),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Autofit => "autofit",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_table_layout_mode_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match TableLayoutMode::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            TableLayoutMode::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized table_layout_mode enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableWidthUnit {
    Nil,
    Pct,
    Dxa,
    Auto,
}

impl TableWidthUnit {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "nil" => Some(Self::Nil),
            "pct" => Some(Self::Pct),
            "dxa" => Some(Self::Dxa),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Nil => "nil",
            Self::Pct => "pct",
            Self::Dxa => "dxa",
            Self::Auto => "auto",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_table_width_unit_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match TableWidthUnit::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            TableWidthUnit::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized table_width_unit enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MergeCellMode {
    Continue,
    Restart,
}

impl MergeCellMode {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "continue" => Some(Self::Continue),
            "restart" => Some(Self::Restart),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Continue => "continue",
            Self::Restart => "restart",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_merge_cell_mode_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match MergeCellMode::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            MergeCellMode::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized merge_cell_mode enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnderlinePattern {
    Single,
    Words,
    Double,
    Thick,
    Dotted,
    DottedHeavy,
    Dash,
    DashedHeavy,
    DashLong,
    DashLongHeavy,
    DotDash,
    DashDotHeavy,
    DotDotDash,
    DashDotDotHeavy,
    Wave,
    WavyHeavy,
    WavyDouble,
    None,
}

impl UnderlinePattern {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "single" => Some(Self::Single),
            "words" => Some(Self::Words),
            "double" => Some(Self::Double),
            "thick" => Some(Self::Thick),
            "dotted" => Some(Self::Dotted),
            "dottedHeavy" => Some(Self::DottedHeavy),
            "dash" => Some(Self::Dash),
            "dashedHeavy" => Some(Self::DashedHeavy),
            "dashLong" => Some(Self::DashLong),
            "dashLongHeavy" => Some(Self::DashLongHeavy),
            "dotDash" => Some(Self::DotDash),
            "dashDotHeavy" => Some(Self::DashDotHeavy),
            "dotDotDash" => Some(Self::DotDotDash),
            "dashDotDotHeavy" => Some(Self::DashDotDotHeavy),
            "wave" => Some(Self::Wave),
            "wavyHeavy" => Some(Self::WavyHeavy),
            "wavyDouble" => Some(Self::WavyDouble),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Words => "words",
            Self::Double => "double",
            Self::Thick => "thick",
            Self::Dotted => "dotted",
            Self::DottedHeavy => "dottedHeavy",
            Self::Dash => "dash",
            Self::DashedHeavy => "dashedHeavy",
            Self::DashLong => "dashLong",
            Self::DashLongHeavy => "dashLongHeavy",
            Self::DotDash => "dotDash",
            Self::DashDotHeavy => "dashDotHeavy",
            Self::DotDotDash => "dotDotDash",
            Self::DashDotDotHeavy => "dashDotDotHeavy",
            Self::Wave => "wave",
            Self::WavyHeavy => "wavyHeavy",
            Self::WavyDouble => "wavyDouble",
            Self::None => "none",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_underline_pattern_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match UnderlinePattern::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            UnderlinePattern::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized underline_pattern enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EmphasisMarkKind {
    None,
    Dot,
    Comma,
    Circle,
    UnderDot,
}

impl EmphasisMarkKind {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "dot" => Some(Self::Dot),
            "comma" => Some(Self::Comma),
            "circle" => Some(Self::Circle),
            "underDot" => Some(Self::UnderDot),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Dot => "dot",
            Self::Comma => "comma",
            Self::Circle => "circle",
            Self::UnderDot => "underDot",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_emphasis_mark_kind_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match EmphasisMarkKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            EmphasisMarkKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized emphasis_mark_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RunVerticalAlign {
    Baseline,
    Superscript,
    Subscript,
}

impl RunVerticalAlign {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "baseline" => Some(Self::Baseline),
            "superscript" => Some(Self::Superscript),
            "subscript" => Some(Self::Subscript),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Superscript => "superscript",
            Self::Subscript => "subscript",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_run_vertical_align_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match RunVerticalAlign::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            RunVerticalAlign::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized run_vertical_align enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HighlightColorName {
    Black,
    Blue,
    Cyan,
    Green,
    Magenta,
    Red,
    Yellow,
    White,
    DarkBlue,
    DarkCyan,
    DarkGreen,
    DarkMagenta,
    DarkRed,
    DarkYellow,
    DarkGray,
    LightGray,
    None,
}

impl HighlightColorName {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "black" => Some(Self::Black),
            "blue" => Some(Self::Blue),
            "cyan" => Some(Self::Cyan),
            "green" => Some(Self::Green),
            "magenta" => Some(Self::Magenta),
            "red" => Some(Self::Red),
            "yellow" => Some(Self::Yellow),
            "white" => Some(Self::White),
            "darkBlue" => Some(Self::DarkBlue),
            "darkCyan" => Some(Self::DarkCyan),
            "darkGreen" => Some(Self::DarkGreen),
            "darkMagenta" => Some(Self::DarkMagenta),
            "darkRed" => Some(Self::DarkRed),
            "darkYellow" => Some(Self::DarkYellow),
            "darkGray" => Some(Self::DarkGray),
            "lightGray" => Some(Self::LightGray),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Black => "black",
            Self::Blue => "blue",
            Self::Cyan => "cyan",
            Self::Green => "green",
            Self::Magenta => "magenta",
            Self::Red => "red",
            Self::Yellow => "yellow",
            Self::White => "white",
            Self::DarkBlue => "darkBlue",
            Self::DarkCyan => "darkCyan",
            Self::DarkGreen => "darkGreen",
            Self::DarkMagenta => "darkMagenta",
            Self::DarkRed => "darkRed",
            Self::DarkYellow => "darkYellow",
            Self::DarkGray => "darkGray",
            Self::LightGray => "lightGray",
            Self::None => "none",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_highlight_color_name_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match HighlightColorName::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            HighlightColorName::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized highlight_color_name enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThemeColorSlot {
    Dark1,
    Light1,
    Dark2,
    Light2,
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Hyperlink,
    FollowedHyperlink,
    None,
    Background1,
    Text1,
    Background2,
    Text2,
}

impl ThemeColorSlot {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "dark1" => Some(Self::Dark1),
            "light1" => Some(Self::Light1),
            "dark2" => Some(Self::Dark2),
            "light2" => Some(Self::Light2),
            "accent1" => Some(Self::Accent1),
            "accent2" => Some(Self::Accent2),
            "accent3" => Some(Self::Accent3),
            "accent4" => Some(Self::Accent4),
            "accent5" => Some(Self::Accent5),
            "accent6" => Some(Self::Accent6),
            "hyperlink" => Some(Self::Hyperlink),
            "followedHyperlink" => Some(Self::FollowedHyperlink),
            "none" => Some(Self::None),
            "background1" => Some(Self::Background1),
            "text1" => Some(Self::Text1),
            "background2" => Some(Self::Background2),
            "text2" => Some(Self::Text2),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Dark1 => "dark1",
            Self::Light1 => "light1",
            Self::Dark2 => "dark2",
            Self::Light2 => "light2",
            Self::Accent1 => "accent1",
            Self::Accent2 => "accent2",
            Self::Accent3 => "accent3",
            Self::Accent4 => "accent4",
            Self::Accent5 => "accent5",
            Self::Accent6 => "accent6",
            Self::Hyperlink => "hyperlink",
            Self::FollowedHyperlink => "followedHyperlink",
            Self::None => "none",
            Self::Background1 => "light1",
            Self::Text1 => "dark1",
            Self::Background2 => "light2",
            Self::Text2 => "dark2",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        matches!(
            raw.trim(),
            "background1" | "text1" | "background2" | "text2"
        )
    }
}

pub(crate) fn validate_theme_color_slot_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match ThemeColorSlot::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            ThemeColorSlot::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized theme_color_slot enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StyleCategory {
    Paragraph,
    Character,
    Table,
    Numbering,
}

impl StyleCategory {
    pub(crate) fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "paragraph" => Some(Self::Paragraph),
            "character" => Some(Self::Character),
            "table" => Some(Self::Table),
            "numbering" => Some(Self::Numbering),
            _ => None,
        }
    }

    pub(crate) fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Paragraph => "paragraph",
            Self::Character => "character",
            Self::Table => "table",
            Self::Numbering => "numbering",
        }
    }

    pub(crate) fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub(crate) fn validate_style_category_value(
    raw: &str,
) -> Result<(&'static str, bool), &'static str> {
    match StyleCategory::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            StyleCategory::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized style_category enumeration token"),
    }
}
