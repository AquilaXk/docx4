//! OpenType Layout shared binary structures (`ScriptList`, `LangSys`, `FeatureList`,
//! `Coverage`, `ClassDef`, `GDEF`, and `LookupFlag` glyph filtering).

use std::collections::BTreeMap;

/// Maximum safe recursion depth for nested OpenType lookups and parsers.
pub const MAX_OT_RECURSION_DEPTH: u8 = 16;

/// Maximum glyph range expansion count to prevent hostile OOM allocations.
pub const MAX_GLYPH_RANGE_EXPAND: usize = 65_536;

/// OpenType `LookupFlag` bit masks (ISO/IEC 14496-22 Section 6.2).
pub const LOOKUP_FLAG_RTL: u16 = 0x0001;
pub const LOOKUP_FLAG_IGNORE_BASE_GLYPHS: u16 = 0x0002;
pub const LOOKUP_FLAG_IGNORE_LIGATURES: u16 = 0x0004;
pub const LOOKUP_FLAG_IGNORE_MARKS: u16 = 0x0008;
pub const LOOKUP_FLAG_USE_MARK_FILTERING_SET: u16 = 0x0010;
pub const LOOKUP_FLAG_MARK_ATTACHMENT_MASK: u16 = 0xFF00;

/// Checked big-endian cursor for safe, panic-free OpenType binary parsing.
#[derive(Debug, Clone, Copy)]
pub struct BinReader<'a> {
    data: &'a [u8],
}

impl<'a> BinReader<'a> {
    /// Creates a new reader over a raw OpenType table slice.
    #[inline]
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    /// Returns total length of underlying slice.
    #[inline]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Returns true if underlying slice is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Reads an unsigned 8-bit integer at `off`.
    #[inline]
    pub(crate) fn u8_at(&self, off: usize) -> Option<u8> {
        self.data.get(off).copied()
    }

    /// Reads a signed 8-bit integer at `off`.
    #[inline]
    pub(crate) fn i8_at(&self, off: usize) -> Option<i8> {
        self.u8_at(off).map(|b| b as i8)
    }

    /// Reads an unsigned 16-bit big-endian integer at `off`.
    #[inline]
    pub(crate) fn u16_at(&self, off: usize) -> Option<u16> {
        let end = off.checked_add(2)?;
        if end > self.data.len() {
            return None;
        }
        Some(u16::from_be_bytes([self.data[off], self.data[off + 1]]))
    }

    /// Reads a signed 16-bit big-endian integer at `off`.
    #[inline]
    pub(crate) fn i16_at(&self, off: usize) -> Option<i16> {
        self.u16_at(off).map(|v| v as i16)
    }

    /// Reads an unsigned 24-bit big-endian integer at `off`.
    #[inline]
    pub(crate) fn u24_at(&self, off: usize) -> Option<u32> {
        let end = off.checked_add(3)?;
        if end > self.data.len() {
            return None;
        }
        Some(
            ((self.data[off] as u32) << 16)
                | ((self.data[off + 1] as u32) << 8)
                | (self.data[off + 2] as u32),
        )
    }

    /// Reads an unsigned 32-bit big-endian integer at `off`.
    #[inline]
    pub(crate) fn u32_at(&self, off: usize) -> Option<u32> {
        let end = off.checked_add(4)?;
        if end > self.data.len() {
            return None;
        }
        Some(u32::from_be_bytes([
            self.data[off],
            self.data[off + 1],
            self.data[off + 2],
            self.data[off + 3],
        ]))
    }

    /// Reads a signed 32-bit big-endian integer at `off`.
    #[inline]
    pub(crate) fn i32_at(&self, off: usize) -> Option<i32> {
        self.u32_at(off).map(|v| v as i32)
    }

    /// Reads a 4-byte OpenType tag at `off`.
    #[inline]
    pub(crate) fn tag_at(&self, off: usize) -> Option<[u8; 4]> {
        let end = off.checked_add(4)?;
        if end > self.data.len() {
            return None;
        }
        Some([
            self.data[off],
            self.data[off + 1],
            self.data[off + 2],
            self.data[off + 3],
        ])
    }

