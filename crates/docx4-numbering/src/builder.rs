// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fluent programmatic numbering builder and lossless ECMA-376 `w:numbering` XML serializer.

use std::collections::BTreeMap;

use docx4_units::Twip;
use docx4_xml::{NamespaceRegistry, XmlDocument, XmlElement, XmlNode};

use crate::{
    AbstractNum, LevelOverride, LevelSuffix, NumFmt, NumInstance, NumLevel, NumberingSheet,
};

/// Fluent builder for a single `w:lvl` definition.
#[derive(Debug, Clone)]
pub struct NumLevelBuilder {
    level: NumLevel,
}

impl NumLevelBuilder {
    /// Creates a new level builder for `ilvl` (`0..=8`) with default `ilvl`-scaled indentation.
    pub fn new(ilvl: u8) -> Self {
        let clamped = ilvl.min(8);
        let indent_left = Twip(((clamped as i32) + 1) * 720);
        Self {
            level: NumLevel {
                ilvl: clamped,
                start: 1,
                num_fmt: NumFmt::Decimal,
                lvl_text: format!("%{}.", clamped + 1),
                lvl_restart: None,
                is_lgl: false,
                suff: LevelSuffix::Tab,
                indent_left: Some(indent_left),
                indent_hanging: Some(Twip(360)),
                font_family: None,
                color_hex: None,
            },
        }
    }

    /// Sets `w:start/@w:val`.
    pub fn start(mut self, start: i32) -> Self {
        self.level.start = start;
        self
    }

    /// Sets `w:numFmt/@w:val`.
    pub fn num_fmt(mut self, fmt: NumFmt) -> Self {
        self.level.num_fmt = fmt;
        self
    }

    /// Sets `w:lvlText/@w:val` (for example `"%1.%2."` or `"제%1조"`).
    pub fn lvl_text(mut self, text: impl Into<String>) -> Self {
        self.level.lvl_text = text.into();
        self
    }

    /// Sets `w:lvlRestart/@w:val` (`Some(0)` disables automatic reset).
    pub fn lvl_restart(mut self, restart: Option<u8>) -> Self {
        self.level.lvl_restart = restart;
        self
    }

    /// Enables or disables `w:isLgl` legal numbering mode.
    pub fn is_lgl(mut self, legal: bool) -> Self {
        self.level.is_lgl = legal;
        self
    }

    /// Sets `w:suff/@w:val`.
    pub fn suffix(mut self, suff: LevelSuffix) -> Self {
        self.level.suff = suff;
        self
    }

    /// Sets `w:pPr/w:ind` left and hanging indentation in twips.
    pub fn indent(mut self, left: Twip, hanging: Twip) -> Self {
        self.level.indent_left = Some(left);
        self.level.indent_hanging = Some(hanging);
        self
    }

    /// Sets `w:rPr/w:rFonts` family for the list marker glyph.
    pub fn font_family(mut self, font: impl Into<String>) -> Self {
        self.level.font_family = Some(font.into());
        self
    }

    /// Sets `w:rPr/w:color/@w:val` hex color for the marker.
    pub fn color_hex(mut self, hex: impl Into<String>) -> Self {
        self.level.color_hex = Some(hex.into());
        self
    }

    /// Finalizes and returns the constructed `NumLevel`.
    pub fn build(self) -> NumLevel {
        self.level
    }
}

/// Fluent builder for an `AbstractNum` definition.
#[derive(Debug, Clone)]
pub struct AbstractNumBuilder {
    abstract_num_id: i32,
    num_style_link: Option<String>,
    style_link: Option<String>,
    levels: [Option<NumLevel>; 9],
}

impl AbstractNumBuilder {
    /// Starts an empty abstract numbering definition with `abstract_num_id`.
    pub fn new(abstract_num_id: i32) -> Self {
        Self {
            abstract_num_id,
            num_style_link: None,
            style_link: None,
            levels: Default::default(),
        }
    }

    /// Sets `w:numStyleLink/@w:val`.
    pub fn num_style_link(mut self, style_id: impl Into<String>) -> Self {
        self.num_style_link = Some(style_id.into());
        self
    }

    /// Sets `w:styleLink/@w:val`.
    pub fn style_link(mut self, style_id: impl Into<String>) -> Self {
        self.style_link = Some(style_id.into());
        self
    }

    /// Inserts or replaces a level definition at `level.ilvl`.
    pub fn level(mut self, level: NumLevel) -> Self {
        let idx = (level.ilvl as usize).min(8);
        self.levels[idx] = Some(level);
        self
    }

    /// Finalizes and returns the `AbstractNum`.
    pub fn build(self) -> AbstractNum {
        AbstractNum {
            abstract_num_id: self.abstract_num_id,
            num_style_link: self.num_style_link,
            style_link: self.style_link,
            levels: self.levels,
        }
    }
}

