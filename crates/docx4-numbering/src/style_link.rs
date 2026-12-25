// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 §17.9.20 `numStyleLink` / §17.9.28 `styleLink` resolution and paragraph-style `numPr` inheritance.

use std::collections::{BTreeMap, HashSet};

use crate::{AbstractNum, LevelOverride, NumLevel, NumberingSheet};

/// Maximum hops permitted while traversing `numStyleLink` / `styleLink` chains.
pub const MAX_STYLE_LINK_DEPTH: usize = 32;

/// Diagnostic error returned when resolving linked numbering styles.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StyleLinkError {
    MissingNumInstance(i32),
    MissingAbstractNum(i32),
    MissingLinkedStyle(String),
    CycleDetected(Vec<String>),
    DepthLimitExceeded,
}

impl std::fmt::Display for StyleLinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNumInstance(id) => write!(f, "missing numbering instance numId={}", id),
            Self::MissingAbstractNum(id) => {
                write!(f, "missing abstract numbering abstractNumId={}", id)
            }
            Self::MissingLinkedStyle(s) => write!(f, "missing linked numbering style {}", s),
            Self::CycleDetected(chain) => {
                write!(f, "numbering style link cycle: {}", chain.join(" -> "))
            }
            Self::DepthLimitExceeded => write!(f, "numbering style link depth limit exceeded"),
        }
    }
}

impl std::error::Error for StyleLinkError {}

/// Binding between an ECMA-376 numbering style (`w:style w:type="numbering"`) and its `numId`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberingStyleBinding {
    pub style_id: String,
    pub num_id: i32,
}

/// Paragraph-style `w:pPr/w:numPr` reference for style-to-list inheritance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ParagraphNumRef {
    pub num_id: Option<i32>,
    pub ilvl: Option<u8>,
}

/// Resolved effective numbering target after walking `numStyleLink` and `lvlOverride` chains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLinkedAbstract<'a> {
    pub terminal_abstract: &'a AbstractNum,
    pub visited_styles: Vec<String>,
    pub effective_overrides: BTreeMap<u8, LevelOverride>,
}

/// Registry linking `styles.xml` numbering and paragraph styles to `NumberingSheet` definitions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NumberingStyleResolver {
    numbering_styles: BTreeMap<String, i32>,
    paragraph_style_nums: BTreeMap<String, ParagraphNumRef>,
    paragraph_style_parents: BTreeMap<String, String>,
}

impl NumberingStyleResolver {
    /// Creates an empty style-link resolver.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a `w:style w:type="numbering"` binding mapping `style_id -> num_id`.
    pub fn register_numbering_style(&mut self, style_id: impl Into<String>, num_id: i32) {
        self.numbering_styles.insert(style_id.into(), num_id);
    }

    /// Registers a paragraph style's `numPr` and optional `basedOn` parent style.
    pub fn register_paragraph_style(
        &mut self,
        style_id: impl Into<String>,
        based_on: Option<String>,
        num_ref: ParagraphNumRef,
    ) {
        let id = style_id.into();
        if let Some(parent) = based_on {
            self.paragraph_style_parents.insert(id.clone(), parent);
        }
        self.paragraph_style_nums.insert(id, num_ref);
    }

    /// Resolves effective `(num_id, ilvl)` combining paragraph direct `numPr` with its style chain.
    /// Per ECMA-376 §17.3.1.19, an explicit `numId == 0` suppresses inherited numbering.
    pub fn resolve_effective_paragraph_num(
        &self,
        style_id: Option<&str>,
        direct: ParagraphNumRef,
    ) -> Option<(i32, u8)> {
        let inherited = style_id
            .map(|sid| self.collect_inherited_para_num(sid))
            .unwrap_or_default();

        let num_id = direct.num_id.or(inherited.num_id)?;
        if num_id <= 0 {
            return None;
        }
        let ilvl = direct.ilvl.or(inherited.ilvl).unwrap_or(0).min(8);
        Some((num_id, ilvl))
    }