    /// Reads an F2DOT14 fixed-point value as `f32`.
    #[inline]
    pub(crate) fn f2dot14_at(&self, off: usize) -> Option<f32> {
        self.i16_at(off).map(|v| (v as f32) / 16384.0)
    }

    /// Reads a Fixed 16.16 signed value as `f32`.
    #[inline]
    pub(crate) fn fixed16_16_at(&self, off: usize) -> Option<f32> {
        self.i32_at(off).map(|v| (v as f32) / 65536.0)
    }

    /// Returns a sub-slice `[off..off + len]` with checked arithmetic.
    #[inline]
    pub(crate) fn slice_at(&self, off: usize, len: usize) -> Option<&'a [u8]> {
        let end = off.checked_add(len)?;
        self.data.get(off..end)
    }
}

/// Compact OpenType Coverage table supporting Format 1 (list) and Format 2 (ranges).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoverageTable {
    entries: Vec<CoverageRange>,
}

/// Inclusive glyph range mapping to contiguous coverage indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverageRange {
    pub start_gid: u16,
    pub end_gid: u16,
    pub start_coverage_index: u16,
}

impl CoverageTable {
    /// Parses a Coverage Format 1 or Format 2 subtable at `off`.
    pub fn parse(r: BinReader<'_>, off: usize) -> Option<Self> {
        let fmt = r.u16_at(off)?;
        let count = r.u16_at(off.checked_add(2)?)? as usize;
        match fmt {
            1 => Self::parse_fmt1(r, off.checked_add(4)?, count),
            2 => Self::parse_fmt2(r, off.checked_add(4)?, count),
            _ => None,
        }
    }

    fn parse_fmt1(r: BinReader<'_>, start: usize, count: usize) -> Option<Self> {
        if count > MAX_GLYPH_RANGE_EXPAND || start.checked_add(count.checked_mul(2)?)? > r.len() {
            return None;
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let g = r.u16_at(start + i * 2)?;
            entries.push(CoverageRange {
                start_gid: g,
                end_gid: g,
                start_coverage_index: i as u16,
            });
        }
        entries.sort_by_key(|e| e.start_gid);
        Some(Self { entries })
    }

    fn parse_fmt2(r: BinReader<'_>, start: usize, count: usize) -> Option<Self> {
        if count > MAX_GLYPH_RANGE_EXPAND || start.checked_add(count.checked_mul(6)?)? > r.len() {
            return None;
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let p = start + i * 6;
            let start_gid = r.u16_at(p)?;
            let end_gid = r.u16_at(p + 2)?;
            let start_coverage_index = r.u16_at(p + 4)?;
            if end_gid >= start_gid {
                entries.push(CoverageRange {
                    start_gid,
                    end_gid,
                    start_coverage_index,
                });
            }
        }
        entries.sort_by_key(|e| e.start_gid);
        Some(Self { entries })
    }

    /// Constructs a Coverage table directly from a list of glyph IDs.
    pub fn from_glyphs(gids: &[u16]) -> Self {
        let mut entries = Vec::with_capacity(gids.len());
        for (i, &g) in gids.iter().enumerate() {
            entries.push(CoverageRange {
                start_gid: g,
                end_gid: g,
                start_coverage_index: i as u16,
            });
        }
        entries.sort_by_key(|e| e.start_gid);
        Self { entries }
    }

    /// Returns the coverage index of `gid` via O(log n) binary search.
    pub fn get(&self, gid: u16) -> Option<usize> {
        let idx = self
            .entries
            .binary_search_by(|r| {
                if gid < r.start_gid {
                    std::cmp::Ordering::Greater
                } else if gid > r.end_gid {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .ok()?;
        let range = self.entries[idx];
        Some((range.start_coverage_index as usize) + ((gid - range.start_gid) as usize))
    }

    /// Returns true if `gid` is covered.
    #[inline]
    pub fn contains(&self, gid: u16) -> bool {
        self.get(gid).is_some()
    }

    /// Returns all ranges in sorted order.
    pub fn ranges(&self) -> &[CoverageRange] {
        &self.entries
    }
}

/// Compact OpenType ClassDef table supporting Format 1 (array) and Format 2 (ranges).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassDefTable {
    ranges: Vec<ClassRangeRecord>,
}

/// Inclusive glyph range mapped to a single class ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassRangeRecord {
    pub start_gid: u16,
    pub end_gid: u16,
    pub class_id: u16,
}

impl ClassDefTable {
    /// Parses a ClassDef Format 1 or Format 2 table at `off`.
    pub fn parse(r: BinReader<'_>, off: usize) -> Option<Self> {
        let fmt = r.u16_at(off)?;
        match fmt {
            1 => Self::parse_fmt1(r, off),
            2 => Self::parse_fmt2(r, off),
            _ => None,
        }
    }