/// Fluent builder for a `NumInstance` with optional `w:lvlOverride` entries.
#[derive(Debug, Clone)]
pub struct NumInstanceBuilder {
    num_id: i32,
    abstract_num_id: i32,
    overrides: BTreeMap<u8, LevelOverride>,
}

impl NumInstanceBuilder {
    /// Starts a numbering instance bound to `abstract_num_id`.
    pub fn new(num_id: i32, abstract_num_id: i32) -> Self {
        Self {
            num_id,
            abstract_num_id,
            overrides: BTreeMap::new(),
        }
    }

    /// Adds a `w:startOverride` for `ilvl`.
    pub fn start_override(mut self, ilvl: u8, start: i32) -> Self {
        let clamped = ilvl.min(8);
        let entry = self
            .overrides
            .entry(clamped)
            .or_insert_with(|| LevelOverride {
                ilvl: clamped,
                start_override: None,
                level_def_override: None,
            });
        entry.start_override = Some(start);
        self
    }

    /// Adds a full `w:lvl` definition override for `ilvl`.
    pub fn level_override(mut self, level: NumLevel) -> Self {
        let clamped = level.ilvl.min(8);
        let entry = self
            .overrides
            .entry(clamped)
            .or_insert_with(|| LevelOverride {
                ilvl: clamped,
                start_override: None,
                level_def_override: None,
            });
        entry.level_def_override = Some(level);
        self
    }

    /// Finalizes and returns the `NumInstance`.
    pub fn build(self) -> NumInstance {
        NumInstance {
            num_id: self.num_id,
            abstract_num_id: self.abstract_num_id,
            overrides: self.overrides,
        }
    }
}

/// High-level programmatic builder for constructing and mutating `NumberingSheet` definitions.
#[derive(Debug, Clone, Default)]
pub struct NumberingBuilder {
    sheet: NumberingSheet,
}

impl NumberingBuilder {
    /// Creates an empty `NumberingBuilder`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Wraps an existing `NumberingSheet` for additive programmatic edits.
    pub fn from_sheet(mut sheet: NumberingSheet) -> Self {
        sheet.raw_root = None;
        Self { sheet }
    }

    /// Allocates the next unused `abstractNumId` (`>= 0`).
    pub(crate) fn next_abstract_num_id(&self) -> i32 {
        self.sheet
            .abstract_nums
            .keys()
            .next_back()
            .map(|&k| k + 1)
            .unwrap_or(0)
    }

    /// Allocates the next unused `numId` (`>= 1`).
    pub(crate) fn next_num_id(&self) -> i32 {
        self.sheet
            .nums
            .keys()
            .next_back()
            .map(|&k| (k + 1).max(1))
            .unwrap_or(1)
    }

    /// Registers a custom `AbstractNum` and returns its `abstractNumId`.
    pub fn add_abstract(&mut self, abs: AbstractNum) -> i32 {
        let id = abs.abstract_num_id;
        self.sheet.abstract_nums.insert(id, abs);
        id
    }

    /// Registers a custom `NumInstance` and returns its `numId`.
    pub fn add_num(&mut self, inst: NumInstance) -> i32 {
        let id = inst.num_id;
        self.sheet.nums.insert(id, inst);
        id
    }

    /// Adds a 9-level decimal outline (`1.`, `a.`, `i.`, ...) and returns its `numId`.
    pub fn add_decimal_outline(&mut self) -> i32 {
        let abs_id = self.next_abstract_num_id();
        let num_id = self.next_num_id();
        let fmts = [
            NumFmt::Decimal,
            NumFmt::LowerLetter,
            NumFmt::LowerRoman,
            NumFmt::Decimal,
            NumFmt::LowerLetter,
            NumFmt::LowerRoman,
            NumFmt::Decimal,
            NumFmt::LowerLetter,
            NumFmt::LowerRoman,
        ];
        let mut ab = AbstractNumBuilder::new(abs_id);
        for (idx, &fmt) in fmts.iter().enumerate() {
            let ilvl = idx as u8;
            let text = if idx % 3 == 0 {
                format!("%{}.", idx + 1)
            } else {
                format!("%{})", idx + 1)
            };
            ab = ab.level(
                NumLevelBuilder::new(ilvl)
                    .num_fmt(fmt)
                    .lvl_text(text)
                    .build(),
            );
        }
        self.add_abstract(ab.build());
        self.add_num(NumInstanceBuilder::new(num_id, abs_id).build())
    }

