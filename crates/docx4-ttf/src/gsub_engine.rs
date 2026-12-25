//! Complete OpenType `GSUB` Lookup Execution Engine supporting LookupTypes 1 through 8:
//! Single (1), Multiple (2), Alternate (3), Ligature (4), Contextual (5), Chaining Contextual (6),
//! Extension (7), and Reverse Chaining Contextual Single (8) with `ScriptList`/`LangSys`/`GDEF`.

use crate::ot_layout::{
    collect_active_lookups, parse_ot_feature_list, parse_seq_lookup_records, BinReader,
    ClassDefTable, CoverageTable, FeatureTableRecord, GdefTable, ScriptList, SequenceLookupRecord,
    LOOKUP_FLAG_USE_MARK_FILTERING_SET, MAX_OT_RECURSION_DEPTH,
};

/// Shaped glyph item tracked through GSUB substitutions and forwarded into GPOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapedGlyphItem {
    pub gid: u16,
    pub cluster: u32,
    pub lig_id: u16,
    pub lig_comp: u8,
}

impl ShapedGlyphItem {
    /// Creates a new un-ligated glyph item at logical `cluster`.
    #[inline]
    pub fn new(gid: u16, cluster: u32) -> Self {
        Self {
            gid,
            cluster,
            lig_id: 0,
            lig_comp: 0,
        }
    }
}

/// Sequence rule for Contextual Substitution Format 1 or Format 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextRule {
    pub input_tail: Vec<u16>,
    pub actions: Vec<SequenceLookupRecord>,
}

/// Chaining sequence rule for Chaining Contextual Substitution Format 1 or Format 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainContextRule {
    pub backtrack: Vec<u16>,
    pub input_tail: Vec<u16>,
    pub lookahead: Vec<u16>,
    pub actions: Vec<SequenceLookupRecord>,
}

/// Complete GSUB subtable variants covering LookupTypes 1..6 and 8 (Type 7 resolved at parse).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GsubEngineSubtable {
    SingleDelta {
        coverage: CoverageTable,
        delta_gid: i16,
    },
    SingleMap {
        coverage: CoverageTable,
        substitutes: Vec<u16>,
    },
    Multiple {
        coverage: CoverageTable,
        sequences: Vec<Vec<u16>>,
    },
    Alternate {
        coverage: CoverageTable,
        alternates: Vec<Vec<u16>>,
    },
    Ligature {
        coverage: CoverageTable,
        lig_sets: Vec<Vec<(Vec<u16>, u16)>>,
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
    ReverseChainSingle {
        coverage: CoverageTable,
        backtrack_coverages: Vec<CoverageTable>,
        lookahead_coverages: Vec<CoverageTable>,
        substitutes: Vec<u16>,
    },
}

/// A parsed GSUB Lookup entry with its OpenType flags and subtables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GsubLookup {
    pub lookup_type: u16,
    pub lookup_flag: u16,
    pub mark_filtering_set: Option<u16>,
    pub subtables: Vec<GsubEngineSubtable>,
}

/// Full OpenType GSUB execution engine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GsubEngine {
    pub scripts: ScriptList,
    pub features: Vec<FeatureTableRecord>,
    pub lookups: Vec<GsubLookup>,
}