    fn parse_fmt1(r: BinReader<'_>, off: usize) -> Option<Self> {
        let start_gid = r.u16_at(off.checked_add(2)?)?;
        let count = r.u16_at(off.checked_add(4)?)? as usize;
        let arr_off = off.checked_add(6)?;
        if count > MAX_GLYPH_RANGE_EXPAND || arr_off.checked_add(count.checked_mul(2)?)? > r.len() {
            return None;
        }
        let mut ranges = Vec::new();
        for i in 0..count {
            let class_id = r.u16_at(arr_off + i * 2)?;
            if class_id != 0 {
                let g = start_gid.saturating_add(i as u16);
                Self::push_or_merge(&mut ranges, g, class_id);
            }
        }
        Some(Self { ranges })
    }

    fn parse_fmt2(r: BinReader<'_>, off: usize) -> Option<Self> {
        let count = r.u16_at(off.checked_add(2)?)? as usize;
        let arr_off = off.checked_add(4)?;
        if count > MAX_GLYPH_RANGE_EXPAND || arr_off.checked_add(count.checked_mul(6)?)? > r.len() {
            return None;
        }
        let mut ranges = Vec::with_capacity(count);
        for i in 0..count {
            let p = arr_off + i * 6;
            let start_gid = r.u16_at(p)?;
            let end_gid = r.u16_at(p + 2)?;
            let class_id = r.u16_at(p + 4)?;
            if class_id != 0 && end_gid >= start_gid {
                ranges.push(ClassRangeRecord {
                    start_gid,
                    end_gid,
                    class_id,
                });
            }
        }
        ranges.sort_by_key(|rec| rec.start_gid);
        Some(Self { ranges })
    }

    fn push_or_merge(ranges: &mut Vec<ClassRangeRecord>, gid: u16, class_id: u16) {
        if let Some(last) = ranges.last_mut() {
            if last.class_id == class_id && last.end_gid.saturating_add(1) == gid {
                last.end_gid = gid;
                return;
            }
        }
        ranges.push(ClassRangeRecord {
            start_gid: gid,
            end_gid: gid,
            class_id,
        });
    }

    /// Returns the class ID of `gid` (defaults to 0 when unmapped).
    pub fn class_of(&self, gid: u16) -> u16 {
        let found = self.ranges.binary_search_by(|rec| {
            if gid < rec.start_gid {
                std::cmp::Ordering::Greater
            } else if gid > rec.end_gid {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        });
        match found {
            Ok(idx) => self.ranges[idx].class_id,
            Err(_) => 0,
        }
    }

    /// Builds a ClassDef from explicit `(gid, class)` mappings.
    pub fn from_pairs(pairs: &[(u16, u16)]) -> Self {
        let mut sorted = pairs.to_vec();
        sorted.sort_by_key(|&(g, _)| g);
        let mut ranges = Vec::new();
        for (g, c) in sorted {
            if c != 0 {
                Self::push_or_merge(&mut ranges, g, c);
            }
        }
        Self { ranges }
    }
}

/// Parsed OpenType `LangSys` table mapping a language system to feature indices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LangSysTable {
    pub required_feature_index: Option<u16>,
    pub feature_indices: Vec<u16>,
}

/// Parsed OpenType `Script` table containing default and tagged language systems.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptTable {
    pub tag: [u8; 4],
    pub default_lang_sys: Option<LangSysTable>,
    pub lang_systems: Vec<([u8; 4], LangSysTable)>,
}

