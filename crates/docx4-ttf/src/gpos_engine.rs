//! Complete OpenType `GPOS` Lookup Execution Engine supporting LookupTypes 1 through 9:
//! SinglePos (1), PairPos Fmt 1 & 2 (2), CursivePos (3), MarkToBase (4), MarkToLigature (5),
//! MarkToMark (6), ContextualPos (7), ChainingContextualPos (8), ExtensionPos (9),
//! plus legacy `kern` Format 0 & Format 2 fallback.

use std::collections::BTreeMap;

use crate::gpos::GlyphPosAdjust;
use crate::gsub_engine::{ChainContextRule, ContextRule, ShapedGlyphItem};
use crate::ot_layout::{
    collect_active_lookups, parse_ot_feature_list, parse_seq_lookup_records, BinReader,
    ClassDefTable, CoverageTable, FeatureTableRecord, GdefTable, GlyphCategory, ScriptList,
    SequenceLookupRecord, LOOKUP_FLAG_RTL, LOOKUP_FLAG_USE_MARK_FILTERING_SET,
    MAX_OT_RECURSION_DEPTH,
};

/// 2D anchor coordinate parsed from an OpenType `Anchor` Format 1, 2, or 3 subtable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AnchorPoint {
    pub x: i16,
    pub y: i16,
    pub contour_point: Option<u16>,
}

/// Entry and exit anchors for Cursive Attachment Positioning (LookupType 3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CursiveAnchors {
    pub entry: Option<AnchorPoint>,
    pub exit: Option<AnchorPoint>,
}

/// Mark record pairing a mark class ID with its anchor coordinate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarkRecord {
    pub mark_class: u16,
    pub anchor: AnchorPoint,
}

/// Extended glyph positioning result including cursive/mark attachment chaining.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PositionedGlyph {
    pub x_placement: i16,
    pub y_placement: i16,
    pub x_advance: i16,
    pub y_advance: i16,
    pub cursive_chain_delta: i16,
    pub attach_parent: Option<usize>,
}

impl PositionedGlyph {
    /// Converts to the crate's existing `GlyphPosAdjust` representation.
    #[inline]
    pub fn to_adjust(self) -> GlyphPosAdjust {
        GlyphPosAdjust {
            x_placement: self.x_placement,
            y_placement: self.y_placement,
            x_advance: self.x_advance,
            y_advance: self.y_advance,
        }
    }

    /// Accumulates a `GlyphPosAdjust` delta saturating safely.
    #[inline]
    pub(crate) fn add_value(&mut self, v: GlyphPosAdjust) {
        self.x_placement = self.x_placement.saturating_add(v.x_placement);
        self.y_placement = self.y_placement.saturating_add(v.y_placement);
        self.x_advance = self.x_advance.saturating_add(v.x_advance);
        self.y_advance = self.y_advance.saturating_add(v.y_advance);
    }
}

/// Complete GPOS subtable variants covering LookupTypes 1..8 (Type 9 resolved at parse).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GposEngineSubtable {
    SingleUniform {
        coverage: CoverageTable,
        value: GlyphPosAdjust,
    },
    SinglePerGlyph {
        coverage: CoverageTable,
        values: Vec<GlyphPosAdjust>,
    },
    PairGlyphs {
        coverage: CoverageTable,
        pair_sets: Vec<Vec<(u16, GlyphPosAdjust, GlyphPosAdjust)>>,
    },
    PairClasses {
        coverage: CoverageTable,
        class_def1: ClassDefTable,
        class_def2: ClassDefTable,
        class2_count: u16,
        matrix: Vec<(GlyphPosAdjust, GlyphPosAdjust)>,
    },
    Cursive {
        coverage: CoverageTable,
        records: Vec<CursiveAnchors>,
    },
    MarkToBase {
        mark_coverage: CoverageTable,
        base_coverage: CoverageTable,
        class_count: u16,
        marks: Vec<MarkRecord>,
        bases: Vec<Vec<Option<AnchorPoint>>>,
    },
    MarkToLigature {
        mark_coverage: CoverageTable,
        lig_coverage: CoverageTable,
        class_count: u16,
        marks: Vec<MarkRecord>,
        ligatures: Vec<Vec<Vec<Option<AnchorPoint>>>>,
    },
    MarkToMark {
        mark1_coverage: CoverageTable,
        mark2_coverage: CoverageTable,
        class_count: u16,
        marks1: Vec<MarkRecord>,
        marks2: Vec<Vec<Option<AnchorPoint>>>,
    },
    ContextFmt1 {
        coverage: CoverageTable,
        rule_sets: Vec<Vec<ContextRule>>,
    },
    ContextFmt2 {
        coverage: CoverageTable,
        class_def: ClassDefTable,
        class_sets: Vec<Vec<ContextRule>>,
    },
    ContextFmt3 {
        input_coverages: Vec<CoverageTable>,
        actions: Vec<SequenceLookupRecord>,
    },
    ChainFmt1 {
        coverage: CoverageTable,
        rule_sets: Vec<Vec<ChainContextRule>>,
    },
    ChainFmt2 {
        coverage: CoverageTable,
        backtrack_class_def: ClassDefTable,
        input_class_def: ClassDefTable,
        lookahead_class_def: ClassDefTable,
        class_sets: Vec<Vec<ChainContextRule>>,
    },
    ChainFmt3 {
        backtrack_coverages: Vec<CoverageTable>,
        input_coverages: Vec<CoverageTable>,
        lookahead_coverages: Vec<CoverageTable>,
        actions: Vec<SequenceLookupRecord>,
    },
}

/// Parsed GPOS Lookup table entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GposLookup {
    pub lookup_type: u16,
    pub lookup_flag: u16,
    pub mark_filtering_set: Option<u16>,
    pub subtables: Vec<GposEngineSubtable>,
}

/// Full OpenType GPOS execution engine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GposEngine {
    pub scripts: ScriptList,
    pub features: Vec<FeatureTableRecord>,
    pub lookups: Vec<GposLookup>,
}