    /// Adds a 9-level hierarchical legal numbering list (`1.`, `1.1.`, `1.1.1.`, ...) with `isLgl`.
    pub fn add_legal_outline(&mut self) -> i32 {
        let abs_id = self.next_abstract_num_id();
        let num_id = self.next_num_id();
        let mut ab = AbstractNumBuilder::new(abs_id);
        for ilvl in 0..9u8 {
            let mut pat = String::new();
            for j in 0..=ilvl {
                if j > 0 {
                    pat.push('.');
                }
                pat.push('%');
                pat.push((b'1' + j) as char);
            }
            pat.push('.');
            let lvl = NumLevelBuilder::new(ilvl)
                .num_fmt(NumFmt::Decimal)
                .lvl_text(pat)
                .is_lgl(true)
                .build();
            ab = ab.level(lvl);
        }
        self.add_abstract(ab.build());
        self.add_num(NumInstanceBuilder::new(num_id, abs_id).build())
    }

    /// Adds a 9-level nested bullet hierarchy (`•`, `◦`, `▪`, cycling) and returns its `numId`.
    pub fn add_bullet_hierarchy(&mut self) -> i32 {
        let abs_id = self.next_abstract_num_id();
        let num_id = self.next_num_id();
        let glyphs = ["•", "◦", "▪"];
        let mut ab = AbstractNumBuilder::new(abs_id);
        for ilvl in 0..9u8 {
            let glyph = glyphs[(ilvl as usize) % glyphs.len()];
            let lvl = NumLevelBuilder::new(ilvl)
                .num_fmt(NumFmt::Bullet)
                .lvl_text(glyph)
                .build();
            ab = ab.level(lvl);
        }
        self.add_abstract(ab.build());
        self.add_num(NumInstanceBuilder::new(num_id, abs_id).build())
    }

    /// Adds a Korean statutory clause outline (`제1조`, `①`, `1.`, `가.`, `1)`, `가)`) and returns its `numId`.
    pub fn add_korean_legal_clause(&mut self) -> i32 {
        let abs_id = self.next_abstract_num_id();
        let num_id = self.next_num_id();
        let specs = [
            (0u8, NumFmt::Decimal, "제%1조"),
            (1, NumFmt::DecimalEnclosedCircle, "%2"),
            (2, NumFmt::Decimal, "%3."),
            (3, NumFmt::KoreanGanada, "%4."),
            (4, NumFmt::Decimal, "%5)"),
            (5, NumFmt::KoreanGanada, "%6)"),
        ];
        let mut ab = AbstractNumBuilder::new(abs_id);
        for (ilvl, fmt, pat) in specs {
            let lvl = NumLevelBuilder::new(ilvl)
                .num_fmt(fmt)
                .lvl_text(pat)
                .build();
            ab = ab.level(lvl);
        }
        self.add_abstract(ab.build());
        self.add_num(NumInstanceBuilder::new(num_id, abs_id).build())
    }

    /// Adds a restarted `numId` pointing to an existing `abstract_num_id` with `startOverride`.
    pub fn add_restarted_instance(&mut self, abstract_num_id: i32, ilvl: u8, start: i32) -> i32 {
        let num_id = self.next_num_id();
        let inst = NumInstanceBuilder::new(num_id, abstract_num_id)
            .start_override(ilvl, start)
            .build();
        self.add_num(inst)
    }

    /// Consumes the builder and returns the constructed `NumberingSheet`.
    pub fn build(self) -> NumberingSheet {
        self.sheet
    }
}

/// Serializes a `NumberingSheet` cleanly from its structured model into a `w:numbering` `XmlElement`.
pub fn serialize_numbering_sheet_to_element(sheet: &NumberingSheet) -> XmlElement {
    let mut root = XmlElement::new("w:numbering");
    root.set_attr(
        "xmlns:w",
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
    );
    for abs in sheet.abstract_nums.values() {
        root.children
            .push(XmlNode::Element(serialize_abstract_num(abs)));
    }
    for inst in sheet.nums.values() {
        root.children
            .push(XmlNode::Element(serialize_num_instance(inst)));
    }
    root
}