/// Parsed OpenType `ScriptList` table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptList {
    pub scripts: Vec<ScriptTable>,
}

/// Parsed OpenType `Feature` record inside a `FeatureList`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureTableRecord {
    pub tag: [u8; 4],
    pub lookup_indices: Vec<u16>,
}

impl ScriptList {
    /// Parses a `ScriptList` starting at `base`.
    pub fn parse(r: BinReader<'_>, base: usize) -> Option<Self> {
        if base == 0 || base + 2 > r.len() {
            return Some(Self::default());
        }
        let count = r.u16_at(base)? as usize;
        if base.checked_add(2)?.checked_add(count.checked_mul(6)?)? > r.len() {
            return None;
        }
        let mut scripts = Vec::with_capacity(count);
        for i in 0..count {
            let rec = base + 2 + i * 6;
            let tag = r.tag_at(rec)?;
            let s_off = base.checked_add(r.u16_at(rec + 4)? as usize)?;
            if let Some(st) = parse_script_table(r, tag, s_off) {
                scripts.push(st);
            }
        }
        Some(Self { scripts })
    }

    /// Resolves the best matching `LangSysTable` for `(script_tag, lang_sys_tag)`.
    pub(crate) fn resolve_lang_sys(
        &self,
        script_tag: [u8; 4],
        lang_tag: [u8; 4],
    ) -> Option<&LangSysTable> {
        let script = self
            .scripts
            .iter()
            .find(|s| s.tag == script_tag)
            .or_else(|| self.scripts.iter().find(|s| s.tag == *b"DFLT"))
            .or_else(|| self.scripts.iter().find(|s| s.tag == *b"latn"))
            .or_else(|| self.scripts.first())?;
        if lang_tag != *b"dflt" {
            if let Some((_, ls)) = script.lang_systems.iter().find(|(t, _)| *t == lang_tag) {
                return Some(ls);
            }
        }
        script
            .default_lang_sys
            .as_ref()
            .or_else(|| script.lang_systems.first().map(|(_, ls)| ls))
    }
}

fn parse_script_table(r: BinReader<'_>, tag: [u8; 4], base: usize) -> Option<ScriptTable> {
    if base.checked_add(4)? > r.len() {
        return None;
    }
    let def_rel = r.u16_at(base)? as usize;
    let lang_count = r.u16_at(base + 2)? as usize;
    if base
        .checked_add(4)?
        .checked_add(lang_count.checked_mul(6)?)?
        > r.len()
    {
        return None;
    }
    let default_lang_sys = if def_rel != 0 {
        parse_lang_sys(r, base.checked_add(def_rel)?)
    } else {
        None
    };
    let mut lang_systems = Vec::with_capacity(lang_count);
    for i in 0..lang_count {
        let rec = base + 4 + i * 6;
        let ltag = r.tag_at(rec)?;
        let l_off = base.checked_add(r.u16_at(rec + 4)? as usize)?;
        if let Some(ls) = parse_lang_sys(r, l_off) {
            lang_systems.push((ltag, ls));
        }
    }
    Some(ScriptTable {
        tag,
        default_lang_sys,
        lang_systems,
    })
}

fn parse_lang_sys(r: BinReader<'_>, base: usize) -> Option<LangSysTable> {
    if base.checked_add(6)? > r.len() {
        return None;
    }
    let req_raw = r.u16_at(base + 2)?;
    let required_feature_index = if req_raw == 0xFFFF {
        None
    } else {
        Some(req_raw)
    };
    let count = r.u16_at(base + 4)? as usize;
    if base.checked_add(6)?.checked_add(count.checked_mul(2)?)? > r.len() {
        return None;
    }
    let mut feature_indices = Vec::with_capacity(count);
    for i in 0..count {
        feature_indices.push(r.u16_at(base + 6 + i * 2)?);
    }
    Some(LangSysTable {
        required_feature_index,
        feature_indices,
    })
}