impl GposEngine {
    /// Parses a binary OpenType `GPOS` table into an executable `GposEngine`.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let r = BinReader::new(bytes);
        if bytes.len() < 10 || r.u16_at(0)? != 1 {
            return None;
        }
        let script_off = r.u16_at(4)? as usize;
        let feat_off = r.u16_at(6)? as usize;
        let lookup_off = r.u16_at(8)? as usize;
        let scripts = ScriptList::parse(r, script_off)?;
        let features = parse_ot_feature_list(r, feat_off)?;
        let lookups = parse_gpos_lookups(r, lookup_off)?;
        Some(Self {
            scripts,
            features,
            lookups,
        })
    }

    /// Returns true if the GPOS table declares a `kern` feature.
    pub(crate) fn has_kern_feature(&self) -> bool {
        self.features.iter().any(|f| &f.tag == b"kern")
    }

    /// Executes enabled GPOS lookups over `glyphs` and returns per-glyph positioning results.
    pub fn position(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        script_tag: [u8; 4],
        lang_tag: [u8; 4],
        enabled_features: &[[u8; 4]],
        gdef: Option<&GdefTable>,
    ) -> Vec<PositionedGlyph> {
        let mut pos_out = vec![PositionedGlyph::default(); glyphs.len()];
        if glyphs.is_empty() || self.lookups.is_empty() {
            return pos_out;
        }
        let active = collect_active_lookups(
            &self.scripts,
            &self.features,
            script_tag,
            lang_tag,
            enabled_features,
        );
        for lidx in active {
            if let Some(lookup) = self.lookups.get(lidx as usize) {
                self.apply_lookup(glyphs, advances, &mut pos_out, lookup, gdef, 0);
            }
        }
        resolve_cursive_chains(&mut pos_out);
        pos_out
    }

    fn apply_lookup(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) {
        if depth > MAX_OT_RECURSION_DEPTH {
            return;
        }
        let mut idx = 0usize;
        while idx < glyphs.len() {
            if is_gpos_ignored(glyphs[idx].gid, lookup, gdef) {
                idx += 1;
                continue;
            }
            let step = self
                .try_apply_at(glyphs, advances, pos_out, idx, lookup, gdef, depth)
                .unwrap_or(1);
            idx += step.max(1);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_apply_at(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        for st in &lookup.subtables {
            let res = apply_basic_gpos_sub(glyphs, advances, pos_out, idx, st, lookup, gdef)
                .or_else(|| apply_mark_gpos_sub(glyphs, advances, pos_out, idx, st, gdef))
                .or_else(|| {
                    self.apply_context_gpos_sub(
                        glyphs, advances, pos_out, idx, st, lookup, gdef, depth,
                    )
                });
            if res.is_some() {
                return res;
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_context_gpos_sub(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        st: &GposEngineSubtable,
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        match st {
            GposEngineSubtable::ContextFmt1 {
                coverage,
                rule_sets,
            } => self.apply_ctx_fmt1(
                glyphs, advances, pos_out, idx, coverage, rule_sets, lookup, gdef, depth,
            ),
            GposEngineSubtable::ContextFmt2 {
                coverage,
                class_def,
                class_sets,
            } => self.apply_ctx_fmt2(
                glyphs, advances, pos_out, idx, coverage, class_def, class_sets, lookup, gdef,
                depth,
            ),
            GposEngineSubtable::ContextFmt3 {
                input_coverages,
                actions,
            } => self.apply_ctx_fmt3(
                glyphs,
                advances,
                pos_out,
                idx,
                input_coverages,
                actions,
                lookup,
                gdef,
                depth,
            ),
            _ => self.apply_chain_gpos_sub(glyphs, advances, pos_out, idx, st, lookup, gdef, depth),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_chain_gpos_sub(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        st: &GposEngineSubtable,
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        match st {
            GposEngineSubtable::ChainFmt1 {
                coverage,
                rule_sets,
            } => self.apply_chain_fmt1(
                glyphs, advances, pos_out, idx, coverage, rule_sets, lookup, gdef, depth,
            ),
            GposEngineSubtable::ChainFmt2 {
                coverage,
                backtrack_class_def,
                input_class_def,
                lookahead_class_def,
                class_sets,
            } => self.apply_chain_fmt2(
                glyphs,
                advances,
                pos_out,
                idx,
                coverage,
                backtrack_class_def,
                input_class_def,
                lookahead_class_def,
                class_sets,
                lookup,
                gdef,
                depth,
            ),
            GposEngineSubtable::ChainFmt3 {
                backtrack_coverages,
                input_coverages,
                lookahead_coverages,
                actions,
            } => self.apply_chain_fmt3(
                glyphs,
                advances,
                pos_out,
                idx,
                backtrack_coverages,
                input_coverages,
                lookahead_coverages,
                actions,
                lookup,
                gdef,
                depth,
            ),
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_nested(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        positions: &[usize],
        actions: &[SequenceLookupRecord],
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> usize {
        if depth >= MAX_OT_RECURSION_DEPTH || positions.is_empty() {
            return 1;
        }
        for act in actions {
            if let Some(&target_idx) = positions.get(act.sequence_index as usize) {
                if let Some(sub_lookup) = self.lookups.get(act.lookup_list_index as usize) {
                    let _ = self.try_apply_at(
                        glyphs,
                        advances,
                        pos_out,
                        target_idx,
                        sub_lookup,
                        gdef,
                        depth + 1,
                    );
                }
            }
        }
        positions[positions.len() - 1].saturating_sub(positions[0]) + 1
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_ctx_fmt1(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        cov: &CoverageTable,
        rule_sets: &[Vec<ContextRule>],
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        let ci = cov.get(glyphs[idx].gid)?;
        for rule in rule_sets.get(ci)? {
            if let Some(ps) = match_gpos_input_glyphs(glyphs, idx, &rule.input_tail, lookup, gdef) {
                return Some(self.exec_nested(
                    glyphs,
                    advances,
                    pos_out,
                    &ps,
                    &rule.actions,
                    gdef,
                    depth,
                ));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_ctx_fmt2(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        cov: &CoverageTable,
        cd: &ClassDefTable,
        class_sets: &[Vec<ContextRule>],
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        cov.get(glyphs[idx].gid)?;
        let cls = cd.class_of(glyphs[idx].gid) as usize;
        for rule in class_sets.get(cls)? {
            if let Some(ps) =
                match_gpos_input_classes(glyphs, idx, &rule.input_tail, cd, lookup, gdef)
            {
                return Some(self.exec_nested(
                    glyphs,
                    advances,
                    pos_out,
                    &ps,
                    &rule.actions,
                    gdef,
                    depth,
                ));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_ctx_fmt3(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        covs: &[CoverageTable],
        actions: &[SequenceLookupRecord],
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        let ps = match_gpos_input_covs(glyphs, idx, covs, lookup, gdef)?;
        Some(self.exec_nested(glyphs, advances, pos_out, &ps, actions, gdef, depth))
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_chain_fmt1(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        cov: &CoverageTable,
        rule_sets: &[Vec<ChainContextRule>],
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        let ci = cov.get(glyphs[idx].gid)?;
        for rule in rule_sets.get(ci)? {
            let Some(ps) = match_gpos_input_glyphs(glyphs, idx, &rule.input_tail, lookup, gdef)
            else {
                continue;
            };
            let last = *ps.last()?;
            let bt = match_gpos_bt_glyphs(glyphs, idx, &rule.backtrack, lookup, gdef);
            let la = match_gpos_la_glyphs(glyphs, last, &rule.lookahead, lookup, gdef);
            if bt && la {
                return Some(self.exec_nested(
                    glyphs,
                    advances,
                    pos_out,
                    &ps,
                    &rule.actions,
                    gdef,
                    depth,
                ));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_chain_fmt2(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        cov: &CoverageTable,
        bt_cd: &ClassDefTable,
        in_cd: &ClassDefTable,
        la_cd: &ClassDefTable,
        class_sets: &[Vec<ChainContextRule>],
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        cov.get(glyphs[idx].gid)?;
        let cls = in_cd.class_of(glyphs[idx].gid) as usize;
        for rule in class_sets.get(cls)? {
            let Some(ps) =
                match_gpos_input_classes(glyphs, idx, &rule.input_tail, in_cd, lookup, gdef)
            else {
                continue;
            };
            let last = *ps.last()?;
            let bt = match_gpos_bt_classes(glyphs, idx, &rule.backtrack, bt_cd, lookup, gdef);
            let la = match_gpos_la_classes(glyphs, last, &rule.lookahead, la_cd, lookup, gdef);
            if bt && la {
                return Some(self.exec_nested(
                    glyphs,
                    advances,
                    pos_out,
                    &ps,
                    &rule.actions,
                    gdef,
                    depth,
                ));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_chain_fmt3(
        &self,
        glyphs: &[ShapedGlyphItem],
        advances: &[u16],
        pos_out: &mut [PositionedGlyph],
        idx: usize,
        bt_covs: &[CoverageTable],
        in_covs: &[CoverageTable],
        la_covs: &[CoverageTable],
        actions: &[SequenceLookupRecord],
        lookup: &GposLookup,
        gdef: Option<&GdefTable>,
        depth: u8,
    ) -> Option<usize> {
        let ps = match_gpos_input_covs(glyphs, idx, in_covs, lookup, gdef)?;
        let last = *ps.last()?;
        if !match_gpos_bt_covs(glyphs, idx, bt_covs, lookup, gdef) {
            return None;
        }
        if !match_gpos_la_covs(glyphs, last, la_covs, lookup, gdef) {
            return None;
        }
        Some(self.exec_nested(glyphs, advances, pos_out, &ps, actions, gdef, depth))
    }
}

fn apply_basic_gpos_sub(
    glyphs: &[ShapedGlyphItem],
    advances: &[u16],
    pos_out: &mut [PositionedGlyph],
    idx: usize,
    st: &GposEngineSubtable,
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    match st {
        GposEngineSubtable::SingleUniform { coverage, value } => {
            coverage.get(glyphs[idx].gid).map(|_| {
                pos_out[idx].add_value(*value);
                1
            })
        }
        GposEngineSubtable::SinglePerGlyph { coverage, values } => {
            let ci = coverage.get(glyphs[idx].gid)?;
            pos_out[idx].add_value(*values.get(ci)?);
            Some(1)
        }
        GposEngineSubtable::PairGlyphs {
            coverage,
            pair_sets,
        } => apply_pair_glyphs(glyphs, pos_out, idx, coverage, pair_sets, lookup, gdef),
        GposEngineSubtable::PairClasses {
            coverage,
            class_def1,
            class_def2,
            class2_count,
            matrix,
        } => apply_pair_classes(
            glyphs,
            pos_out,
            idx,
            coverage,
            class_def1,
            class_def2,
            *class2_count,
            matrix,
            lookup,
            gdef,
        ),
        GposEngineSubtable::Cursive { coverage, records } => apply_cursive(
            glyphs, advances, pos_out, idx, coverage, records, lookup, gdef,
        ),
        _ => None,
    }
}

fn apply_mark_gpos_sub(
    glyphs: &[ShapedGlyphItem],
    advances: &[u16],
    pos_out: &mut [PositionedGlyph],
    idx: usize,
    st: &GposEngineSubtable,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    match st {
        GposEngineSubtable::MarkToBase {
            mark_coverage,
            base_coverage,
            marks,
            bases,
            ..
        } => apply_mark_to_base(
            glyphs,
            advances,
            pos_out,
            idx,
            mark_coverage,
            base_coverage,
            marks,
            bases,
            gdef,
        ),
        GposEngineSubtable::MarkToLigature {
            mark_coverage,
            lig_coverage,
            marks,
            ligatures,
            ..
        } => apply_mark_to_ligature(
            glyphs,
            advances,
            pos_out,
            idx,
            mark_coverage,
            lig_coverage,
            marks,
            ligatures,
            gdef,
        ),
        GposEngineSubtable::MarkToMark {
            mark1_coverage,
            mark2_coverage,
            marks1,
            marks2,
            ..
        } => apply_mark_to_mark(
            glyphs,
            pos_out,
            idx,
            mark1_coverage,
            mark2_coverage,
            marks1,
            marks2,
            gdef,
        ),
        _ => None,
    }
}

fn is_gpos_ignored(gid: u16, lookup: &GposLookup, gdef: Option<&GdefTable>) -> bool {
    match gdef {
        Some(g) => g.should_ignore_glyph(gid, lookup.lookup_flag, lookup.mark_filtering_set),
        None => false,
    }
}

fn next_active(
    glyphs: &[ShapedGlyphItem],
    mut i: usize,
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    while i < glyphs.len() {
        if !is_gpos_ignored(glyphs[i].gid, lookup, gdef) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn prev_active(
    glyphs: &[ShapedGlyphItem],
    mut i: usize,
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    while i > 0 {
        i -= 1;
        if !is_gpos_ignored(glyphs[i].gid, lookup, gdef) {
            return Some(i);
        }
    }
    None
}

fn apply_pair_glyphs(
    glyphs: &[ShapedGlyphItem],
    pos_out: &mut [PositionedGlyph],
    idx: usize,
    cov: &CoverageTable,
    pair_sets: &[Vec<(u16, GlyphPosAdjust, GlyphPosAdjust)>],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    let ci = cov.get(glyphs[idx].gid)?;
    let next = next_active(glyphs, idx + 1, lookup, gdef)?;
    let second_gid = glyphs[next].gid;
    let set = pair_sets.get(ci)?;
    let found = set.binary_search_by_key(&second_gid, |&(g, _, _)| g).ok()?;
    let (_, v1, v2) = set[found];
    pos_out[idx].add_value(v1);
    pos_out[next].add_value(v2);
    let has_v2 = v2 != GlyphPosAdjust::default();
    Some(if has_v2 { next - idx + 1 } else { 1 })
}

#[allow(clippy::too_many_arguments)]
fn apply_pair_classes(
    glyphs: &[ShapedGlyphItem],
    pos_out: &mut [PositionedGlyph],
    idx: usize,
    cov: &CoverageTable,
    cd1: &ClassDefTable,
    cd2: &ClassDefTable,
    c2_count: u16,
    matrix: &[(GlyphPosAdjust, GlyphPosAdjust)],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    cov.get(glyphs[idx].gid)?;
    let next = next_active(glyphs, idx + 1, lookup, gdef)?;
    let c1 = cd1.class_of(glyphs[idx].gid) as usize;
    let c2 = cd2.class_of(glyphs[next].gid) as usize;
    let cell = c1.checked_mul(c2_count as usize)?.checked_add(c2)?;
    let &(v1, v2) = matrix.get(cell)?;
    pos_out[idx].add_value(v1);
    pos_out[next].add_value(v2);
    let has_v2 = v2 != GlyphPosAdjust::default();
    Some(if has_v2 { next - idx + 1 } else { 1 })
}

#[allow(clippy::too_many_arguments)]
fn apply_cursive(
    glyphs: &[ShapedGlyphItem],
    advances: &[u16],
    pos_out: &mut [PositionedGlyph],
    idx: usize,
    cov: &CoverageTable,
    records: &[CursiveAnchors],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    let ci1 = cov.get(glyphs[idx].gid)?;
    let exit1 = records.get(ci1)?.exit?;
    let next = next_active(glyphs, idx + 1, lookup, gdef)?;
    let ci2 = cov.get(glyphs[next].gid)?;
    let entry2 = records.get(ci2)?.entry?;
    let rtl = (lookup.lookup_flag & LOOKUP_FLAG_RTL) != 0;
    let adv1 = advances.get(idx).copied().unwrap_or(0) as i32;
    let delta_y = exit1.y.saturating_sub(entry2.y);
    if rtl {
        pos_out[idx].cursive_chain_delta = delta_y;
        pos_out[idx].attach_parent = Some(next);
        let new_adv = (exit1.x as i32) - (entry2.x as i32);
        pos_out[next].x_advance = (new_adv - adv1).clamp(-16384, 16384) as i16;
    } else {
        pos_out[next].cursive_chain_delta = delta_y;
        pos_out[next].attach_parent = Some(idx);
        let dx = (exit1.x as i32) - adv1 - (entry2.x as i32);
        pos_out[idx].x_advance = pos_out[idx]
            .x_advance
            .saturating_add(dx.clamp(-16384, 16384) as i16);
    }
    Some(1)
}

fn resolve_cursive_chains(pos_out: &mut [PositionedGlyph]) {
    let len = pos_out.len();
    for i in 0..len {
        let mut total_y: i32 = 0;
        let mut cur = Some(i);
        let mut hops = 0usize;
        while let Some(c) = cur {
            if hops >= 32 || c >= len {
                break;
            }
            total_y += pos_out[c].cursive_chain_delta as i32;
            cur = pos_out[c].attach_parent;
            hops += 1;
        }
        if total_y != 0 {
            pos_out[i].y_placement = pos_out[i]
                .y_placement
                .saturating_add(total_y.clamp(-16384, 16384) as i16);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_mark_to_base(
    glyphs: &[ShapedGlyphItem],
    advances: &[u16],
    pos_out: &mut [PositionedGlyph],
    idx: usize,
    mark_cov: &CoverageTable,
    base_cov: &CoverageTable,
    marks: &[MarkRecord],
    bases: &[Vec<Option<AnchorPoint>>],
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    let mi = mark_cov.get(glyphs[idx].gid)?;
    let mark = *marks.get(mi)?;
    let base_idx = find_preceding_base(glyphs, idx, gdef)?;
    let bi = base_cov.get(glyphs[base_idx].gid)?;
    let base_anchor = (*bases.get(bi)?.get(mark.mark_class as usize)?)?;
    let base_adv = advances.get(base_idx).copied().unwrap_or(0) as i16;
    pos_out[idx].x_placement = base_anchor
        .x
        .saturating_sub(mark.anchor.x)
        .saturating_sub(base_adv);
    pos_out[idx].y_placement = base_anchor.y.saturating_sub(mark.anchor.y);
    Some(1)
}

#[allow(clippy::too_many_arguments)]
fn apply_mark_to_ligature(
    glyphs: &[ShapedGlyphItem],
    advances: &[u16],
    pos_out: &mut [PositionedGlyph],
    idx: usize,
    mark_cov: &CoverageTable,
    lig_cov: &CoverageTable,
    marks: &[MarkRecord],
    ligatures: &[Vec<Vec<Option<AnchorPoint>>>],
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    let mi = mark_cov.get(glyphs[idx].gid)?;
    let mark = *marks.get(mi)?;
    let lig_idx = find_preceding_ligature(glyphs, idx, gdef)?;
    let li = lig_cov.get(glyphs[lig_idx].gid)?;
    let components = ligatures.get(li)?;
    if components.is_empty() {
        return None;
    }
    let comp_idx = if glyphs[idx].lig_id != 0 && glyphs[idx].lig_id == glyphs[lig_idx].lig_id {
        (glyphs[idx].lig_comp as usize)
            .saturating_sub(1)
            .min(components.len() - 1)
    } else {
        components.len() - 1
    };
    let lig_anchor = (*components.get(comp_idx)?.get(mark.mark_class as usize)?)?;
    let lig_adv = advances.get(lig_idx).copied().unwrap_or(0) as i16;
    pos_out[idx].x_placement = lig_anchor
        .x
        .saturating_sub(mark.anchor.x)
        .saturating_sub(lig_adv);
    pos_out[idx].y_placement = lig_anchor.y.saturating_sub(mark.anchor.y);
    Some(1)
}

#[allow(clippy::too_many_arguments)]
fn apply_mark_to_mark(
    glyphs: &[ShapedGlyphItem],
    pos_out: &mut [PositionedGlyph],
    idx: usize,
    mark1_cov: &CoverageTable,
    mark2_cov: &CoverageTable,
    marks1: &[MarkRecord],
    marks2: &[Vec<Option<AnchorPoint>>],
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    let m1i = mark1_cov.get(glyphs[idx].gid)?;
    let mark1 = *marks1.get(m1i)?;
    let prev = idx.checked_sub(1)?;
    if let Some(g) = gdef {
        if g.glyph_category(glyphs[prev].gid) != GlyphCategory::Mark {
            return None;
        }
    }
    let m2i = mark2_cov.get(glyphs[prev].gid)?;
    let m2_anchor = (*marks2.get(m2i)?.get(mark1.mark_class as usize)?)?;
    pos_out[idx].x_placement = pos_out[prev]
        .x_placement
        .saturating_add(m2_anchor.x.saturating_sub(mark1.anchor.x));
    pos_out[idx].y_placement = pos_out[prev]
        .y_placement
        .saturating_add(m2_anchor.y.saturating_sub(mark1.anchor.y));
    Some(1)
}

fn find_preceding_base(
    glyphs: &[ShapedGlyphItem],
    mut idx: usize,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    while idx > 0 {
        idx -= 1;
        match gdef.map(|g| g.glyph_category(glyphs[idx].gid)) {
            Some(GlyphCategory::Mark) => continue,
            _ => return Some(idx),
        }
    }
    None
}

fn find_preceding_ligature(
    glyphs: &[ShapedGlyphItem],
    mut idx: usize,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    while idx > 0 {
        idx -= 1;
        match gdef.map(|g| g.glyph_category(glyphs[idx].gid)) {
            Some(GlyphCategory::Mark) => continue,
            Some(GlyphCategory::Ligature) | None => return Some(idx),
            _ => return None,
        }
    }
    None
}

fn match_gpos_input_glyphs(
    glyphs: &[ShapedGlyphItem],
    pos: usize,
    tail: &[u16],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<Vec<usize>> {
    let mut ps = Vec::with_capacity(tail.len() + 1);
    ps.push(pos);
    let mut cur = pos;
    for &g in tail {
        let next = next_active(glyphs, cur + 1, lookup, gdef)?;
        if glyphs[next].gid != g {
            return None;
        }
        ps.push(next);
        cur = next;
    }
    Some(ps)
}

fn match_gpos_input_classes(
    glyphs: &[ShapedGlyphItem],
    pos: usize,
    tail: &[u16],
    cd: &ClassDefTable,
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<Vec<usize>> {
    let mut ps = Vec::with_capacity(tail.len() + 1);
    ps.push(pos);
    let mut cur = pos;
    for &c in tail {
        let next = next_active(glyphs, cur + 1, lookup, gdef)?;
        if cd.class_of(glyphs[next].gid) != c {
            return None;
        }
        ps.push(next);
        cur = next;
    }
    Some(ps)
}

fn match_gpos_input_covs(
    glyphs: &[ShapedGlyphItem],
    pos: usize,
    covs: &[CoverageTable],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> Option<Vec<usize>> {
    if covs.is_empty() || !covs[0].contains(glyphs[pos].gid) {
        return None;
    }
    let mut ps = Vec::with_capacity(covs.len());
    ps.push(pos);
    let mut cur = pos;
    for cov in &covs[1..] {
        let next = next_active(glyphs, cur + 1, lookup, gdef)?;
        if !cov.contains(glyphs[next].gid) {
            return None;
        }
        ps.push(next);
        cur = next;
    }
    Some(ps)
}

fn match_gpos_bt_glyphs(
    glyphs: &[ShapedGlyphItem],
    pos: usize,
    bt: &[u16],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = pos;
    for &g in bt {
        let Some(p) = prev_active(glyphs, cur, lookup, gdef) else {
            return false;
        };
        if glyphs[p].gid != g {
            return false;
        }
        cur = p;
    }
    true
}

fn match_gpos_la_glyphs(
    glyphs: &[ShapedGlyphItem],
    last: usize,
    la: &[u16],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = last;
    for &g in la {
        let Some(n) = next_active(glyphs, cur + 1, lookup, gdef) else {
            return false;
        };
        if glyphs[n].gid != g {
            return false;
        }
        cur = n;
    }
    true
}

fn match_gpos_bt_classes(
    glyphs: &[ShapedGlyphItem],
    pos: usize,
    bt: &[u16],
    cd: &ClassDefTable,
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = pos;
    for &c in bt {
        let Some(p) = prev_active(glyphs, cur, lookup, gdef) else {
            return false;
        };
        if cd.class_of(glyphs[p].gid) != c {
            return false;
        }
        cur = p;
    }
    true
}

fn match_gpos_la_classes(
    glyphs: &[ShapedGlyphItem],
    last: usize,
    la: &[u16],
    cd: &ClassDefTable,
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = last;
    for &c in la {
        let Some(n) = next_active(glyphs, cur + 1, lookup, gdef) else {
            return false;
        };
        if cd.class_of(glyphs[n].gid) != c {
            return false;
        }
        cur = n;
    }
    true
}

fn match_gpos_bt_covs(
    glyphs: &[ShapedGlyphItem],
    pos: usize,
    covs: &[CoverageTable],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = pos;
    for cov in covs {
        let Some(p) = prev_active(glyphs, cur, lookup, gdef) else {
            return false;
        };
        if !cov.contains(glyphs[p].gid) {
            return false;
        }
        cur = p;
    }
    true
}

fn match_gpos_la_covs(
    glyphs: &[ShapedGlyphItem],
    last: usize,
    covs: &[CoverageTable],
    lookup: &GposLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = last;
    for cov in covs {
        let Some(n) = next_active(glyphs, cur + 1, lookup, gdef) else {
            return false;
        };
        if !cov.contains(glyphs[n].gid) {
            return false;
        }
        cur = n;
    }
    true
}

fn parse_gpos_lookups(r: BinReader<'_>, base: usize) -> Option<Vec<GposLookup>> {
    if base == 0 || base + 2 > r.len() {
        return Some(Vec::new());
    }
    let count = r.u16_at(base)? as usize;
    if base + 2 + count * 2 > r.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let l_off = base.checked_add(r.u16_at(base + 2 + i * 2)? as usize)?;
        out.push(parse_single_gpos_lookup(r, l_off).unwrap_or(GposLookup {
            lookup_type: 0,
            lookup_flag: 0,
            mark_filtering_set: None,
            subtables: Vec::new(),
        }));
    }
    Some(out)
}

fn parse_single_gpos_lookup(r: BinReader<'_>, l_off: usize) -> Option<GposLookup> {
    let l_type = r.u16_at(l_off)?;
    let l_flag = r.u16_at(l_off + 2)?;
    let sub_cnt = r.u16_at(l_off + 4)? as usize;
    let mfs_pos = l_off + 6 + sub_cnt * 2;
    if mfs_pos > r.len() {
        return None;
    }
    let mark_filtering_set = if (l_flag & LOOKUP_FLAG_USE_MARK_FILTERING_SET) != 0 {
        r.u16_at(mfs_pos)
    } else {
        None
    };
    let mut eff_type = l_type;
    let mut subtables = Vec::with_capacity(sub_cnt);
    for s in 0..sub_cnt {
        let mut st_off = l_off.checked_add(r.u16_at(l_off + 6 + s * 2)? as usize)?;
        let mut st_type = l_type;
        if st_type == 9 && r.u16_at(st_off) == Some(1) {
            st_type = r.u16_at(st_off + 2)?;
            st_off = st_off.checked_add(r.u32_at(st_off + 4)? as usize)?;
            eff_type = st_type;
        }
        if let Some(st) = parse_gpos_subtable(r, st_off, st_type) {
            subtables.push(st);
        }
    }
    Some(GposLookup {
        lookup_type: eff_type,
        lookup_flag: l_flag,
        mark_filtering_set,
        subtables,
    })
}

fn parse_value_record(r: BinReader<'_>, off: usize, vf: u16) -> Option<(GlyphPosAdjust, usize)> {
    let mut cur = off;
    let mut adj = GlyphPosAdjust::default();
    if (vf & 0x0001) != 0 {
        adj.x_placement = r.i16_at(cur)?;
        cur += 2;
    }
    if (vf & 0x0002) != 0 {
        adj.y_placement = r.i16_at(cur)?;
        cur += 2;
    }
    if (vf & 0x0004) != 0 {
        adj.x_advance = r.i16_at(cur)?;
        cur += 2;
    }
    if (vf & 0x0008) != 0 {
        adj.y_advance = r.i16_at(cur)?;
        cur += 2;
    }
    let device_fields = (vf >> 4).count_ones() as usize;
    cur = cur.checked_add(device_fields * 2)?;
    if cur > r.len() {
        return None;
    }
    Some((adj, cur - off))
}

fn parse_anchor(r: BinReader<'_>, off: usize) -> Option<AnchorPoint> {
    let fmt = r.u16_at(off)?;
    if !(1..=3).contains(&fmt) {
        return None;
    }
    let x = r.i16_at(off + 2)?;
    let y = r.i16_at(off + 4)?;
    let contour_point = if fmt == 2 { r.u16_at(off + 6) } else { None };
    Some(AnchorPoint {
        x,
        y,
        contour_point,
    })
}

fn parse_gpos_subtable(r: BinReader<'_>, off: usize, l_type: u16) -> Option<GposEngineSubtable> {
    let fmt = r.u16_at(off)?;
    match (l_type, fmt) {
        (1, 1) => parse_single_pos_fmt1(r, off),
        (1, 2) => parse_single_pos_fmt2(r, off),
        (2, 1) => parse_pair_pos_fmt1(r, off),
        (2, 2) => parse_pair_pos_fmt2(r, off),
        (3, 1) => parse_cursive_pos(r, off),
        (4, 1) => parse_mark_to_base_pos(r, off),
        (5, 1) => parse_mark_to_lig_pos(r, off),
        (6, 1) => parse_mark_to_mark_pos(r, off),
        (7, 1) => parse_gpos_ctx_fmt1(r, off),
        (7, 2) => parse_gpos_ctx_fmt2(r, off),
        (7, 3) => parse_gpos_ctx_fmt3(r, off),
        (8, 1) => parse_gpos_chain_fmt1(r, off),
        (8, 2) => parse_gpos_chain_fmt2(r, off),
        (8, 3) => parse_gpos_chain_fmt3(r, off),
        _ => None,
    }
}

fn parse_single_pos_fmt1(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let vf = r.u16_at(off + 4)?;
    let (value, _) = parse_value_record(r, off + 6, vf)?;
    Some(GposEngineSubtable::SingleUniform { coverage, value })
}

fn parse_single_pos_fmt2(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let vf = r.u16_at(off + 4)?;
    let cnt = r.u16_at(off + 6)? as usize;
    let mut values = Vec::with_capacity(cnt);
    let mut cur = off + 8;
    for _ in 0..cnt {
        let (v, step) = parse_value_record(r, cur, vf)?;
        values.push(v);
        cur += step;
    }
    Some(GposEngineSubtable::SinglePerGlyph { coverage, values })
}

fn parse_pair_pos_fmt1(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let vf1 = r.u16_at(off + 4)?;
    let vf2 = r.u16_at(off + 6)?;
    let set_cnt = r.u16_at(off + 8)? as usize;
    let mut pair_sets = Vec::with_capacity(set_cnt);
    for i in 0..set_cnt {
        let ps_off = off.checked_add(r.u16_at(off + 10 + i * 2)? as usize)?;
        let p_cnt = r.u16_at(ps_off)? as usize;
        let mut set = Vec::with_capacity(p_cnt);
        let mut cur = ps_off + 2;
        for _ in 0..p_cnt {
            let g2 = r.u16_at(cur)?;
            let (v1, s1) = parse_value_record(r, cur + 2, vf1)?;
            let (v2, s2) = parse_value_record(r, cur + 2 + s1, vf2)?;
            set.push((g2, v1, v2));
            cur += 2 + s1 + s2;
        }
        set.sort_by_key(|&(g, _, _)| g);
        pair_sets.push(set);
    }
    Some(GposEngineSubtable::PairGlyphs {
        coverage,
        pair_sets,
    })
}

fn parse_pair_pos_fmt2(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let vf1 = r.u16_at(off + 4)?;
    let vf2 = r.u16_at(off + 6)?;
    let class_def1 = ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 8)? as usize)?)?;
    let class_def2 = ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 10)? as usize)?)?;
    let c1_cnt = r.u16_at(off + 12)? as usize;
    let c2_cnt = r.u16_at(off + 14)? as usize;
    let total = c1_cnt.checked_mul(c2_cnt)?;
    if total > 65_536 {
        return None;
    }
    let mut matrix = Vec::with_capacity(total);
    let mut cur = off + 16;
    for _ in 0..total {
        let (v1, s1) = parse_value_record(r, cur, vf1)?;
        let (v2, s2) = parse_value_record(r, cur + s1, vf2)?;
        matrix.push((v1, v2));
        cur += s1 + s2;
    }
    Some(GposEngineSubtable::PairClasses {
        coverage,
        class_def1,
        class_def2,
        class2_count: c2_cnt as u16,
        matrix,
    })
}

fn parse_cursive_pos(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let count = r.u16_at(off + 4)? as usize;
    let mut records = Vec::with_capacity(count);
    for i in 0..count {
        let p = off + 6 + i * 4;
        let e_rel = r.u16_at(p)? as usize;
        let x_rel = r.u16_at(p + 2)? as usize;
        let entry = if e_rel != 0 {
            parse_anchor(r, off.checked_add(e_rel)?)
        } else {
            None
        };
        let exit = if x_rel != 0 {
            parse_anchor(r, off.checked_add(x_rel)?)
        } else {
            None
        };
        records.push(CursiveAnchors { entry, exit });
    }
    Some(GposEngineSubtable::Cursive { coverage, records })
}

fn parse_mark_array(r: BinReader<'_>, base: usize) -> Option<Vec<MarkRecord>> {
    let cnt = r.u16_at(base)? as usize;
    let mut out = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let p = base + 2 + i * 4;
        let mark_class = r.u16_at(p)?;
        let a_rel = r.u16_at(p + 2)? as usize;
        let anchor = parse_anchor(r, base.checked_add(a_rel)?)?;
        out.push(MarkRecord { mark_class, anchor });
    }
    Some(out)
}

fn parse_anchor_matrix(
    r: BinReader<'_>,
    base: usize,
    class_count: usize,
) -> Option<Vec<Vec<Option<AnchorPoint>>>> {
    let row_cnt = r.u16_at(base)? as usize;
    let mut rows = Vec::with_capacity(row_cnt);
    for row in 0..row_cnt {
        let mut anchors = Vec::with_capacity(class_count);
        for cls in 0..class_count {
            let rel = r.u16_at(base + 2 + (row * class_count + cls) * 2)? as usize;
            let a = if rel != 0 {
                parse_anchor(r, base.checked_add(rel)?)
            } else {
                None
            };
            anchors.push(a);
        }
        rows.push(anchors);
    }
    Some(rows)
}

fn parse_mark_to_base_pos(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let mark_coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let base_coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 4)? as usize)?)?;
    let class_count = r.u16_at(off + 6)?;
    let marks = parse_mark_array(r, off.checked_add(r.u16_at(off + 8)? as usize)?)?;
    let bases = parse_anchor_matrix(
        r,
        off.checked_add(r.u16_at(off + 10)? as usize)?,
        class_count as usize,
    )?;
    Some(GposEngineSubtable::MarkToBase {
        mark_coverage,
        base_coverage,
        class_count,
        marks,
        bases,
    })
}

fn parse_mark_to_lig_pos(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let mark_coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let lig_coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 4)? as usize)?)?;
    let class_count = r.u16_at(off + 6)?;
    let marks = parse_mark_array(r, off.checked_add(r.u16_at(off + 8)? as usize)?)?;
    let lig_arr_off = off.checked_add(r.u16_at(off + 10)? as usize)?;
    let lig_cnt = r.u16_at(lig_arr_off)? as usize;
    let mut ligatures = Vec::with_capacity(lig_cnt);
    for i in 0..lig_cnt {
        let la_off = lig_arr_off.checked_add(r.u16_at(lig_arr_off + 2 + i * 2)? as usize)?;
        ligatures.push(parse_anchor_matrix(r, la_off, class_count as usize)?);
    }
    Some(GposEngineSubtable::MarkToLigature {
        mark_coverage,
        lig_coverage,
        class_count,
        marks,
        ligatures,
    })
}

fn parse_mark_to_mark_pos(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let mark1_coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let mark2_coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 4)? as usize)?)?;
    let class_count = r.u16_at(off + 6)?;
    let marks1 = parse_mark_array(r, off.checked_add(r.u16_at(off + 8)? as usize)?)?;
    let marks2 = parse_anchor_matrix(
        r,
        off.checked_add(r.u16_at(off + 10)? as usize)?,
        class_count as usize,
    )?;
    Some(GposEngineSubtable::MarkToMark {
        mark1_coverage,
        mark2_coverage,
        class_count,
        marks1,
        marks2,
    })
}

fn parse_gpos_ctx_fmt1(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let cnt = r.u16_at(off + 4)? as usize;
    let rule_sets = parse_ctx_sets(r, off, off + 6, cnt)?;
    Some(GposEngineSubtable::ContextFmt1 {
        coverage,
        rule_sets,
    })
}

fn parse_gpos_ctx_fmt2(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let class_def = ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 4)? as usize)?)?;
    let cnt = r.u16_at(off + 6)? as usize;
    let class_sets = parse_ctx_sets(r, off, off + 8, cnt)?;
    Some(GposEngineSubtable::ContextFmt2 {
        coverage,
        class_def,
        class_sets,
    })
}

fn parse_gpos_ctx_fmt3(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let g_cnt = r.u16_at(off + 2)? as usize;
    let a_cnt = r.u16_at(off + 4)? as usize;
    let input_coverages = parse_cov_list(r, off, off + 6, g_cnt)?;
    let actions = parse_seq_lookup_records(r, off + 6 + g_cnt * 2, a_cnt)?;
    Some(GposEngineSubtable::ContextFmt3 {
        input_coverages,
        actions,
    })
}

fn parse_gpos_chain_fmt1(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let cnt = r.u16_at(off + 4)? as usize;
    let rule_sets = parse_chain_sets(r, off, off + 6, cnt)?;
    Some(GposEngineSubtable::ChainFmt1 {
        coverage,
        rule_sets,
    })
}

fn parse_gpos_chain_fmt2(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let backtrack_class_def =
        ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 4)? as usize)?)?;
    let input_class_def = ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 6)? as usize)?)?;
    let lookahead_class_def =
        ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 8)? as usize)?)?;
    let cnt = r.u16_at(off + 10)? as usize;
    let class_sets = parse_chain_sets(r, off, off + 12, cnt)?;
    Some(GposEngineSubtable::ChainFmt2 {
        coverage,
        backtrack_class_def,
        input_class_def,
        lookahead_class_def,
        class_sets,
    })
}

fn parse_gpos_chain_fmt3(r: BinReader<'_>, off: usize) -> Option<GposEngineSubtable> {
    let bt_cnt = r.u16_at(off + 2)? as usize;
    let backtrack_coverages = parse_cov_list(r, off, off + 4, bt_cnt)?;
    let p_in = off + 4 + bt_cnt * 2;
    let in_cnt = r.u16_at(p_in)? as usize;
    let input_coverages = parse_cov_list(r, off, p_in + 2, in_cnt)?;
    let p_la = p_in + 2 + in_cnt * 2;
    let la_cnt = r.u16_at(p_la)? as usize;
    let lookahead_coverages = parse_cov_list(r, off, p_la + 2, la_cnt)?;
    let p_act = p_la + 2 + la_cnt * 2;
    let a_cnt = r.u16_at(p_act)? as usize;
    let actions = parse_seq_lookup_records(r, p_act + 2, a_cnt)?;
    Some(GposEngineSubtable::ChainFmt3 {
        backtrack_coverages,
        input_coverages,
        lookahead_coverages,
        actions,
    })
}

fn parse_ctx_sets(
    r: BinReader<'_>,
    base: usize,
    arr_off: usize,
    cnt: usize,
) -> Option<Vec<Vec<ContextRule>>> {
    let mut sets = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let rel = r.u16_at(arr_off + i * 2)? as usize;
        if rel == 0 {
            sets.push(Vec::new());
            continue;
        }
        let s_off = base.checked_add(rel)?;
        let r_cnt = r.u16_at(s_off)? as usize;
        let mut rules = Vec::with_capacity(r_cnt);
        for k in 0..r_cnt {
            let r_off = s_off.checked_add(r.u16_at(s_off + 2 + k * 2)? as usize)?;
            let tail_len = (r.u16_at(r_off)? as usize).saturating_sub(1);
            let a_cnt = r.u16_at(r_off + 2)? as usize;
            let mut input_tail = Vec::with_capacity(tail_len);
            for t in 0..tail_len {
                input_tail.push(r.u16_at(r_off + 4 + t * 2)?);
            }
            let actions = parse_seq_lookup_records(r, r_off + 4 + tail_len * 2, a_cnt)?;
            rules.push(ContextRule {
                input_tail,
                actions,
            });
        }
        sets.push(rules);
    }
    Some(sets)
}

fn parse_chain_sets(
    r: BinReader<'_>,
    base: usize,
    arr_off: usize,
    cnt: usize,
) -> Option<Vec<Vec<ChainContextRule>>> {
    let mut sets = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let rel = r.u16_at(arr_off + i * 2)? as usize;
        if rel == 0 {
            sets.push(Vec::new());
            continue;
        }
        let s_off = base.checked_add(rel)?;
        let r_cnt = r.u16_at(s_off)? as usize;
        let mut rules = Vec::with_capacity(r_cnt);
        for k in 0..r_cnt {
            let ro = s_off.checked_add(r.u16_at(s_off + 2 + k * 2)? as usize)?;
            let bt_cnt = r.u16_at(ro)? as usize;
            let backtrack = read_u16_slice(r, ro + 2, bt_cnt)?;
            let pi = ro + 2 + bt_cnt * 2;
            let in_cnt = (r.u16_at(pi)? as usize).saturating_sub(1);
            let input_tail = read_u16_slice(r, pi + 2, in_cnt)?;
            let pl = pi + 2 + in_cnt * 2;
            let la_cnt = r.u16_at(pl)? as usize;
            let lookahead = read_u16_slice(r, pl + 2, la_cnt)?;
            let pa = pl + 2 + la_cnt * 2;
            let a_cnt = r.u16_at(pa)? as usize;
            let actions = parse_seq_lookup_records(r, pa + 2, a_cnt)?;
            rules.push(ChainContextRule {
                backtrack,
                input_tail,
                lookahead,
                actions,
            });
        }
        sets.push(rules);
    }
    Some(sets)
}