impl GsubEngine {
    /// Parses a binary OpenType `GSUB` table into an executable `GsubEngine`.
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
        let lookups = parse_gsub_lookups(r, lookup_off)?;
        Some(Self {
            scripts,
            features,
            lookups,
        })
    }

    /// Executes enabled GSUB lookups for `(script, lang, enabled_features)` over `glyphs`.
    pub fn shape(
        &self,
        glyphs: &mut Vec<ShapedGlyphItem>,
        script_tag: [u8; 4],
        lang_tag: [u8; 4],
        enabled_features: &[[u8; 4]],
        gdef: Option<&GdefTable>,
        alternate_selector: usize,
    ) {
        if glyphs.is_empty() || self.lookups.is_empty() {
            return;
        }
        let active = collect_active_lookups(
            &self.scripts,
            &self.features,
            script_tag,
            lang_tag,
            enabled_features,
        );
        let mut next_lig_id: u16 = 1;
        for lidx in active {
            self.apply_lookup_index(glyphs, lidx, gdef, alternate_selector, &mut next_lig_id, 0);
        }
    }

    /// Convenience helper shaping a raw slice of glyph IDs.
    pub fn shape_gids(
        &self,
        gids: &[u16],
        script_tag: [u8; 4],
        lang_tag: [u8; 4],
        enabled_features: &[[u8; 4]],
        gdef: Option<&GdefTable>,
    ) -> Vec<u16> {
        let mut buf: Vec<ShapedGlyphItem> = gids
            .iter()
            .enumerate()
            .map(|(i, &g)| ShapedGlyphItem::new(g, i as u32))
            .collect();
        self.shape(&mut buf, script_tag, lang_tag, enabled_features, gdef, 0);
        buf.into_iter().map(|it| it.gid).collect()
    }

    fn apply_lookup_index(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        lookup_idx: u16,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) {
        if depth > MAX_OT_RECURSION_DEPTH {
            return;
        }
        let lookup = match self.lookups.get(lookup_idx as usize) {
            Some(l) => l,
            None => return,
        };
        if lookup.lookup_type == 8 {
            self.apply_reverse_lookup(buf, lookup, gdef);
            return;
        }
        let mut pos = 0usize;
        while pos < buf.len() {
            if is_ignored(buf[pos].gid, lookup, gdef) {
                pos += 1;
                continue;
            }
            if let Some(advance) =
                self.try_apply_at(buf, pos, lookup, gdef, alt_sel, next_lig_id, depth)
            {
                pos += advance.max(1);
            } else {
                pos += 1;
            }
        }
    }

    fn apply_reverse_lookup(
        &self,
        buf: &mut [ShapedGlyphItem],
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
    ) {
        let mut idx = buf.len();
        while idx > 0 {
            idx -= 1;
            if is_ignored(buf[idx].gid, lookup, gdef) {
                continue;
            }
            for st in &lookup.subtables {
                if let GsubEngineSubtable::ReverseChainSingle {
                    coverage,
                    backtrack_coverages,
                    lookahead_coverages,
                    substitutes,
                } = st
                {
                    if let Some(cidx) = coverage.get(buf[idx].gid) {
                        let bt_ok =
                            match_backtrack_covs(buf, idx, backtrack_coverages, lookup, gdef);
                        let la_ok =
                            match_lookahead_covs(buf, idx, lookahead_coverages, lookup, gdef);
                        if bt_ok && la_ok {
                            if let Some(&rep) = substitutes.get(cidx) {
                                buf[idx].gid = rep;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_apply_at(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        for st in &lookup.subtables {
            let res = self
                .try_apply_direct_sub(buf, pos, st, lookup, gdef, alt_sel, next_lig_id)
                .or_else(|| {
                    self.try_apply_context_sub(
                        buf,
                        pos,
                        st,
                        lookup,
                        gdef,
                        alt_sel,
                        next_lig_id,
                        depth,
                    )
                });
            if res.is_some() {
                return res;
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn try_apply_direct_sub(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        st: &GsubEngineSubtable,
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
    ) -> Option<usize> {
        match st {
            GsubEngineSubtable::SingleDelta {
                coverage,
                delta_gid,
            } => apply_single_delta(buf, pos, coverage, *delta_gid),
            GsubEngineSubtable::SingleMap {
                coverage,
                substitutes,
            } => apply_single_map(buf, pos, coverage, substitutes),
            GsubEngineSubtable::Multiple {
                coverage,
                sequences,
            } => apply_multiple(buf, pos, coverage, sequences),
            GsubEngineSubtable::Alternate {
                coverage,
                alternates,
            } => apply_alternate(buf, pos, coverage, alternates, alt_sel),
            GsubEngineSubtable::Ligature { coverage, lig_sets } => {
                apply_ligature(buf, pos, coverage, lig_sets, lookup, gdef, next_lig_id)
            }
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_apply_context_sub(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        st: &GsubEngineSubtable,
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        match st {
            GsubEngineSubtable::ContextFmt1 {
                coverage,
                rule_sets,
            } => self.apply_context_fmt1(
                buf,
                pos,
                coverage,
                rule_sets,
                lookup,
                gdef,
                alt_sel,
                next_lig_id,
                depth,
            ),
            GsubEngineSubtable::ContextFmt2 {
                coverage,
                class_def,
                class_sets,
            } => self.apply_context_fmt2(
                buf,
                pos,
                coverage,
                class_def,
                class_sets,
                lookup,
                gdef,
                alt_sel,
                next_lig_id,
                depth,
            ),
            GsubEngineSubtable::ContextFmt3 {
                input_coverages,
                actions,
            } => self.apply_context_fmt3(
                buf,
                pos,
                input_coverages,
                actions,
                lookup,
                gdef,
                alt_sel,
                next_lig_id,
                depth,
            ),
            _ => self.try_apply_chain_sub(buf, pos, st, lookup, gdef, alt_sel, next_lig_id, depth),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_apply_chain_sub(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        st: &GsubEngineSubtable,
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        match st {
            GsubEngineSubtable::ChainFmt1 {
                coverage,
                rule_sets,
            } => self.apply_chain_fmt1(
                buf,
                pos,
                coverage,
                rule_sets,
                lookup,
                gdef,
                alt_sel,
                next_lig_id,
                depth,
            ),
            GsubEngineSubtable::ChainFmt2 {
                coverage,
                backtrack_class_def,
                input_class_def,
                lookahead_class_def,
                class_sets,
            } => self.apply_chain_fmt2(
                buf,
                pos,
                coverage,
                backtrack_class_def,
                input_class_def,
                lookahead_class_def,
                class_sets,
                lookup,
                gdef,
                alt_sel,
                next_lig_id,
                depth,
            ),
            GsubEngineSubtable::ChainFmt3 {
                backtrack_coverages,
                input_coverages,
                lookahead_coverages,
                actions,
            } => self.apply_chain_fmt3(
                buf,
                pos,
                backtrack_coverages,
                input_coverages,
                lookahead_coverages,
                actions,
                lookup,
                gdef,
                alt_sel,
                next_lig_id,
                depth,
            ),
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_nested_actions(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        matched_positions: &[usize],
        actions: &[SequenceLookupRecord],
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> usize {
        if depth >= MAX_OT_RECURSION_DEPTH || matched_positions.is_empty() {
            return 1;
        }
        let mut sorted = actions.to_vec();
        sorted.sort_by_key(|a| a.sequence_index);
        let mut delta: isize = 0;
        for act in sorted {
            let Some(&orig) = matched_positions.get(act.sequence_index as usize) else {
                continue;
            };
            let target = (orig as isize + delta).max(0) as usize;
            if let Some(sub) = self.lookups.get(act.lookup_list_index as usize) {
                if target < buf.len() {
                    let before = buf.len() as isize;
                    let _ =
                        self.try_apply_at(buf, target, sub, gdef, alt_sel, next_lig_id, depth + 1);
                    delta += (buf.len() as isize) - before;
                }
            }
        }
        let span =
            matched_positions[matched_positions.len() - 1].saturating_sub(matched_positions[0]) + 1;
        ((span as isize) + delta).max(1) as usize
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_context_fmt1(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        coverage: &CoverageTable,
        rule_sets: &[Vec<ContextRule>],
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        let cidx = coverage.get(buf[pos].gid)?;
        let rules = rule_sets.get(cidx)?;
        for rule in rules {
            if let Some(positions) = match_input_glyphs(buf, pos, &rule.input_tail, lookup, gdef) {
                return Some(self.execute_nested_actions(
                    buf,
                    &positions,
                    &rule.actions,
                    gdef,
                    alt_sel,
                    next_lig_id,
                    depth,
                ));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_context_fmt2(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        coverage: &CoverageTable,
        class_def: &ClassDefTable,
        class_sets: &[Vec<ContextRule>],
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        coverage.get(buf[pos].gid)?;
        let cls = class_def.class_of(buf[pos].gid) as usize;
        let rules = class_sets.get(cls)?;
        for rule in rules {
            if let Some(positions) =
                match_input_classes(buf, pos, &rule.input_tail, class_def, lookup, gdef)
            {
                return Some(self.execute_nested_actions(
                    buf,
                    &positions,
                    &rule.actions,
                    gdef,
                    alt_sel,
                    next_lig_id,
                    depth,
                ));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_context_fmt3(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        input_covs: &[CoverageTable],
        actions: &[SequenceLookupRecord],
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        let positions = match_input_covs(buf, pos, input_covs, lookup, gdef)?;
        Some(self.execute_nested_actions(
            buf,
            &positions,
            actions,
            gdef,
            alt_sel,
            next_lig_id,
            depth,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_chain_fmt1(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        coverage: &CoverageTable,
        rule_sets: &[Vec<ChainContextRule>],
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        let cidx = coverage.get(buf[pos].gid)?;
        let rules = rule_sets.get(cidx)?;
        for rule in rules {
            let Some(positions) = match_input_glyphs(buf, pos, &rule.input_tail, lookup, gdef)
            else {
                continue;
            };
            let last = *positions.last()?;
            let bt = match_backtrack_glyphs(buf, pos, &rule.backtrack, lookup, gdef);
            let la = match_lookahead_glyphs(buf, last, &rule.lookahead, lookup, gdef);
            if bt && la {
                return Some(self.execute_nested_actions(
                    buf,
                    &positions,
                    &rule.actions,
                    gdef,
                    alt_sel,
                    next_lig_id,
                    depth,
                ));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_chain_fmt2(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        coverage: &CoverageTable,
        bt_cd: &ClassDefTable,
        in_cd: &ClassDefTable,
        la_cd: &ClassDefTable,
        class_sets: &[Vec<ChainContextRule>],
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        coverage.get(buf[pos].gid)?;
        let cls = in_cd.class_of(buf[pos].gid) as usize;
        let rules = class_sets.get(cls)?;
        for rule in rules {
            let Some(positions) =
                match_input_classes(buf, pos, &rule.input_tail, in_cd, lookup, gdef)
            else {
                continue;
            };
            let last = *positions.last()?;
            let bt = match_backtrack_classes(buf, pos, &rule.backtrack, bt_cd, lookup, gdef);
            let la = match_lookahead_classes(buf, last, &rule.lookahead, la_cd, lookup, gdef);
            if bt && la {
                return Some(self.execute_nested_actions(
                    buf,
                    &positions,
                    &rule.actions,
                    gdef,
                    alt_sel,
                    next_lig_id,
                    depth,
                ));
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_chain_fmt3(
        &self,
        buf: &mut Vec<ShapedGlyphItem>,
        pos: usize,
        bt_covs: &[CoverageTable],
        in_covs: &[CoverageTable],
        la_covs: &[CoverageTable],
        actions: &[SequenceLookupRecord],
        lookup: &GsubLookup,
        gdef: Option<&GdefTable>,
        alt_sel: usize,
        next_lig_id: &mut u16,
        depth: u8,
    ) -> Option<usize> {
        let positions = match_input_covs(buf, pos, in_covs, lookup, gdef)?;
        let last = *positions.last()?;
        if !match_backtrack_covs(buf, pos, bt_covs, lookup, gdef) {
            return None;
        }
        if !match_lookahead_covs(buf, last, la_covs, lookup, gdef) {
            return None;
        }
        Some(self.execute_nested_actions(
            buf,
            &positions,
            actions,
            gdef,
            alt_sel,
            next_lig_id,
            depth,
        ))
    }
}

fn is_ignored(gid: u16, lookup: &GsubLookup, gdef: Option<&GdefTable>) -> bool {
    match gdef {
        Some(g) => g.should_ignore_glyph(gid, lookup.lookup_flag, lookup.mark_filtering_set),
        None => false,
    }
}

fn next_non_ignored(
    buf: &[ShapedGlyphItem],
    mut idx: usize,
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    while idx < buf.len() {
        if !is_ignored(buf[idx].gid, lookup, gdef) {
            return Some(idx);
        }
        idx += 1;
    }
    None
}

fn prev_non_ignored(
    buf: &[ShapedGlyphItem],
    mut idx: usize,
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> Option<usize> {
    while idx > 0 {
        idx -= 1;
        if !is_ignored(buf[idx].gid, lookup, gdef) {
            return Some(idx);
        }
    }
    None
}

fn apply_single_delta(
    buf: &mut [ShapedGlyphItem],
    pos: usize,
    cov: &CoverageTable,
    delta: i16,
) -> Option<usize> {
    cov.get(buf[pos].gid)?;
    let cur = buf[pos].gid as i32;
    buf[pos].gid = ((cur + delta as i32) & 0xFFFF) as u16;
    Some(1)
}

fn apply_single_map(
    buf: &mut [ShapedGlyphItem],
    pos: usize,
    cov: &CoverageTable,
    subs: &[u16],
) -> Option<usize> {
    let idx = cov.get(buf[pos].gid)?;
    let rep = *subs.get(idx)?;
    buf[pos].gid = rep;
    Some(1)
}

fn apply_multiple(
    buf: &mut Vec<ShapedGlyphItem>,
    pos: usize,
    cov: &CoverageTable,
    seqs: &[Vec<u16>],
) -> Option<usize> {
    let idx = cov.get(buf[pos].gid)?;
    let seq = seqs.get(idx)?;
    if seq.is_empty() {
        return None;
    }
    let orig = buf[pos];
    let replacement: Vec<ShapedGlyphItem> = seq
        .iter()
        .enumerate()
        .map(|(k, &g)| ShapedGlyphItem {
            gid: g,
            cluster: orig.cluster,
            lig_id: orig.lig_id,
            lig_comp: k as u8,
        })
        .collect();
    let count = replacement.len();
    buf.splice(pos..=pos, replacement);
    Some(count)
}

fn apply_alternate(
    buf: &mut [ShapedGlyphItem],
    pos: usize,
    cov: &CoverageTable,
    alts: &[Vec<u16>],
    selector: usize,
) -> Option<usize> {
    let idx = cov.get(buf[pos].gid)?;
    let choices = alts.get(idx)?;
    if choices.is_empty() {
        return None;
    }
    let chosen = choices[selector.min(choices.len() - 1)];
    buf[pos].gid = chosen;
    Some(1)
}

fn apply_ligature(
    buf: &mut Vec<ShapedGlyphItem>,
    pos: usize,
    cov: &CoverageTable,
    lig_sets: &[Vec<(Vec<u16>, u16)>],
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
    next_lig_id: &mut u16,
) -> Option<usize> {
    let cidx = cov.get(buf[pos].gid)?;
    let cands = lig_sets.get(cidx)?;
    for (tail, lig_gid) in cands {
        let Some(matched) = match_input_glyphs(buf, pos, tail, lookup, gdef) else {
            continue;
        };
        let lid = *next_lig_id;
        *next_lig_id = next_lig_id.wrapping_add(1).max(1);
        buf[pos].gid = *lig_gid;
        buf[pos].lig_id = lid;
        buf[pos].lig_comp = 0;
        tag_intervening_marks(buf, &matched, lid);
        for &remove_idx in matched[1..].iter().rev() {
            buf.remove(remove_idx);
        }
        return Some(1);
    }
    None
}

fn tag_intervening_marks(buf: &mut [ShapedGlyphItem], matched: &[usize], lid: u16) {
    for (comp_idx, win) in matched.windows(2).enumerate() {
        for item in &mut buf[(win[0] + 1)..win[1]] {
            item.lig_id = lid;
            item.lig_comp = (comp_idx + 1) as u8;
        }
    }
}

fn match_input_glyphs(
    buf: &[ShapedGlyphItem],
    pos: usize,
    tail: &[u16],
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> Option<Vec<usize>> {
    let mut positions = Vec::with_capacity(tail.len() + 1);
    positions.push(pos);
    let mut cur = pos;
    for &expected in tail {
        let next = next_non_ignored(buf, cur + 1, lookup, gdef)?;
        if buf[next].gid != expected {
            return None;
        }
        positions.push(next);
        cur = next;
    }
    Some(positions)
}

fn match_input_classes(
    buf: &[ShapedGlyphItem],
    pos: usize,
    tail_classes: &[u16],
    class_def: &ClassDefTable,
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> Option<Vec<usize>> {
    let mut positions = Vec::with_capacity(tail_classes.len() + 1);
    positions.push(pos);
    let mut cur = pos;
    for &expected_cls in tail_classes {
        let next = next_non_ignored(buf, cur + 1, lookup, gdef)?;
        if class_def.class_of(buf[next].gid) != expected_cls {
            return None;
        }
        positions.push(next);
        cur = next;
    }
    Some(positions)
}

fn match_input_covs(
    buf: &[ShapedGlyphItem],
    pos: usize,
    covs: &[CoverageTable],
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> Option<Vec<usize>> {
    if covs.is_empty() || !covs[0].contains(buf[pos].gid) {
        return None;
    }
    let mut positions = Vec::with_capacity(covs.len());
    positions.push(pos);
    let mut cur = pos;
    for cov in &covs[1..] {
        let next = next_non_ignored(buf, cur + 1, lookup, gdef)?;
        if !cov.contains(buf[next].gid) {
            return None;
        }
        positions.push(next);
        cur = next;
    }
    Some(positions)
}

fn match_backtrack_glyphs(
    buf: &[ShapedGlyphItem],
    pos: usize,
    backtrack: &[u16],
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = pos;
    for &expected in backtrack {
        let Some(prev) = prev_non_ignored(buf, cur, lookup, gdef) else {
            return false;
        };
        if buf[prev].gid != expected {
            return false;
        }
        cur = prev;
    }
    true
}

fn match_lookahead_glyphs(
    buf: &[ShapedGlyphItem],
    last_pos: usize,
    lookahead: &[u16],
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = last_pos;
    for &expected in lookahead {
        let Some(next) = next_non_ignored(buf, cur + 1, lookup, gdef) else {
            return false;
        };
        if buf[next].gid != expected {
            return false;
        }
        cur = next;
    }
    true
}

fn match_backtrack_classes(
    buf: &[ShapedGlyphItem],
    pos: usize,
    backtrack: &[u16],
    cd: &ClassDefTable,
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = pos;
    for &expected in backtrack {
        let Some(prev) = prev_non_ignored(buf, cur, lookup, gdef) else {
            return false;
        };
        if cd.class_of(buf[prev].gid) != expected {
            return false;
        }
        cur = prev;
    }
    true
}

fn match_lookahead_classes(
    buf: &[ShapedGlyphItem],
    last_pos: usize,
    lookahead: &[u16],
    cd: &ClassDefTable,
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = last_pos;
    for &expected in lookahead {
        let Some(next) = next_non_ignored(buf, cur + 1, lookup, gdef) else {
            return false;
        };
        if cd.class_of(buf[next].gid) != expected {
            return false;
        }
        cur = next;
    }
    true
}

fn match_backtrack_covs(
    buf: &[ShapedGlyphItem],
    pos: usize,
    covs: &[CoverageTable],
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = pos;
    for cov in covs {
        let Some(prev) = prev_non_ignored(buf, cur, lookup, gdef) else {
            return false;
        };
        if !cov.contains(buf[prev].gid) {
            return false;
        }
        cur = prev;
    }
    true
}

fn match_lookahead_covs(
    buf: &[ShapedGlyphItem],
    last_pos: usize,
    covs: &[CoverageTable],
    lookup: &GsubLookup,
    gdef: Option<&GdefTable>,
) -> bool {
    let mut cur = last_pos;
    for cov in covs {
        let Some(next) = next_non_ignored(buf, cur + 1, lookup, gdef) else {
            return false;
        };
        if !cov.contains(buf[next].gid) {
            return false;
        }
        cur = next;
    }
    true
}

fn parse_gsub_lookups(r: BinReader<'_>, base: usize) -> Option<Vec<GsubLookup>> {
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
        out.push(parse_single_gsub_lookup(r, l_off).unwrap_or(GsubLookup {
            lookup_type: 0,
            lookup_flag: 0,
            mark_filtering_set: None,
            subtables: Vec::new(),
        }));
    }
    Some(out)
}

fn parse_single_gsub_lookup(r: BinReader<'_>, l_off: usize) -> Option<GsubLookup> {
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
    let mut eff_lookup_type = l_type;
    let mut subtables = Vec::with_capacity(sub_cnt);
    for s in 0..sub_cnt {
        let mut st_off = l_off.checked_add(r.u16_at(l_off + 6 + s * 2)? as usize)?;
        let mut st_type = l_type;
        if st_type == 7 && r.u16_at(st_off) == Some(1) {
            st_type = r.u16_at(st_off + 2)?;
            st_off = st_off.checked_add(r.u32_at(st_off + 4)? as usize)?;
            eff_lookup_type = st_type;
        }
        if let Some(st) = parse_gsub_subtable(r, st_off, st_type) {
            subtables.push(st);
        }
    }
    Some(GsubLookup {
        lookup_type: eff_lookup_type,
        lookup_flag: l_flag,
        mark_filtering_set,
        subtables,
    })
}

fn parse_gsub_subtable(r: BinReader<'_>, off: usize, l_type: u16) -> Option<GsubEngineSubtable> {
    let fmt = r.u16_at(off)?;
    match (l_type, fmt) {
        (1, 1) => {
            let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
            let delta_gid = r.i16_at(off + 4)?;
            Some(GsubEngineSubtable::SingleDelta {
                coverage,
                delta_gid,
            })
        }
        (1, 2) => parse_single_map_subtable(r, off),
        (2, 1) => parse_seq_set_subtable(r, off, false),
        (3, 1) => parse_seq_set_subtable(r, off, true),
        (4, 1) => parse_ligature_subtable(r, off),
        (5, 1) => parse_context_fmt1_subtable(r, off),
        (5, 2) => parse_context_fmt2_subtable(r, off),
        (5, 3) => parse_context_fmt3_subtable(r, off),
        (6, 1) => parse_chain_fmt1_subtable(r, off),
        (6, 2) => parse_chain_fmt2_subtable(r, off),
        (6, 3) => parse_chain_fmt3_subtable(r, off),
        (8, 1) => parse_reverse_chain_subtable(r, off),
        _ => None,
    }
}

fn parse_single_map_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let count = r.u16_at(off + 4)? as usize;
    let substitutes = read_u16_vec(r, off + 6, count)?;
    Some(GsubEngineSubtable::SingleMap {
        coverage,
        substitutes,
    })
}

fn parse_seq_set_subtable(
    r: BinReader<'_>,
    off: usize,
    is_alternate: bool,
) -> Option<GsubEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let count = r.u16_at(off + 4)? as usize;
    let mut rows = Vec::with_capacity(count);
    for i in 0..count {
        let s_off = off.checked_add(r.u16_at(off + 6 + i * 2)? as usize)?;
        let gcnt = r.u16_at(s_off)? as usize;
        rows.push(read_u16_vec(r, s_off + 2, gcnt).unwrap_or_default());
    }
    if is_alternate {
        Some(GsubEngineSubtable::Alternate {
            coverage,
            alternates: rows,
        })
    } else {
        Some(GsubEngineSubtable::Multiple {
            coverage,
            sequences: rows,
        })
    }
}

fn parse_ligature_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let set_cnt = r.u16_at(off + 4)? as usize;
    let mut lig_sets = Vec::with_capacity(set_cnt);
    for i in 0..set_cnt {
        let ls_off = off.checked_add(r.u16_at(off + 6 + i * 2)? as usize)?;
        let lig_cnt = r.u16_at(ls_off)? as usize;
        let mut set = Vec::with_capacity(lig_cnt);
        for k in 0..lig_cnt {
            let l_off = ls_off.checked_add(r.u16_at(ls_off + 2 + k * 2)? as usize)?;
            let lig_gid = r.u16_at(l_off)?;
            let comp_cnt = (r.u16_at(l_off + 2)? as usize).saturating_sub(1);
            if let Some(tail) = read_u16_vec(r, l_off + 4, comp_cnt) {
                set.push((tail, lig_gid));
            }
        }
        lig_sets.push(set);
    }
    Some(GsubEngineSubtable::Ligature { coverage, lig_sets })
}

fn parse_context_fmt1_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let set_cnt = r.u16_at(off + 4)? as usize;
    let rule_sets = parse_context_rule_sets(r, off, off + 6, set_cnt)?;
    Some(GsubEngineSubtable::ContextFmt1 {
        coverage,
        rule_sets,
    })
}

fn parse_context_fmt2_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let class_def = ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 4)? as usize)?)?;
    let set_cnt = r.u16_at(off + 6)? as usize;
    let class_sets = parse_context_rule_sets(r, off, off + 8, set_cnt)?;
    Some(GsubEngineSubtable::ContextFmt2 {
        coverage,
        class_def,
        class_sets,
    })
}

fn parse_context_rule_sets(
    r: BinReader<'_>,
    base: usize,
    arr_off: usize,
    count: usize,
) -> Option<Vec<Vec<ContextRule>>> {
    let mut sets = Vec::with_capacity(count);
    for i in 0..count {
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
            let g_cnt = r.u16_at(r_off)? as usize;
            let a_cnt = r.u16_at(r_off + 2)? as usize;
            let tail_len = g_cnt.saturating_sub(1);
            let input_tail = read_u16_vec(r, r_off + 4, tail_len)?;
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

fn parse_context_fmt3_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let g_cnt = r.u16_at(off + 2)? as usize;
    let a_cnt = r.u16_at(off + 4)? as usize;
    let input_coverages = parse_coverage_array(r, off, off + 6, g_cnt)?;
    let actions = parse_seq_lookup_records(r, off + 6 + g_cnt * 2, a_cnt)?;
    Some(GsubEngineSubtable::ContextFmt3 {
        input_coverages,
        actions,
    })
}

fn parse_chain_fmt1_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let set_cnt = r.u16_at(off + 4)? as usize;
    let rule_sets = parse_chain_rule_sets(r, off, off + 6, set_cnt)?;
    Some(GsubEngineSubtable::ChainFmt1 {
        coverage,
        rule_sets,
    })
}

fn parse_chain_fmt2_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let backtrack_class_def =
        ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 4)? as usize)?)?;
    let input_class_def = ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 6)? as usize)?)?;
    let lookahead_class_def =
        ClassDefTable::parse(r, off.checked_add(r.u16_at(off + 8)? as usize)?)?;
    let set_cnt = r.u16_at(off + 10)? as usize;
    let class_sets = parse_chain_rule_sets(r, off, off + 12, set_cnt)?;
    Some(GsubEngineSubtable::ChainFmt2 {
        coverage,
        backtrack_class_def,
        input_class_def,
        lookahead_class_def,
        class_sets,
    })
}

fn parse_chain_rule_sets(
    r: BinReader<'_>,
    base: usize,
    arr_off: usize,
    count: usize,
) -> Option<Vec<Vec<ChainContextRule>>> {
    let mut sets = Vec::with_capacity(count);
    for i in 0..count {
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
            if let Some(rule) = parse_one_chain_rule(r, r_off) {
                rules.push(rule);
            }
        }
        sets.push(rules);
    }
    Some(sets)
}

fn parse_one_chain_rule(r: BinReader<'_>, off: usize) -> Option<ChainContextRule> {
    let bt_cnt = r.u16_at(off)? as usize;
    let backtrack = read_u16_vec(r, off + 2, bt_cnt)?;
    let p_in = off + 2 + bt_cnt * 2;
    let in_cnt = (r.u16_at(p_in)? as usize).saturating_sub(1);
    let input_tail = read_u16_vec(r, p_in + 2, in_cnt)?;
    let p_la = p_in + 2 + in_cnt * 2;
    let la_cnt = r.u16_at(p_la)? as usize;
    let lookahead = read_u16_vec(r, p_la + 2, la_cnt)?;
    let p_act = p_la + 2 + la_cnt * 2;
    let a_cnt = r.u16_at(p_act)? as usize;
    let actions = parse_seq_lookup_records(r, p_act + 2, a_cnt)?;
    Some(ChainContextRule {
        backtrack,
        input_tail,
        lookahead,
        actions,
    })
}

fn parse_chain_fmt3_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let bt_cnt = r.u16_at(off + 2)? as usize;
    let backtrack_coverages = parse_coverage_array(r, off, off + 4, bt_cnt)?;
    let p_in = off + 4 + bt_cnt * 2;
    let in_cnt = r.u16_at(p_in)? as usize;
    let input_coverages = parse_coverage_array(r, off, p_in + 2, in_cnt)?;
    let p_la = p_in + 2 + in_cnt * 2;
    let la_cnt = r.u16_at(p_la)? as usize;
    let lookahead_coverages = parse_coverage_array(r, off, p_la + 2, la_cnt)?;
    let p_act = p_la + 2 + la_cnt * 2;
    let a_cnt = r.u16_at(p_act)? as usize;
    let actions = parse_seq_lookup_records(r, p_act + 2, a_cnt)?;
    Some(GsubEngineSubtable::ChainFmt3 {
        backtrack_coverages,
        input_coverages,
        lookahead_coverages,
        actions,
    })
}

fn parse_reverse_chain_subtable(r: BinReader<'_>, off: usize) -> Option<GsubEngineSubtable> {
    let coverage = CoverageTable::parse(r, off.checked_add(r.u16_at(off + 2)? as usize)?)?;
    let bt_cnt = r.u16_at(off + 4)? as usize;
    let backtrack_coverages = parse_coverage_array(r, off, off + 6, bt_cnt)?;
    let p_la = off + 6 + bt_cnt * 2;
    let la_cnt = r.u16_at(p_la)? as usize;
    let lookahead_coverages = parse_coverage_array(r, off, p_la + 2, la_cnt)?;
    let p_sub = p_la + 2 + la_cnt * 2;
    let sub_cnt = r.u16_at(p_sub)? as usize;
    let substitutes = read_u16_vec(r, p_sub + 2, sub_cnt)?;
    Some(GsubEngineSubtable::ReverseChainSingle {
        coverage,
        backtrack_coverages,
        lookahead_coverages,
        substitutes,
    })
}

fn parse_coverage_array(
    r: BinReader<'_>,
    base: usize,
    arr_off: usize,
    count: usize,
) -> Option<Vec<CoverageTable>> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let c_off = base.checked_add(r.u16_at(arr_off + i * 2)? as usize)?;
        out.push(CoverageTable::parse(r, c_off)?);
    }
    Some(out)
}

fn read_u16_vec(r: BinReader<'_>, off: usize, count: usize) -> Option<Vec<u16>> {
    if off.checked_add(count.checked_mul(2)?)? > r.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(r.u16_at(off + i * 2)?);
    }
    Some(out)
}