/// Serializes a `NumberingSheet` from its structured model directly to UTF-8 XML bytes.
pub fn serialize_numbering_sheet_xml(sheet: &NumberingSheet) -> Vec<u8> {
    let root = serialize_numbering_sheet_to_element(sheet);
    docx4_xml::serialize_xml_document(&XmlDocument {
        declaration: sheet.declaration.clone().or_else(|| {
            Some("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string())
        }),
        root_namespaces: NamespaceRegistry::default(),
        root,
    })
}

/// Serializes a single `AbstractNum` into a `w:abstractNum` XML element.
pub fn serialize_abstract_num(abs: &AbstractNum) -> XmlElement {
    let mut el = XmlElement::new("w:abstractNum");
    el.set_attr("w:abstractNumId", abs.abstract_num_id.to_string());
    if let Some(sl) = &abs.style_link {
        let mut child = XmlElement::new("w:styleLink");
        child.set_attr("w:val", sl.clone());
        el.children.push(XmlNode::Element(child));
    }
    if let Some(nsl) = &abs.num_style_link {
        let mut child = XmlElement::new("w:numStyleLink");
        child.set_attr("w:val", nsl.clone());
        el.children.push(XmlNode::Element(child));
    }
    for lvl in abs.levels.iter().flatten() {
        el.children.push(XmlNode::Element(serialize_num_level(lvl)));
    }
    el
}

/// Serializes a single `NumLevel` into a `w:lvl` XML element.
pub fn serialize_num_level(lvl: &NumLevel) -> XmlElement {
    let mut el = XmlElement::new("w:lvl");
    el.set_attr("w:ilvl", lvl.ilvl.to_string());

    let mut start = XmlElement::new("w:start");
    start.set_attr("w:val", lvl.start.to_string());
    el.children.push(XmlNode::Element(start));

    let mut fmt = XmlElement::new("w:numFmt");
    fmt.set_attr("w:val", lvl.num_fmt.as_ooxml_str());
    el.children.push(XmlNode::Element(fmt));

    if let Some(r) = lvl.lvl_restart {
        let mut restart = XmlElement::new("w:lvlRestart");
        restart.set_attr("w:val", r.to_string());
        el.children.push(XmlNode::Element(restart));
    }
    if lvl.is_lgl {
        el.children
            .push(XmlNode::Element(XmlElement::new("w:isLgl")));
    }

    let mut text = XmlElement::new("w:lvlText");
    text.set_attr("w:val", lvl.lvl_text.clone());
    el.children.push(XmlNode::Element(text));

    if lvl.suff != LevelSuffix::Tab {
        let mut suff = XmlElement::new("w:suff");
        suff.set_attr(
            "w:val",
            match lvl.suff {
                LevelSuffix::Space => "space",
                LevelSuffix::Nothing => "nothing",
                LevelSuffix::Tab => "tab",
            },
        );
        el.children.push(XmlNode::Element(suff));
    }

    append_level_ppr_rpr(&mut el, lvl);
    el
}

fn append_level_ppr_rpr(el: &mut XmlElement, lvl: &NumLevel) {
    if lvl.indent_left.is_some() || lvl.indent_hanging.is_some() {
        let mut ppr = XmlElement::new("w:pPr");
        let mut ind = XmlElement::new("w:ind");
        if let Some(left) = lvl.indent_left {
            ind.set_attr("w:left", left.0.to_string());
        }
        if let Some(hang) = lvl.indent_hanging {
            ind.set_attr("w:hanging", hang.0.to_string());
        }
        ppr.children.push(XmlNode::Element(ind));
        el.children.push(XmlNode::Element(ppr));
    }
    if lvl.font_family.is_some() || lvl.color_hex.is_some() {
        let mut rpr = XmlElement::new("w:rPr");
        if let Some(font) = &lvl.font_family {
            let mut rf = XmlElement::new("w:rFonts");
            rf.set_attr("w:ascii", font.clone());
            rf.set_attr("w:hAnsi", font.clone());
            rpr.children.push(XmlNode::Element(rf));
        }
        if let Some(hex) = &lvl.color_hex {
            let mut col = XmlElement::new("w:color");
            col.set_attr("w:val", hex.clone());
            rpr.children.push(XmlNode::Element(col));
        }
        el.children.push(XmlNode::Element(rpr));
    }
}

/// Serializes a single `NumInstance` and its `w:lvlOverride` entries into `w:num`.
pub fn serialize_num_instance(inst: &NumInstance) -> XmlElement {
    let mut el = XmlElement::new("w:num");
    el.set_attr("w:numId", inst.num_id.to_string());

    let mut abs_ref = XmlElement::new("w:abstractNumId");
    abs_ref.set_attr("w:val", inst.abstract_num_id.to_string());
    el.children.push(XmlNode::Element(abs_ref));

    for ovr in inst.overrides.values() {
        let mut ovr_el = XmlElement::new("w:lvlOverride");
        ovr_el.set_attr("w:ilvl", ovr.ilvl.to_string());
        if let Some(start) = ovr.start_override {
            let mut s_el = XmlElement::new("w:startOverride");
            s_el.set_attr("w:val", start.to_string());
            ovr_el.children.push(XmlNode::Element(s_el));
        }
        if let Some(lvl_def) = &ovr.level_def_override {
            ovr_el
                .children
                .push(XmlNode::Element(serialize_num_level(lvl_def)));
        }
        el.children.push(XmlNode::Element(ovr_el));
    }
    el
}