fn parse_cov_list(
    r: BinReader<'_>,
    base: usize,
    arr_off: usize,
    cnt: usize,
) -> Option<Vec<CoverageTable>> {
    let mut out = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let c_off = base.checked_add(r.u16_at(arr_off + i * 2)? as usize)?;
        out.push(CoverageTable::parse(r, c_off)?);
    }
    Some(out)
}

fn read_u16_slice(r: BinReader<'_>, off: usize, cnt: usize) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(cnt);
    for i in 0..cnt {
        out.push(r.u16_at(off + i * 2)?);
    }
    Some(out)
}

/// Legacy TrueType `kern` Format 2 2D class-kerning subtable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KernFormat2Subtable {
    pub left_classes: BTreeMap<u16, u16>,
    pub right_classes: BTreeMap<u16, u16>,
    pub row_width: u16,
    pub array_bytes: Vec<u8>,
    pub array_base_offset: u16,
}

impl KernFormat2Subtable {
    /// Looks up a horizontal kerning value in Format 2 class array.
    pub fn lookup(&self, left: u16, right: u16) -> i16 {
        let l_off = self.left_classes.get(&left).copied().unwrap_or(0) as usize;
        let r_off = self.right_classes.get(&right).copied().unwrap_or(0) as usize;
        let abs_off = l_off.saturating_add(r_off);
        let rel = match abs_off.checked_sub(self.array_base_offset as usize) {
            Some(v) => v,
            None => return 0,
        };
        if rel + 2 > self.array_bytes.len() {
            return 0;
        }
        i16::from_be_bytes([self.array_bytes[rel], self.array_bytes[rel + 1]])
    }
}

