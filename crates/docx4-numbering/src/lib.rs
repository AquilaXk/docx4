// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `word/numbering.xml` multi-level list engine (ECMA-376 Part 1 §17.9).
//! Uses stack-allocated 9-level counter registers (`[i32; 9]` + `u16` active-level bitmasks)
//! with zero per-step counter heap allocations, supporting `abstractNum`, `num`, `lvlOverride`,
//! `startOverride`, `lvlRestart`, `isLgl`, `numStyleLink`/`styleLink`, full international
//! number formatters, programmatic builder, XML roundtrip serialization, and indentation resolution.

#![forbid(unsafe_code)]

mod builder;
mod formats;
#[doc(hidden)]
pub mod indent;
mod style_link;

pub use builder::{
    serialize_abstract_num, serialize_num_instance, serialize_num_level,
    serialize_numbering_sheet_to_element, serialize_numbering_sheet_xml, AbstractNumBuilder,
    NumInstanceBuilder, NumLevelBuilder, NumberingBuilder,
};
pub use formats::{format_number_value, NumFmt};
pub use indent::{
    resolve_list_indent, ListIndentInput, ListOutlineTracker, OutlineStep, ResolvedListIndent,
    DEFAULT_HANGING_INDENT_TWIP, DEFAULT_LEVEL_INDENT_STEP_TWIP, DEFAULT_TAB_GRID_TWIP,
};
pub use style_link::{
    NumberingStyleBinding, NumberingStyleResolver, ParagraphNumRef, ResolvedLinkedAbstract,
    StyleLinkError, MAX_STYLE_LINK_DEPTH,
};

use std::collections::BTreeMap;