/// Parses an OpenType `FeatureList` table starting at `base`.
pub(crate) fn parse_ot_feature_list(
    r: BinReader<'_>,
    base: usize,
) -> Option<Vec<FeatureTableRecord>> {
    if base == 0 || base + 2 > r.len() {
        return Some(Vec::new());
    }
    let count = r.u16_at(base)? as usize;
    if base.checked_add(2)?.checked_add(count.checked_mul(6)?)? > r.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let rec = base + 2 + i * 6;
        let tag = r.tag_at(rec)?;
        let f_off = base.checked_add(r.u16_at(rec + 4)? as usize)?;
        if f_off + 4 > r.len() {
            continue;
        }
        let l_count = r.u16_at(f_off + 2)? as usize;
        if f_off.checked_add(4)?.checked_add(l_count.checked_mul(2)?)? > r.len() {
            continue;
        }
        let mut lookup_indices = Vec::with_capacity(l_count);
        for k in 0..l_count {
            lookup_indices.push(r.u16_at(f_off + 4 + k * 2)?);
        }
        out.push(FeatureTableRecord {
            tag,
            lookup_indices,
        });
    }
    Some(out)
}

/// Collects sorted deduplicated lookup indices enabled for `(script, lang, enabled_tags)`.
pub fn collect_active_lookups(
    scripts: &ScriptList,
    features: &[FeatureTableRecord],
    script_tag: [u8; 4],
    lang_tag: [u8; 4],
    enabled_features: &[[u8; 4]],
) -> Vec<u16> {
    let mut active = Vec::new();
    if let Some(ls) = scripts.resolve_lang_sys(script_tag, lang_tag) {
        if let Some(req_idx) = ls.required_feature_index {
            push_feature_lookups(features, req_idx as usize, &mut active);
        }
        for &fidx in &ls.feature_indices {
            if let Some(feat) = features.get(fidx as usize) {
                if enabled_features.contains(&feat.tag) {
                    push_feature_lookups(features, fidx as usize, &mut active);
                }
            }
        }
    } else {
        for (idx, feat) in features.iter().enumerate() {
            if enabled_features.contains(&feat.tag) {
                push_feature_lookups(features, idx, &mut active);
            }
        }
    }
    active.sort_unstable();
    active.dedup();
    active
}

fn push_feature_lookups(features: &[FeatureTableRecord], fidx: usize, out: &mut Vec<u16>) {
    if let Some(feat) = features.get(fidx) {
        out.extend_from_slice(&feat.lookup_indices);
    }
}

/// OpenType `GDEF` glyph category classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphCategory {
    Unknown,
    Base,
    Ligature,
    Mark,
    Component,
}

impl GlyphCategory {
    /// Converts a GDEF GlyphClassDef numeric value into `GlyphCategory`.
    #[inline]
    pub(crate) fn from_class_id(id: u16) -> Self {
        match id {
            1 => Self::Base,
            2 => Self::Ligature,
            3 => Self::Mark,
            4 => Self::Component,
            _ => Self::Unknown,
        }
    }
}

/// Parsed OpenType `GDEF` table (v1.0 / v1.2 / v1.3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GdefTable {
    pub glyph_class_def: ClassDefTable,
    pub mark_attach_class_def: ClassDefTable,
    pub attach_points: BTreeMap<u16, Vec<u16>>,
    pub lig_carets: BTreeMap<u16, Vec<i16>>,
    pub mark_glyph_sets: Vec<CoverageTable>,
}