/// Extended legacy `kern` parser supporting both Format 0 (sorted pairs) and Format 2 (class 2D matrix).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FullKernTable {
    pub fmt0_pairs: BTreeMap<(u16, u16), i16>,
    pub fmt2_tables: Vec<KernFormat2Subtable>,
}

impl FullKernTable {
    /// Parses an OpenType/Apple `kern` table with Format 0 and Format 2 subtables.
    pub fn parse(data: &[u8]) -> Option<Self> {
        let r = BinReader::new(data);
        let ver = r.u16_at(0)?;
        let (n_tables, mut off, apple_fmt) = if ver == 0 {
            (r.u16_at(2)? as usize, 4usize, false)
        } else {
            (r.u32_at(4)? as usize, 8usize, true)
        };
        let mut fmt0_pairs = BTreeMap::new();
        let mut fmt2_tables = Vec::new();
        for _ in 0..n_tables {
            let (sub_len, fmt, horiz, body_off) = parse_kern_sub_hdr(r, off, apple_fmt)?;
            if horiz && fmt == 0 {
                parse_kern_fmt0_body(r, body_off, &mut fmt0_pairs);
            } else if horiz && fmt == 2 {
                if let Some(f2) = parse_kern_fmt2_body(r, off, body_off, sub_len) {
                    fmt2_tables.push(f2);
                }
            }
            if sub_len == 0 {
                break;
            }
            off = off.checked_add(sub_len)?;
        }
        Some(Self {
            fmt0_pairs,
            fmt2_tables,
        })
    }

