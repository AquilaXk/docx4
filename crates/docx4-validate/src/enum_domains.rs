// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_xml::XmlElement;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumAuditResult {
    pub checked: usize,
    pub transitional_aliases: usize,
    pub invalid_values: Vec<(String, String, String)>,
}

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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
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

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        matches!(raw.trim(), "left" | "right")
    }
}

pub fn validate_paragraph_align_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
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

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_border_line_style_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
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

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_shading_pattern_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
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

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        matches!(raw.trim(), "left" | "right")
    }
}

pub fn validate_tab_stop_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Dot => "dot",
            Self::Hyphen => "hyphen",
            Self::Underscore => "underscore",
            Self::Heavy => "heavy",
            Self::MiddleDot => "middleDot",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_tab_leader_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "auto" => Some(Self::Auto),
            "exact" => Some(Self::Exact),
            "atLeast" => Some(Self::AtLeast),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Exact => "exact",
            Self::AtLeast => "atLeast",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_line_spacing_rule_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "page" => Some(Self::Page),
            "column" => Some(Self::Column),
            "textWrapping" => Some(Self::TextWrapping),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Column => "column",
            Self::TextWrapping => "textWrapping",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_break_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Left => "left",
            Self::Right => "right",
            Self::All => "all",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_break_clear_side_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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

pub fn validate_section_start_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match SectionStartKind::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            SectionStartKind::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized section_start_kind enumeration token"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PageOrientKind {
    Portrait,
    Landscape,
}

impl PageOrientKind {
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "portrait" => Some(Self::Portrait),
            "landscape" => Some(Self::Landscape),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Portrait => "portrait",
            Self::Landscape => "landscape",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_page_orient_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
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

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        matches!(raw.trim(), "lr" | "tb" | "rl" | "rlV" | "lrV")
    }
}

pub fn validate_text_flow_direction_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "top" => Some(Self::Top),
            "center" => Some(Self::Center),
            "both" => Some(Self::Both),
            "bottom" => Some(Self::Bottom),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Center => "center",
            Self::Both => "both",
            Self::Bottom => "bottom",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_vertical_justify_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "fixed" => Some(Self::Fixed),
            "autofit" => Some(Self::Autofit),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Autofit => "autofit",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_table_layout_mode_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "nil" => Some(Self::Nil),
            "pct" => Some(Self::Pct),
            "dxa" => Some(Self::Dxa),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Nil => "nil",
            Self::Pct => "pct",
            Self::Dxa => "dxa",
            Self::Auto => "auto",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_table_width_unit_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "continue" => Some(Self::Continue),
            "restart" => Some(Self::Restart),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Continue => "continue",
            Self::Restart => "restart",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_merge_cell_mode_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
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

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_underline_pattern_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "none" => Some(Self::None),
            "dot" => Some(Self::Dot),
            "comma" => Some(Self::Comma),
            "circle" => Some(Self::Circle),
            "underDot" => Some(Self::UnderDot),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Dot => "dot",
            Self::Comma => "comma",
            Self::Circle => "circle",
            Self::UnderDot => "underDot",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_emphasis_mark_kind_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "baseline" => Some(Self::Baseline),
            "superscript" => Some(Self::Superscript),
            "subscript" => Some(Self::Subscript),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Superscript => "superscript",
            Self::Subscript => "subscript",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_run_vertical_align_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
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

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_highlight_color_name_value(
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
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

    pub fn strict_canonical_str(self) -> &'static str {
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

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        matches!(
            raw.trim(),
            "background1" | "text1" | "background2" | "text2"
        )
    }
}

pub fn validate_theme_color_slot_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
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
    pub fn parse_ooxml(raw: &str) -> Option<Self> {
        match raw.trim() {
            "paragraph" => Some(Self::Paragraph),
            "character" => Some(Self::Character),
            "table" => Some(Self::Table),
            "numbering" => Some(Self::Numbering),
            _ => None,
        }
    }

    pub fn strict_canonical_str(self) -> &'static str {
        match self {
            Self::Paragraph => "paragraph",
            Self::Character => "character",
            Self::Table => "table",
            Self::Numbering => "numbering",
        }
    }

    pub fn is_transitional_only_alias(raw: &str) -> bool {
        let _ = raw;
        false
    }
}