impl GdefTable {
    /// Parses a binary `GDEF` table slice.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let r = BinReader::new(bytes);
        let major = r.u16_at(0)?;
        let minor = r.u16_at(2)?;
        if major != 1 || bytes.len() < 12 {
            return None;
        }
        let glyph_class_def = parse_optional_class_def(r, r.u16_at(4)? as usize);
        let attach_points = parse_attach_list(r, r.u16_at(6)? as usize).unwrap_or_default();
        let lig_carets = parse_lig_caret_list(r, r.u16_at(8)? as usize).unwrap_or_default();
        let mark_attach_class_def = parse_optional_class_def(r, r.u16_at(10)? as usize);
        let mark_glyph_sets = if minor >= 2 && bytes.len() >= 14 {
            parse_mark_glyph_sets(r, r.u16_at(12)? as usize).unwrap_or_default()
        } else {
            Vec::new()
        };
        Some(Self {
            glyph_class_def,
            mark_attach_class_def,
            attach_points,
            lig_carets,
            mark_glyph_sets,
        })
    }

    /// Returns the GDEF glyph category for `gid`.
    #[inline]
    pub fn glyph_category(&self, gid: u16) -> GlyphCategory {
        GlyphCategory::from_class_id(self.glyph_class_def.class_of(gid))
    }

    /// Returns true if `gid` should be ignored under `(lookup_flag, mark_filtering_set)`.
    pub fn should_ignore_glyph(
        &self,
        gid: u16,
        lookup_flag: u16,
        mark_filtering_set: Option<u16>,
    ) -> bool {
        let cat = self.glyph_category(gid);
        if (lookup_flag & LOOKUP_FLAG_IGNORE_BASE_GLYPHS) != 0 && cat == GlyphCategory::Base {
            return true;
        }
        if (lookup_flag & LOOKUP_FLAG_IGNORE_LIGATURES) != 0 && cat == GlyphCategory::Ligature {
            return true;
        }
        if cat != GlyphCategory::Mark {
            return false;
        }
        if (lookup_flag & LOOKUP_FLAG_IGNORE_MARKS) != 0 {
            return true;
        }
        let attach_type = (lookup_flag & LOOKUP_FLAG_MARK_ATTACHMENT_MASK) >> 8;
        if attach_type != 0 && self.mark_attach_class_def.class_of(gid) != attach_type {
            return true;
        }
        if (lookup_flag & LOOKUP_FLAG_USE_MARK_FILTERING_SET) != 0 {
            if let Some(set_idx) = mark_filtering_set {
                if let Some(cov) = self.mark_glyph_sets.get(set_idx as usize) {
                    return !cov.contains(gid);
                }
            }
        }
        false
    }
}

fn parse_optional_class_def(r: BinReader<'_>, off: usize) -> ClassDefTable {
    if off == 0 {
        ClassDefTable::default()
    } else {
        ClassDefTable::parse(r, off).unwrap_or_default()
    }
}

fn parse_attach_list(r: BinReader<'_>, base: usize) -> Option<BTreeMap<u16, Vec<u16>>> {
    if base == 0 || base + 4 > r.len() {
        return None;
    }
    let cov = CoverageTable::parse(r, base.checked_add(r.u16_at(base)? as usize)?)?;
    let count = r.u16_at(base + 2)? as usize;
    if base + 4 + count * 2 > r.len() {
        return None;
    }
    let mut map = BTreeMap::new();
    let gids = expand_coverage_gids(&cov, count);
    for (i, gid) in gids.into_iter().enumerate() {
        let ap_off = base.checked_add(r.u16_at(base + 4 + i * 2)? as usize)?;
        let pt_count = r.u16_at(ap_off)? as usize;
        if ap_off + 2 + pt_count * 2 <= r.len() {
            let mut pts = Vec::with_capacity(pt_count);
            for k in 0..pt_count {
                pts.push(r.u16_at(ap_off + 2 + k * 2)?);
            }
            map.insert(gid, pts);
        }
    }
    Some(map)
}

fn parse_lig_caret_list(r: BinReader<'_>, base: usize) -> Option<BTreeMap<u16, Vec<i16>>> {
    if base == 0 || base + 4 > r.len() {
        return None;
    }
    let cov = CoverageTable::parse(r, base.checked_add(r.u16_at(base)? as usize)?)?;
    let count = r.u16_at(base + 2)? as usize;
    if base + 4 + count * 2 > r.len() {
        return None;
    }
    let mut map = BTreeMap::new();
    let gids = expand_coverage_gids(&cov, count);
    for (i, gid) in gids.into_iter().enumerate() {
        let lg_off = base.checked_add(r.u16_at(base + 4 + i * 2)? as usize)?;
        let caret_cnt = r.u16_at(lg_off)? as usize;
        if lg_off + 2 + caret_cnt * 2 <= r.len() {
            let mut carets = Vec::with_capacity(caret_cnt);
            for k in 0..caret_cnt {
                let cv_off = lg_off.checked_add(r.u16_at(lg_off + 2 + k * 2)? as usize)?;
                if let Some(coord) = r.i16_at(cv_off + 2) {
                    carets.push(coord);
                }
            }
            map.insert(gid, carets);
        }
    }
    Some(map)
}