    /// Evaluates horizontal kerning adjustment for `(left, right)` across all subtables.
    pub fn kern_pair(&self, left: u16, right: u16) -> i16 {
        let mut sum: i32 = self.fmt0_pairs.get(&(left, right)).copied().unwrap_or(0) as i32;
        for f2 in &self.fmt2_tables {
            sum += f2.lookup(left, right) as i32;
        }
        sum.clamp(-16384, 16384) as i16
    }

    /// Applies kerning across a glyph sequence into `PositionedGlyph` advances.
    pub(crate) fn apply_to_positions(
        &self,
        glyphs: &[ShapedGlyphItem],
        pos: &mut [PositionedGlyph],
    ) {
        if glyphs.len() < 2 || pos.len() < glyphs.len() {
            return;
        }
        for i in 0..glyphs.len() - 1 {
            let k = self.kern_pair(glyphs[i].gid, glyphs[i + 1].gid);
            if k != 0 {
                pos[i].x_advance = pos[i].x_advance.saturating_add(k);
            }
        }
    }
}

fn parse_kern_sub_hdr(
    r: BinReader<'_>,
    off: usize,
    apple_fmt: bool,
) -> Option<(usize, u8, bool, usize)> {
    if apple_fmt {
        let len = r.u32_at(off)? as usize;
        let cov = r.u16_at(off + 4)?;
        let fmt = (cov & 0x00FF) as u8;
        let horiz = (cov & 0x8000) == 0;
        Some((len, fmt, horiz, off + 8))
    } else {
        let len = r.u16_at(off + 2)? as usize;
        let cov = r.u16_at(off + 4)?;
        let fmt = (cov >> 8) as u8;
        let horiz = (cov & 0x0001) != 0;
        Some((len, fmt, horiz, off + 6))
    }
}