use docx4_units::Twip;
use docx4_xml::{NamespaceRegistry, XmlDocument, XmlElement, XmlError, XmlLimits};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LevelSuffix {
    #[default]
    Tab,
    Space,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumLevel {
    pub ilvl: u8,
    pub start: i32,
    pub num_fmt: NumFmt,
    pub lvl_text: String,
    pub lvl_restart: Option<u8>,
    pub is_lgl: bool,
    pub suff: LevelSuffix,
    pub indent_left: Option<Twip>,
    pub indent_hanging: Option<Twip>,
    pub font_family: Option<String>,
    pub color_hex: Option<String>,
}

impl Default for NumLevel {
    fn default() -> Self {
        Self {
            ilvl: 0,
            start: 1,
            num_fmt: NumFmt::Decimal,
            lvl_text: "%1.".to_string(),
            lvl_restart: None,
            is_lgl: false,
            suff: LevelSuffix::Tab,
            indent_left: Some(Twip(720)),
            indent_hanging: Some(Twip(360)),
            font_family: None,
            color_hex: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbstractNum {
    pub abstract_num_id: i32,
    pub num_style_link: Option<String>,
    pub style_link: Option<String>,
    pub levels: [Option<NumLevel>; 9],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelOverride {
    pub ilvl: u8,
    pub start_override: Option<i32>,
    pub level_def_override: Option<NumLevel>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumInstance {
    pub num_id: i32,
    pub abstract_num_id: i32,
    pub overrides: BTreeMap<u8, LevelOverride>,
}

#[derive(Debug, Clone, Default)]
pub struct NumberingSheet {
    pub declaration: Option<String>,
    pub namespaces: NamespaceRegistry,
    pub abstract_nums: BTreeMap<i32, AbstractNum>,
    pub nums: BTreeMap<i32, NumInstance>,
    pub raw_root: Option<XmlElement>,
}

impl NumberingSheet {
    /// Parses `word/numbering.xml` bytes into a structured `NumberingSheet`.
    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let doc = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut sheet = Self {
            declaration: doc.declaration,
            namespaces: doc.root_namespaces,
            abstract_nums: BTreeMap::new(),
            nums: BTreeMap::new(),
            raw_root: Some(doc.root.clone()),
        };

        for c in doc.root.child_elements() {
            match c.local_name() {
                "abstractNum" => {
                    if let Some(abs) = parse_abstract_num(c) {
                        sheet.abstract_nums.insert(abs.abstract_num_id, abs);
                    }
                }
                "num" => {
                    if let Some(ni) = parse_num_instance(c) {
                        sheet.nums.insert(ni.num_id, ni);
                    }
                }
                _ => {}
            }
        }
        Ok(sheet)
    }

    /// Serializes `word/numbering.xml` from structured `abstract_nums` and `nums`,
    /// preserving root attributes, namespaces, and auxiliary elements (e.g. `w:numPicBullet`)
    /// from `raw_root` when present.
    pub fn serialize_xml(&self) -> Vec<u8> {
        if let Some(raw) = &self.raw_root {
            let mut root = XmlElement {
                qname: raw.qname.clone(),
                attrs: raw.attrs.clone(),
                children: Vec::new(),
            };
            // Preserve auxiliary non-abstractNum/non-num children (such as w:numPicBullet)
            for node in &raw.children {
                if let docx4_xml::XmlNode::Element(el) = node {
                    if el.local_name() != "abstractNum" && el.local_name() != "num" {
                        root.children.push(docx4_xml::XmlNode::Element(el.clone()));
                    }
                }
            }
            for abs in self.abstract_nums.values() {
                root.children
                    .push(docx4_xml::XmlNode::Element(serialize_abstract_num(abs)));
            }
            for inst in self.nums.values() {
                root.children
                    .push(docx4_xml::XmlNode::Element(serialize_num_instance(inst)));
            }
            docx4_xml::serialize_xml_document(&XmlDocument {
                declaration: self.declaration.clone().or_else(|| {
                    Some(
                        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string(),
                    )
                }),
                root_namespaces: self.namespaces.clone(),
                root,
            })
        } else {
            serialize_numbering_sheet_xml(self)
        }
    }

    /// Resolves `(NumLevel, startOverride)` for `(num_id, ilvl)`, following direct `styleLink` matches if needed.
    pub fn resolve_level(&self, num_id: i32, ilvl: u8) -> Option<(NumLevel, Option<i32>)> {
        if num_id <= 0 || ilvl >= 9 {
            return None;
        }
        let inst = self.nums.get(&num_id)?;
        let abs = self.resolve_abstract_direct(inst.abstract_num_id)?;
        let ovr = inst.overrides.get(&ilvl);
        let base_lvl = ovr
            .and_then(|o| o.level_def_override.clone())
            .or_else(|| abs.levels[ilvl as usize].clone())?;
        let start_ovr = ovr.and_then(|o| o.start_override);
        Some((base_lvl, start_ovr))
    }

    fn resolve_abstract_direct(&self, abstract_num_id: i32) -> Option<&AbstractNum> {
        let mut cur = self.abstract_nums.get(&abstract_num_id)?;
        for _ in 0..MAX_STYLE_LINK_DEPTH {
            let Some(link) = cur.num_style_link.as_deref() else {
                return Some(cur);
            };
            let next = self
                .abstract_nums
                .values()
                .find(|a| a.style_link.as_deref() == Some(link))?;
            if next.abstract_num_id == cur.abstract_num_id {
                return Some(cur);
            }
            cur = next;
        }
        Some(cur)
    }
}

/// Bit-packed 9-level stack register file for a single `numId` list sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ListRegister9 {
    counters: [i32; 9],
    initialized_mask: u16,
    last_ilvl: u8,
}

impl Default for ListRegister9 {
    fn default() -> Self {
        Self {
            counters: [1; 9],
            initialized_mask: 0,
            last_ilvl: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedListMarker {
    pub text: String,
    pub suffix: LevelSuffix,
    pub indent_left: Option<Twip>,
    pub indent_hanging: Option<Twip>,
    pub font_family: Option<String>,
    pub color_hex: Option<String>,
}

/// Stateful list numbering evaluator scanning document paragraphs in reading order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NumberingEvaluator {
    states: BTreeMap<i32, ListRegister9>,
}

impl NumberingEvaluator {
    /// Creates a fresh numbering evaluator with empty counter registers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets all tracked numbering instances back to uninitialized state.
    pub fn reset_all(&mut self) {
        self.states.clear();
    }

    /// Resets a single `num_id` counter register bank.
    pub fn reset_num(&mut self, num_id: i32) {
        self.states.remove(&num_id);
    }

    /// Returns a snapshot of current 9-level counter values for `num_id` if initialized.
    pub fn current_counters(&self, num_id: i32) -> Option<[i32; 9]> {
        self.states.get(&num_id).map(|r| r.counters)
    }

    /// Advances the counter registers for `(num_id, ilvl)` and formats the exact ECMA-376 list marker text.
    pub fn next_marker(
        &mut self,
        sheet: &NumberingSheet,
        num_id: i32,
        ilvl: u8,
    ) -> Option<ResolvedListMarker> {
        let clamped_lvl = ilvl.min(8);
        let (lvl_def, start_ovr) = sheet.resolve_level(num_id, clamped_lvl)?;
        let inst = sheet.nums.get(&num_id)?;
        let abs = sheet.resolve_abstract_direct(inst.abstract_num_id)?;

        self.advance_and_format(
            num_id,
            clamped_lvl,
            &lvl_def,
            start_ovr,
            abs,
            &inst.overrides,
        )
    }

    /// Advances counters using an explicit `NumberingStyleResolver` for full `numStyleLink` chains.
    pub fn next_marker_linked(
        &mut self,
        sheet: &NumberingSheet,
        resolver: &NumberingStyleResolver,
        num_id: i32,
        ilvl: u8,
    ) -> Result<Option<ResolvedListMarker>, StyleLinkError> {
        if num_id <= 0 {
            return Ok(None);
        }
        let clamped_lvl = ilvl.min(8);
        let linked = resolver.resolve_linked_abstract(sheet, num_id)?;
        let ovr = linked.effective_overrides.get(&clamped_lvl);
        let Some(lvl_def) = ovr
            .and_then(|o| o.level_def_override.clone())
            .or_else(|| linked.terminal_abstract.levels[clamped_lvl as usize].clone())
        else {
            return Ok(None);
        };
        let start_ovr = ovr.and_then(|o| o.start_override);
        Ok(self.advance_and_format(
            num_id,
            clamped_lvl,
            &lvl_def,
            start_ovr,
            linked.terminal_abstract,
            &linked.effective_overrides,
        ))
    }

    fn advance_and_format(
        &mut self,
        num_id: i32,
        clamped_lvl: u8,
        lvl_def: &NumLevel,
        start_ovr: Option<i32>,
        abs: &AbstractNum,
        overrides: &BTreeMap<u8, LevelOverride>,
    ) -> Option<ResolvedListMarker> {
        let reg = self.states.entry(num_id).or_default();
        reset_deeper_levels(reg, clamped_lvl, abs, overrides);
        init_ancestor_levels(reg, clamped_lvl, abs, overrides);

        let cur_bit = 1u16 << clamped_lvl;
        if (reg.initialized_mask & cur_bit) == 0 {
            reg.counters[clamped_lvl as usize] = start_ovr.unwrap_or(lvl_def.start);
            reg.initialized_mask |= cur_bit;
        } else if matches!(lvl_def.lvl_restart, Some(r) if r > clamped_lvl && reg.last_ilvl < clamped_lvl)
        {
            reg.counters[clamped_lvl as usize] = start_ovr.unwrap_or(lvl_def.start);
        } else {
            reg.counters[clamped_lvl as usize] += 1;
        }
        reg.last_ilvl = clamped_lvl;

        let formatted = match lvl_def.num_fmt {
            NumFmt::Bullet => normalize_bullet_glyph(&lvl_def.lvl_text),
            NumFmt::None => String::new(),
            _ => interpolate_lvl_text(&lvl_def.lvl_text, reg, abs, overrides, lvl_def.is_lgl),
        };

        Some(ResolvedListMarker {
            text: formatted,
            suffix: lvl_def.suff,
            indent_left: lvl_def.indent_left,
            indent_hanging: lvl_def.indent_hanging,
            font_family: lvl_def.font_family.clone(),
            color_hex: lvl_def.color_hex.clone(),
        })
    }
}

fn reset_deeper_levels(
    reg: &mut ListRegister9,
    clamped_lvl: u8,
    abs: &AbstractNum,
    overrides: &BTreeMap<u8, LevelOverride>,
) {
    let start = (clamped_lvl as usize) + 1;
    for (offset, level) in abs.levels[start..9].iter().enumerate() {
        let deeper = start + offset;
        let deeper_restart = overrides
            .get(&(deeper as u8))
            .and_then(|o| o.level_def_override.as_ref().and_then(|l| l.lvl_restart))
            .or_else(|| level.as_ref().and_then(|l| l.lvl_restart));
        let should_reset = match deeper_restart {
            Some(0) => false,
            Some(r) => clamped_lvl < r,
            None => true,
        };
        if should_reset {
            reg.initialized_mask &= !(1u16 << deeper);
        }
    }
}

fn init_ancestor_levels(
    reg: &mut ListRegister9,
    clamped_lvl: u8,
    abs: &AbstractNum,
    overrides: &BTreeMap<u8, LevelOverride>,
) {
    for anc in 0..(clamped_lvl as usize) {
        let bit = 1u16 << anc;
        if (reg.initialized_mask & bit) == 0 {
            let anc_start = overrides
                .get(&(anc as u8))
                .and_then(|o| o.start_override)
                .or_else(|| {
                    overrides
                        .get(&(anc as u8))
                        .and_then(|o| o.level_def_override.as_ref().map(|l| l.start))
                })
                .or_else(|| abs.levels[anc].as_ref().map(|l| l.start))
                .unwrap_or(1);
            reg.counters[anc] = anc_start;
            reg.initialized_mask |= bit;
        }
    }
}

fn interpolate_lvl_text(
    pattern: &str,
    reg: &ListRegister9,
    abs: &AbstractNum,
    overrides: &BTreeMap<u8, LevelOverride>,
    is_lgl: bool,
) -> String {
    let mut out = String::with_capacity(pattern.len() + 8);
    let mut chars = pattern.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            if let Some(&d) = chars.peek() {
                if ('1'..='9').contains(&d) {
                    chars.next();
                    let idx = (d as usize) - ('1' as usize);
                    let val = reg.counters[idx];
                    let fmt = if is_lgl {
                        NumFmt::Decimal
                    } else {
                        overrides
                            .get(&(idx as u8))
                            .and_then(|o| o.level_def_override.as_ref().map(|l| l.num_fmt))
                            .or_else(|| abs.levels[idx].as_ref().map(|l| l.num_fmt))
                            .unwrap_or(NumFmt::Decimal)
                    };
                    out.push_str(&format_number_value(val, fmt));
                    continue;
                }
            }
        }
        out.push(ch);
    }
    out
}

/// Maps Windows Symbol/Wingdings Private-Use-Area bullet code points (`U+F0B7`, `U+F0A7`, `U+F0D8`, `'o'`)
/// onto standard Unicode geometric bullets.
pub fn normalize_bullet_glyph(raw: &str) -> String {
    if raw.is_empty() {
        return "•".to_string();
    }
    let mut out = String::new();
    for ch in raw.chars() {
        let mapped = match ch as u32 {
            0xF0B7 | 0x2022 | 0xF06C => '•',
            0xF0A7 | 0xF06E | 0x25AA => '▪',
            0xF076 | 0xF0D8 | 0x25C6 => '◆',
            0xF0FC | 0x2713 => '✓',
            0x006F => '◦',
            u if (0xF000..=0xF0FF).contains(&u) => '•',
            _ => ch,
        };
        out.push(mapped);
    }
    out
}

fn parse_abstract_num(el: &XmlElement) -> Option<AbstractNum> {
    let id = el
        .attr("w:abstractNumId")
        .or_else(|| el.attr("abstractNumId"))?
        .parse::<i32>()
        .ok()?;
    let mut levels: [Option<NumLevel>; 9] = Default::default();
    let mut num_style_link = None;
    let mut style_link = None;

    for c in el.child_elements() {
        match c.local_name() {
            "numStyleLink" => num_style_link = c.attr("w:val").map(str::to_string),
            "styleLink" => style_link = c.attr("w:val").map(str::to_string),
            "lvl" => {
                if let Some(lvl) = parse_num_level(c) {
                    let slot = lvl.ilvl as usize;
                    if slot < 9 {
                        levels[slot] = Some(lvl);
                    }
                }
            }
            _ => {}
        }
    }

    Some(AbstractNum {
        abstract_num_id: id,
        num_style_link,
        style_link,
        levels,
    })
}

fn parse_num_level(el: &XmlElement) -> Option<NumLevel> {
    let ilvl = el
        .attr("w:ilvl")
        .or_else(|| el.attr("ilvl"))?
        .parse::<u8>()
        .ok()?;
    let mut lvl = NumLevel {
        ilvl,
        start: 1,
        num_fmt: NumFmt::Decimal,
        lvl_text: format!("%{}.", ilvl + 1),
        lvl_restart: None,
        is_lgl: false,
        suff: LevelSuffix::Tab,
        indent_left: None,
        indent_hanging: None,
        font_family: None,
        color_hex: None,
    };

    for c in el.child_elements() {
        apply_num_level_child(&mut lvl, c);
    }
    Some(lvl)
}

fn apply_num_level_child(lvl: &mut NumLevel, c: &XmlElement) {
    match c.local_name() {
        "start" => {
            if let Some(v) = c.attr("w:val").and_then(|s| s.parse::<i32>().ok()) {
                lvl.start = v;
            }
        }
        "numFmt" => {
            if let Some(v) = c.attr("w:val") {
                lvl.num_fmt = NumFmt::parse(v);
            }
        }
        "lvlText" => {
            if let Some(v) = c.attr("w:val") {
                lvl.lvl_text = v.to_string();
            }
        }
        "lvlRestart" => {
            lvl.lvl_restart = c.attr("w:val").and_then(|s| s.parse::<u8>().ok());
        }
        "isLgl" => {
            lvl.is_lgl = c
                .attr("w:val")
                .map(|v| !matches!(v, "0" | "false" | "off"))
                .unwrap_or(true);
        }
        "suff" => {
            lvl.suff = match c.attr("w:val") {
                Some("space") => LevelSuffix::Space,
                Some("nothing") => LevelSuffix::Nothing,
                _ => LevelSuffix::Tab,
            };
        }
        "pPr" => parse_level_ppr(lvl, c),
        "rPr" => parse_level_rpr(lvl, c),
        _ => {}
    }
}

fn parse_level_ppr(lvl: &mut NumLevel, ppr: &XmlElement) {
    for pc in ppr.child_elements() {
        if pc.local_name() == "ind" {
            lvl.indent_left = pc
                .attr("w:left")
                .or_else(|| pc.attr("w:start"))
                .and_then(|v| v.parse::<i32>().ok())
                .map(Twip);
            lvl.indent_hanging = pc
                .attr("w:hanging")
                .and_then(|v| v.parse::<i32>().ok())
                .map(Twip);
        }
    }
}

fn parse_level_rpr(lvl: &mut NumLevel, rpr: &XmlElement) {
    for rc in rpr.child_elements() {
        if rc.local_name() == "rFonts" {
            lvl.font_family = rc
                .attr("w:ascii")
                .or_else(|| rc.attr("w:hAnsi"))
                .map(str::to_string);
        } else if rc.local_name() == "color" {
            lvl.color_hex = rc
                .attr("w:val")
                .filter(|v| *v != "auto")
                .map(str::to_string);
        }
    }
}

fn parse_num_instance(el: &XmlElement) -> Option<NumInstance> {
    let num_id = el
        .attr("w:numId")
        .or_else(|| el.attr("numId"))?
        .parse::<i32>()
        .ok()?;
    let mut abstract_num_id = None;
    let mut overrides = BTreeMap::new();

    for c in el.child_elements() {
        match c.local_name() {
            "abstractNumId" => {
                abstract_num_id = c.attr("w:val").and_then(|v| v.parse::<i32>().ok());
            }
            "lvlOverride" => {
                if let Some(ovr) = parse_level_override(c) {
                    overrides.insert(ovr.ilvl, ovr);
                }
            }
            _ => {}
        }
    }

    Some(NumInstance {
        num_id,
        abstract_num_id: abstract_num_id?,
        overrides,
    })
}

fn parse_level_override(el: &XmlElement) -> Option<LevelOverride> {
    let ilvl = el.attr("w:ilvl").and_then(|v| v.parse::<u8>().ok())?;
    let mut start_override = None;
    let mut level_def_override = None;
    for oc in el.child_elements() {
        if oc.local_name() == "startOverride" {
            start_override = oc.attr("w:val").and_then(|v| v.parse::<i32>().ok());
        } else if oc.local_name() == "lvl" {
            level_def_override = parse_num_level(oc);
        }
    }
    Some(LevelOverride {
        ilvl,
        start_override,
        level_def_override,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multilevel_numbering_and_korean_ganada_formatters_match_ecma376() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="1">
    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="제%1조"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="ganada"/><w:lvlText w:val="%2."/><w:pPr><w:ind w:left="1080" w:hanging="360"/></w:pPr></w:lvl>
    <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="lowerRoman"/><w:lvlText w:val="%1.%2.%3)"/><w:isLgl/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="5"><w:abstractNumId w:val="1"/></w:num>
</w:numbering>"#
            .as_bytes();

        let sheet = NumberingSheet::parse_xml(xml, &XmlLimits::default()).unwrap();
        let mut eval = NumberingEvaluator::new();

        assert_eq!(eval.next_marker(&sheet, 5, 0).unwrap().text, "제1조");
        assert_eq!(eval.next_marker(&sheet, 5, 1).unwrap().text, "가.");
        assert_eq!(eval.next_marker(&sheet, 5, 1).unwrap().text, "나.");
        assert_eq!(eval.next_marker(&sheet, 5, 2).unwrap().text, "1.2.1)");
        assert_eq!(eval.next_marker(&sheet, 5, 0).unwrap().text, "제2조");
        assert_eq!(eval.next_marker(&sheet, 5, 1).unwrap().text, "가.");
        assert_eq!(format_number_value(27, NumFmt::UpperLetter), "AA");
        assert_eq!(format_number_value(28, NumFmt::UpperLetter), "BB");
    }

    #[test]
    fn lvl_restart_zero_suppresses_reset_and_explicit_level_honors_threshold() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="7">
    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlRestart w:val="0"/><w:lvlText w:val="%2)"/></w:lvl>
    <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlRestart w:val="1"/><w:lvlText w:val="%3."/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="9"><w:abstractNumId w:val="7"/></w:num>
</w:numbering>"#
            .as_bytes();
        let sheet = NumberingSheet::parse_xml(xml, &XmlLimits::default()).unwrap();
        let mut eval = NumberingEvaluator::new();
        assert_eq!(eval.next_marker(&sheet, 9, 0).unwrap().text, "1.");
        assert_eq!(eval.next_marker(&sheet, 9, 1).unwrap().text, "1)");
        assert_eq!(eval.next_marker(&sheet, 9, 2).unwrap().text, "a.");
        assert_eq!(eval.next_marker(&sheet, 9, 1).unwrap().text, "2)");
        assert_eq!(eval.next_marker(&sheet, 9, 2).unwrap().text, "b.");
        assert_eq!(eval.next_marker(&sheet, 9, 0).unwrap().text, "2.");
        assert_eq!(eval.next_marker(&sheet, 9, 1).unwrap().text, "3)");
        assert_eq!(eval.next_marker(&sheet, 9, 2).unwrap().text, "a.");
    }
}