fn parse_mark_glyph_sets(r: BinReader<'_>, base: usize) -> Option<Vec<CoverageTable>> {
    if base == 0 || base + 4 > r.len() {
        return None;
    }
    let fmt = r.u16_at(base)?;
    if fmt != 1 {
        return None;
    }
    let count = r.u16_at(base + 2)? as usize;
    if base + 4 + count * 4 > r.len() {
        return None;
    }
    let mut sets = Vec::with_capacity(count);
    for i in 0..count {
        let rel = r.u32_at(base + 4 + i * 4)? as usize;
        if let Some(cov) = CoverageTable::parse(r, base.checked_add(rel)?) {
            sets.push(cov);
        }
    }
    Some(sets)
}

/// Expands a CoverageTable into up to `limit` glyph IDs in coverage index order.
pub(crate) fn expand_coverage_gids(cov: &CoverageTable, limit: usize) -> Vec<u16> {
    let mut pairs = Vec::new();
    for range in cov.ranges() {
        let span = (range.end_gid as usize) - (range.start_gid as usize) + 1;
        let capped = span.min(MAX_GLYPH_RANGE_EXPAND);
        for d in 0..capped {
            let idx = (range.start_coverage_index as usize) + d;
            pairs.push((idx, range.start_gid + d as u16));
            if pairs.len() >= limit {
                break;
            }
        }
        if pairs.len() >= limit {
            break;
        }
    }
    pairs.sort_by_key(|&(idx, _)| idx);
    pairs.into_iter().map(|(_, g)| g).collect()
}

/// Nested lookup action record used by Context and Chaining Context lookups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SequenceLookupRecord {
    pub sequence_index: u16,
    pub lookup_list_index: u16,
}

/// Parses an array of `SequenceLookupRecord` entries at `off`.
pub(crate) fn parse_seq_lookup_records(
    r: BinReader<'_>,
    off: usize,
    count: usize,
) -> Option<Vec<SequenceLookupRecord>> {
    if off.checked_add(count.checked_mul(4)?)? > r.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let p = off + i * 4;
        out.push(SequenceLookupRecord {
            sequence_index: r.u16_at(p)?,
            lookup_list_index: r.u16_at(p + 2)?,
        });
    }
    Some(out)
}

/// Serializes a Format 1 Coverage table for testing and binary synthesis.
pub fn encode_coverage_fmt1(gids: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + gids.len() * 2);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&(gids.len() as u16).to_be_bytes());
    for &g in gids {
        out.extend_from_slice(&g.to_be_bytes());
    }
    out
}

/// Serializes a Format 2 ClassDef table from `(start_gid, end_gid, class_id)` ranges.
pub fn encode_class_def_fmt2(ranges: &[(u16, u16, u16)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + ranges.len() * 6);
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&(ranges.len() as u16).to_be_bytes());
    for &(s, e, c) in ranges {
        out.extend_from_slice(&s.to_be_bytes());
        out.extend_from_slice(&e.to_be_bytes());
        out.extend_from_slice(&c.to_be_bytes());
    }
    out
}

/// Serializes a minimal GDEF v1.0 table with glyph class and mark attach class definitions.
pub fn synthesize_gdef_binary(
    glyph_classes: &[(u16, u16, u16)],
    mark_attach_classes: &[(u16, u16, u16)],
) -> Vec<u8> {
    let g_cd = encode_class_def_fmt2(glyph_classes);
    let m_cd = encode_class_def_fmt2(mark_attach_classes);
    let g_off = 12u16;
    let m_off = g_off + (g_cd.len() as u16);
    let mut out = Vec::with_capacity(12 + g_cd.len() + m_cd.len());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&g_off.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&m_off.to_be_bytes());
    out.extend_from_slice(&g_cd);
    out.extend_from_slice(&m_cd);
    out
}