fn parse_kern_fmt0_body(r: BinReader<'_>, body_off: usize, out: &mut BTreeMap<(u16, u16), i16>) {
    let n_pairs = match r.u16_at(body_off) {
        Some(v) => v as usize,
        None => return,
    };
    let mut p = body_off + 8;
    for _ in 0..n_pairs {
        let (Some(l), Some(rg), Some(val)) = (r.u16_at(p), r.u16_at(p + 2), r.i16_at(p + 4)) else {
            break;
        };
        out.insert((l, rg), val);
        p += 6;
    }
}

fn parse_kern_fmt2_body(
    r: BinReader<'_>,
    sub_start: usize,
    body_off: usize,
    sub_len: usize,
) -> Option<KernFormat2Subtable> {
    let row_width = r.u16_at(body_off)?;
    let left_off = sub_start.checked_add(r.u16_at(body_off + 2)? as usize)?;
    let right_off = sub_start.checked_add(r.u16_at(body_off + 4)? as usize)?;
    let array_rel = r.u16_at(body_off + 6)?;
    let array_abs = sub_start.checked_add(array_rel as usize)?;
    let sub_end = sub_start.checked_add(sub_len)?.min(r.len());
    if array_abs > sub_end {
        return None;
    }
    let left_classes = parse_kern_fmt2_class_table(r, left_off)?;
    let right_classes = parse_kern_fmt2_class_table(r, right_off)?;
    let array_bytes = r.slice_at(array_abs, sub_end - array_abs)?.to_vec();
    Some(KernFormat2Subtable {
        left_classes,
        right_classes,
        row_width,
        array_bytes,
        array_base_offset: array_rel,
    })
}

fn parse_kern_fmt2_class_table(r: BinReader<'_>, off: usize) -> Option<BTreeMap<u16, u16>> {
    let first_gid = r.u16_at(off)?;
    let n_glyphs = r.u16_at(off + 2)? as usize;
    let mut map = BTreeMap::new();
    for i in 0..n_glyphs {
        let v = r.u16_at(off + 4 + i * 2)?;
        map.insert(first_gid.saturating_add(i as u16), v);
    }
    Some(map)
}