    /// Walks `num -> abstractNum -> numStyleLink -> numbering style -> num -> abstractNum`
    /// with cycle detection and collects merged `lvlOverride` maps from every hop.
    pub fn resolve_linked_abstract<'a>(
        &self,
        sheet: &'a NumberingSheet,
        num_id: i32,
    ) -> Result<ResolvedLinkedAbstract<'a>, StyleLinkError> {
        let mut cur_num_id = num_id;
        let mut visited_styles: Vec<String> = Vec::new();
        let mut visited_set: HashSet<String> = HashSet::new();
        let mut override_stack: Vec<&BTreeMap<u8, LevelOverride>> = Vec::new();

        for _ in 0..=MAX_STYLE_LINK_DEPTH {
            let inst = sheet
                .nums
                .get(&cur_num_id)
                .ok_or(StyleLinkError::MissingNumInstance(cur_num_id))?;
            override_stack.push(&inst.overrides);
            let abs = sheet
                .abstract_nums
                .get(&inst.abstract_num_id)
                .ok_or(StyleLinkError::MissingAbstractNum(inst.abstract_num_id))?;
            let Some(link_style) = abs.num_style_link.as_deref() else {
                return Ok(ResolvedLinkedAbstract {
                    terminal_abstract: abs,
                    visited_styles,
                    effective_overrides: merge_override_stack(&override_stack),
                });
            };
            if !visited_set.insert(link_style.to_string()) {
                visited_styles.push(link_style.to_string());
                return Err(StyleLinkError::CycleDetected(visited_styles));
            }
            visited_styles.push(link_style.to_string());
            cur_num_id = self
                .resolve_style_to_num_id(sheet, link_style)
                .ok_or_else(|| StyleLinkError::MissingLinkedStyle(link_style.to_string()))?;
        }
        Err(StyleLinkError::DepthLimitExceeded)
    }

    /// Resolves a single level definition and optional `startOverride` across `numStyleLink` chains.
    pub fn resolve_level_linked(
        &self,
        sheet: &NumberingSheet,
        num_id: i32,
        ilvl: u8,
    ) -> Result<Option<(NumLevel, Option<i32>)>, StyleLinkError> {
        if num_id <= 0 || ilvl >= 9 {
            return Ok(None);
        }
        let linked = self.resolve_linked_abstract(sheet, num_id)?;
        let ovr = linked.effective_overrides.get(&ilvl);
        let base_lvl = ovr
            .and_then(|o| o.level_def_override.clone())
            .or_else(|| linked.terminal_abstract.levels[ilvl as usize].clone());
        let start_ovr = ovr.and_then(|o| o.start_override);
        Ok(base_lvl.map(|l| (l, start_ovr)))
    }

    /// Validates all `num` entries in `sheet` for broken `abstractNumId` or cyclic `numStyleLink` chains.
    pub fn validate_sheet_links(&self, sheet: &NumberingSheet) -> Vec<(i32, StyleLinkError)> {
        let mut errors = Vec::new();
        for &num_id in sheet.nums.keys() {
            if let Err(err) = self.resolve_linked_abstract(sheet, num_id) {
                errors.push((num_id, err));
            }
        }
        errors
    }

    fn resolve_style_to_num_id(&self, sheet: &NumberingSheet, style_id: &str) -> Option<i32> {
        if let Some(&mapped) = self.numbering_styles.get(style_id) {
            return Some(mapped);
        }
        for abs in sheet.abstract_nums.values() {
            if abs.style_link.as_deref() == Some(style_id) {
                if let Some(inst) = sheet
                    .nums
                    .values()
                    .find(|n| n.abstract_num_id == abs.abstract_num_id)
                {
                    return Some(inst.num_id);
                }
            }
        }
        None
    }

    fn collect_inherited_para_num(&self, start_style: &str) -> ParagraphNumRef {
        let mut chain = Vec::new();
        let mut seen = HashSet::new();
        let mut cur = Some(start_style);
        while let Some(sid) = cur {
            if !seen.insert(sid) {
                break;
            }
            chain.push(sid);
            cur = self.paragraph_style_parents.get(sid).map(String::as_str);
        }
        let mut acc = ParagraphNumRef::default();
        for sid in chain.into_iter().rev() {
            if let Some(nr) = self.paragraph_style_nums.get(sid) {
                if nr.num_id.is_some() {
                    acc.num_id = nr.num_id;
                }
                if nr.ilvl.is_some() {
                    acc.ilvl = nr.ilvl;
                }
            }
        }
        acc
    }
}

fn merge_override_stack(stack: &[&BTreeMap<u8, LevelOverride>]) -> BTreeMap<u8, LevelOverride> {
    let mut merged: BTreeMap<u8, LevelOverride> = BTreeMap::new();
    for map in stack.iter().rev() {
        for (&ilvl, ovr) in *map {
            let entry = merged.entry(ilvl).or_insert_with(|| LevelOverride {
                ilvl,
                start_override: None,
                level_def_override: None,
            });
            if ovr.start_override.is_some() {
                entry.start_override = ovr.start_override;
            }
            if ovr.level_def_override.is_some() {
                entry.level_def_override = ovr.level_def_override.clone();
            }
        }
    }
    merged
}