pub fn validate_style_category_value(raw: &str) -> Result<(&'static str, bool), &'static str> {
    match StyleCategory::parse_ooxml(raw) {
        Some(v) => Ok((
            v.strict_canonical_str(),
            StyleCategory::is_transitional_only_alias(raw),
        )),
        None => Err("unrecognized style_category enumeration token"),
    }
}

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

pub fn audit_tree_enumerations(
    root: &XmlElement,
    part_name: &str,
    strict_conformance: bool,
    emit_warnings: bool,
    rep: &mut ValidationReport,
) -> EnumAuditResult {
    let mut res = EnumAuditResult {
        checked: 0,
        transitional_aliases: 0,
        invalid_values: Vec::new(),
    };
    walk_enums(
        root,
        part_name,
        strict_conformance,
        emit_warnings,
        &mut res,
        rep,
    );
    res
}

fn walk_enums(
    el: &XmlElement,
    part_name: &str,
    strict_conformance: bool,
    emit_warnings: bool,
    res: &mut EnumAuditResult,
    rep: &mut ValidationReport,
) {
    let pfx = el.qname.split_once(':').map(|x| x.0).unwrap_or("");
    let local = el.local_name();

    for (ak, av) in &el.attrs {
        if ak == "xmlns" || ak.starts_with("xmlns:") {
            continue;
        }
        let al = ak.split_once(':').map(|x| x.1).unwrap_or(ak.as_str());
        let outcome = dispatch_enum_check(pfx, local, al, av);
        if let Some(chk) = outcome {
            res.checked += 1;
            match chk {
                Ok((canonical, is_alias)) => {
                    if is_alias {
                        res.transitional_aliases += 1;
                        if strict_conformance && emit_warnings {
                            rep.push(
                                "ENUM_TRANSITIONAL_ALIAS_IN_STRICT",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!(
                                    "<{}> @{}='{}' uses Transitional token; Strict expects '{}'",
                                    el.qname, ak, av, canonical
                                ),
                            );
                        }
                    }
                }
                Err(msg) => {
                    res.invalid_values
                        .push((el.qname.clone(), ak.clone(), av.clone()));
                    if emit_warnings {
                        rep.push(
                            "ENUM_DOMAIN_INVALID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("<{}> @{}='{}': {}", el.qname, ak, av, msg),
                        );
                    }
                }
            }
        }
    }

    for ch in el.child_elements() {
        walk_enums(ch, part_name, strict_conformance, emit_warnings, res, rep);
    }
}

fn dispatch_enum_check(
    pfx: &str,
    local: &str,
    attr_local: &str,
    val: &str,
) -> Option<Result<(&'static str, bool), &'static str>> {
    match (pfx, local, attr_local) {
        ("w" | "", "jc", "val") => Some(validate_paragraph_align_value(val)),
        ("w" | "", "lvlJc", "val") => Some(validate_paragraph_align_value(val)),
        (
            "w" | "",
            "top" | "left" | "bottom" | "right" | "insideH" | "insideV" | "between" | "bar"
            | "tl2br" | "tr2bl",
            "val",
        ) => Some(validate_border_line_style_value(val)),
        ("w" | "", "shd", "val") => Some(validate_shading_pattern_value(val)),
        ("w" | "", "tab", "val") => Some(validate_tab_stop_kind_value(val)),
        ("w" | "", "tab", "leader") => Some(validate_tab_leader_kind_value(val)),
        ("w" | "", "spacing", "lineRule") => Some(validate_line_spacing_rule_value(val)),
        ("w" | "", "br", "type") => Some(validate_break_kind_value(val)),
        ("w" | "", "br", "clear") => Some(validate_break_clear_side_value(val)),
        ("w" | "", "type", "val") if pfx == "w" => None,
        ("w" | "", "pgSz", "orient") => Some(validate_page_orient_kind_value(val)),
        ("w" | "", "textDirection", "val") => Some(validate_text_flow_direction_value(val)),
        ("w" | "", "vAlign", "val") => Some(validate_vertical_justify_value(val)),
        ("w" | "", "tblLayout", "type") => Some(validate_table_layout_mode_value(val)),
        ("w" | "", "tcW" | "tblW" | "tblInd" | "tblCellSpacing" | "wBefore" | "wAfter", "type") => {
            Some(validate_table_width_unit_value(val))
        }
        ("w" | "", "vMerge" | "hMerge", "val") => Some(validate_merge_cell_mode_value(val)),
        ("w" | "", "u", "val") => Some(validate_underline_pattern_value(val)),
        ("w" | "", "em", "val") => Some(validate_emphasis_mark_kind_value(val)),
        ("w" | "", "vertAlign", "val") => Some(validate_run_vertical_align_value(val)),
        ("w" | "", "highlight", "val") => Some(validate_highlight_color_name_value(val)),
        ("w" | "", "color" | "u", "themeColor") => Some(validate_theme_color_slot_value(val)),
        ("w" | "", "shd", "themeFill" | "themeColor") => Some(validate_theme_color_slot_value(val)),
        ("w" | "", "style", "type") => Some(validate_style_category_value(val)),
        ("w" | "", "numFmt", "val") => Some(validate_number_format_kind_value(val)),
        ("w" | "", "suff", "val") => Some(validate_level_suffix_kind_value(val)),
        ("w" | "", "multiLevelType", "val") => Some(validate_multi_level_kind_value(val)),
        ("w" | "", "fldChar", "fldCharType") => Some(validate_field_char_kind_value(val)),
        ("w" | "", "lock", "val") => Some(validate_sdt_lock_mode_value(val)),
        ("w" | "", "headerReference" | "footerReference", "type") => {
            Some(validate_header_footer_slot_value(val))
        }
        ("w" | "", "pos", "val") => None,
        ("w" | "", "footnote" | "endnote", "type") => Some(validate_note_special_kind_value(val)),
        ("w" | "", "rubyAlign", "val") => Some(validate_ruby_align_mode_value(val)),
        ("w" | "", "framePr", "dropCap") => Some(validate_drop_cap_mode_value(val)),
        ("w" | "", "documentProtection", "edit") => Some(validate_doc_protect_edit_mode_value(val)),
        ("wp", "wrapSquare" | "wrapTight" | "wrapThrough", "wrapText") => {
            Some(validate_wrap_text_side_value(val))
        }
        ("wp", "positionH", "relativeFrom") => Some(validate_anchor_rel_from_h_value(val)),
        ("wp", "positionV", "relativeFrom") => Some(validate_anchor_rel_from_v_value(val)),
        ("a", "prstDash", "val") => Some(validate_drawing_dash_preset_value(val)),
        ("a", "headEnd" | "tailEnd", "type") => Some(validate_drawing_arrow_kind_value(val)),
        ("c", "grouping", "val") => Some(validate_chart_grouping_kind_value(val)),
        ("c", "barDir", "val") => Some(validate_chart_bar_direction_value(val)),
        ("c", "legendPos", "val") => Some(validate_chart_legend_side_value(val)),
        ("m", "jc", "val") => Some(validate_math_justification_value(val)),
        ("m", "sty", "val") => Some(validate_math_style_kind_value(val)),
        ("m", "scr", "val") => Some(validate_math_script_kind_value(val)),
        _ => None,
    }
}
