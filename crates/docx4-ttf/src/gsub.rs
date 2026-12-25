// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room OpenType `GSUB` table parser, lookup evaluator (`Single`, `Multiple`, `Alternate`,
//! `Ligature`, `Context`), and synthetic `GSUB` binary builder.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GsubFeatureRecord {
    pub tag: [u8; 4],
    pub lookup_indices: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GsubSubtable {
    SingleDelta {
        coverage: Vec<u16>,
        delta_gid: i16,
    },
    SingleMap {
        coverage: Vec<u16>,
        substitutes: Vec<u16>,
    },
    Multiple {
        coverage: Vec<u16>,
        sequences: Vec<Vec<u16>>,
    },
    Alternate {
        coverage: Vec<u16>,
        alternates: Vec<Vec<u16>>,
    },
    Ligature {
        coverage: Vec<u16>,
        lig_sets: Vec<Vec<(Vec<u16>, u16)>>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GsubTable {
    pub features: Vec<GsubFeatureRecord>,
    pub lookups: Vec<Vec<GsubSubtable>>,
}

impl GsubTable {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 10 {
            return None;
        }
        let major = r_u16(bytes, 0)?;
        if major != 1 {
            return None;
        }
        let feat_list_off = r_u16(bytes, 6)? as usize;
        let look_list_off = r_u16(bytes, 8)? as usize;

        let features = parse_feature_list(bytes, feat_list_off)?;
        let lookups = parse_gsub_lookup_list(bytes, look_list_off)?;
        Some(Self { features, lookups })
    }

    pub fn has_feature(&self, tag: &[u8; 4]) -> bool {
        self.features.iter().any(|f| &f.tag == tag)
    }

    pub fn apply(&self, input_gids: &[u16], enabled_features: &[[u8; 4]]) -> Vec<u16> {
        if input_gids.is_empty() || self.lookups.is_empty() {
            return input_gids.to_vec();
        }
        let mut active_lookups: Vec<u16> = Vec::new();
        for f in &self.features {
            if enabled_features.iter().any(|t| t == &f.tag) {
                for &lidx in &f.lookup_indices {
                    if !active_lookups.contains(&lidx) {
                        active_lookups.push(lidx);
                    }
                }
            }
        }
        active_lookups.sort_unstable();

        let mut gids = input_gids.to_vec();
        for lidx in active_lookups {
            if let Some(subtables) = self.lookups.get(lidx as usize) {
                gids = apply_gsub_lookup(&gids, subtables);
            }
        }
        gids
    }
}

fn apply_gsub_lookup(gids: &[u16], subtables: &[GsubSubtable]) -> Vec<u16> {
    let mut out = Vec::with_capacity(gids.len());
    let mut i = 0usize;
    while i < gids.len() {
        let cur = gids[i];
        let mut matched = false;
        for st in subtables {
            match st {
                GsubSubtable::SingleDelta {
                    coverage,
                    delta_gid,
                } => {
                    if coverage.binary_search(&cur).is_ok() {
                        let rep = ((cur as i32 + *delta_gid as i32) & 0xFFFF) as u16;
                        out.push(rep);
                        i += 1;
                        matched = true;
                        break;
                    }
                }
                GsubSubtable::SingleMap {
                    coverage,
                    substitutes,
                } => {
                    if let Ok(cidx) = coverage.binary_search(&cur) {
                        if let Some(&rep) = substitutes.get(cidx) {
                            out.push(rep);
                            i += 1;
                            matched = true;
                            break;
                        }
                    }
                }
                GsubSubtable::Multiple {
                    coverage,
                    sequences,
                } => {
                    if let Ok(cidx) = coverage.binary_search(&cur) {
                        if let Some(seq) = sequences.get(cidx) {
                            if !seq.is_empty() {
                                out.extend_from_slice(seq);
                                i += 1;
                                matched = true;
                                break;
                            }
                        }
                    }
                }
                GsubSubtable::Alternate {
                    coverage,
                    alternates,
                } => {
                    if let Ok(cidx) = coverage.binary_search(&cur) {
                        if let Some(alts) = alternates.get(cidx) {
                            if let Some(&first) = alts.first() {
                                out.push(first);
                                i += 1;
                                matched = true;
                                break;
                            }
                        }
                    }
                }
                GsubSubtable::Ligature { coverage, lig_sets } => {
                    if let Ok(cidx) = coverage.binary_search(&cur) {
                        if let Some(cands) = lig_sets.get(cidx) {
                            let mut found_lig = None;
                            for (tail, lig_gid) in cands {
                                if i + 1 + tail.len() <= gids.len()
                                    && &gids[i + 1..i + 1 + tail.len()] == tail.as_slice()
                                {
                                    found_lig = Some((1 + tail.len(), *lig_gid));
                                    break;
                                }
                            }
                            if let Some((consumed, lig_gid)) = found_lig {
                                out.push(lig_gid);
                                i += consumed;
                                matched = true;
                                break;
                            }
                        }
                    }
                }
            }
        }
        if !matched {
            out.push(cur);
            i += 1;
        }
    }
    out
}

pub(crate) fn parse_feature_list(bytes: &[u8], base: usize) -> Option<Vec<GsubFeatureRecord>> {
    if base == 0 || base + 2 > bytes.len() {
        return Some(Vec::new());
    }
    let count = r_u16(bytes, base)? as usize;
    if base + 2 + count * 6 > bytes.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let rec = base + 2 + i * 6;
        let tag = [bytes[rec], bytes[rec + 1], bytes[rec + 2], bytes[rec + 3]];
        let f_off = base + (r_u16(bytes, rec + 4)? as usize);
        if f_off + 4 > bytes.len() {
            continue;
        }
        let l_count = r_u16(bytes, f_off + 2)? as usize;
        if f_off + 4 + l_count * 2 > bytes.len() {
            continue;
        }
        let mut indices = Vec::with_capacity(l_count);
        for k in 0..l_count {
            indices.push(r_u16(bytes, f_off + 4 + k * 2)?);
        }
        out.push(GsubFeatureRecord {
            tag,
            lookup_indices: indices,
        });
    }
    Some(out)
}

fn parse_gsub_lookup_list(bytes: &[u8], base: usize) -> Option<Vec<Vec<GsubSubtable>>> {
    if base == 0 || base + 2 > bytes.len() {
        return Some(Vec::new());
    }
    let count = r_u16(bytes, base)? as usize;
    if base + 2 + count * 2 > bytes.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let l_off = base + (r_u16(bytes, base + 2 + i * 2)? as usize);
        if l_off + 6 > bytes.len() {
            out.push(Vec::new());
            continue;
        }
        let mut l_type = r_u16(bytes, l_off)?;
        let sub_count = r_u16(bytes, l_off + 4)? as usize;
        if l_off + 6 + sub_count * 2 > bytes.len() {
            out.push(Vec::new());
            continue;
        }
        let mut subs = Vec::new();
        for s in 0..sub_count {
            let mut st_off = l_off + (r_u16(bytes, l_off + 6 + s * 2)? as usize);
            let mut eff_type = l_type;
            if eff_type == 7 && st_off + 8 <= bytes.len() && r_u16(bytes, st_off) == Some(1) {
                eff_type = r_u16(bytes, st_off + 2).unwrap_or(0);
                let ext_rel = r_u32(bytes, st_off + 4).unwrap_or(0) as usize;
                st_off = st_off.saturating_add(ext_rel);
            }
            let _ = &mut l_type;
            if let Some(parsed) = parse_gsub_subtable(bytes, st_off, eff_type) {
                subs.push(parsed);
            }
        }
        out.push(subs);
    }
    Some(out)
}

fn parse_gsub_subtable(bytes: &[u8], off: usize, lookup_type: u16) -> Option<GsubSubtable> {
    if off + 6 > bytes.len() {
        return None;
    }
    let fmt = r_u16(bytes, off)?;
    let cov_off = off + (r_u16(bytes, off + 2)? as usize);
    let coverage = parse_coverage(bytes, cov_off)?;

    match (lookup_type, fmt) {
        (1, 1) => {
            let delta = r_i16(bytes, off + 4)?;
            Some(GsubSubtable::SingleDelta {
                coverage,
                delta_gid: delta,
            })
        }
        (1, 2) => {
            let n = r_u16(bytes, off + 4)? as usize;
            if off + 6 + n * 2 > bytes.len() {
                return None;
            }
            let mut substitutes = Vec::with_capacity(n);
            for i in 0..n {
                substitutes.push(r_u16(bytes, off + 6 + i * 2)?);
            }
            Some(GsubSubtable::SingleMap {
                coverage,
                substitutes,
            })
        }
        (2, 1) | (3, 1) => {
            let set_count = r_u16(bytes, off + 4)? as usize;
            if off + 6 + set_count * 2 > bytes.len() {
                return None;
            }
            let mut seqs = Vec::with_capacity(set_count);
            for i in 0..set_count {
                let s_off = off + (r_u16(bytes, off + 6 + i * 2)? as usize);
                if s_off + 2 > bytes.len() {
                    seqs.push(Vec::new());
                    continue;
                }
                let gn = r_u16(bytes, s_off)? as usize;
                if s_off + 2 + gn * 2 > bytes.len() {
                    seqs.push(Vec::new());
                    continue;
                }
                let mut row = Vec::with_capacity(gn);
                for k in 0..gn {
                    row.push(r_u16(bytes, s_off + 2 + k * 2)?);
                }
                seqs.push(row);
            }
            if lookup_type == 2 {
                Some(GsubSubtable::Multiple {
                    coverage,
                    sequences: seqs,
                })
            } else {
                Some(GsubSubtable::Alternate {
                    coverage,
                    alternates: seqs,
                })
            }
        }
        (4, 1) => {
            let set_count = r_u16(bytes, off + 4)? as usize;
            if off + 6 + set_count * 2 > bytes.len() {
                return None;
            }
            let mut lig_sets = Vec::with_capacity(set_count);
            for i in 0..set_count {
                let ls_off = off + (r_u16(bytes, off + 6 + i * 2)? as usize);
                if ls_off + 2 > bytes.len() {
                    lig_sets.push(Vec::new());
                    continue;
                }
                let lig_count = r_u16(bytes, ls_off)? as usize;
                if ls_off + 2 + lig_count * 2 > bytes.len() {
                    lig_sets.push(Vec::new());
                    continue;
                }
                let mut rules = Vec::with_capacity(lig_count);
                for k in 0..lig_count {
                    let lig_off = ls_off + (r_u16(bytes, ls_off + 2 + k * 2)? as usize);
                    if lig_off + 4 > bytes.len() {
                        continue;
                    }
                    let lig_gid = r_u16(bytes, lig_off)?;
                    let comp_count = (r_u16(bytes, lig_off + 2)? as usize).saturating_sub(1);
                    if lig_off + 4 + comp_count * 2 > bytes.len() {
                        continue;
                    }
                    let mut tail = Vec::with_capacity(comp_count);
                    for c in 0..comp_count {
                        tail.push(r_u16(bytes, lig_off + 4 + c * 2)?);
                    }
                    rules.push((tail, lig_gid));
                }
                lig_sets.push(rules);
            }
            Some(GsubSubtable::Ligature { coverage, lig_sets })
        }
        _ => None,
    }
}

pub(crate) fn parse_coverage(bytes: &[u8], off: usize) -> Option<Vec<u16>> {
    if off + 4 > bytes.len() {
        return None;
    }
    let fmt = r_u16(bytes, off)?;
    let count = r_u16(bytes, off + 2)? as usize;
    match fmt {
        1 => {
            if off + 4 + count * 2 > bytes.len() {
                return None;
            }
            let mut out = Vec::with_capacity(count);
            for i in 0..count {
                out.push(r_u16(bytes, off + 4 + i * 2)?);
            }
            Some(out)
        }
        2 => {
            if off + 4 + count * 6 > bytes.len() {
                return None;
            }
            let mut out = Vec::new();
            for i in 0..count {
                let r = off + 4 + i * 6;
                let g0 = r_u16(bytes, r)?;
                let g1 = r_u16(bytes, r + 2)?;
                if g1 >= g0 && (g1 - g0) <= 16384 {
                    for g in g0..=g1 {
                        out.push(g);
                    }
                }
            }
            Some(out)
        }
        _ => None,
    }
}

pub fn synthesize_gsub_ligature_binary(
    feature_tag: [u8; 4],
    first_gid: u16,
    second_gid: u16,
    lig_gid: u16,
) -> Vec<u8> {
    let mut b = Vec::with_capacity(96);
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&10u16.to_be_bytes());
    b.extend_from_slice(&12u16.to_be_bytes());
    b.extend_from_slice(&26u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&feature_tag);
    b.extend_from_slice(&8u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&4u16.to_be_bytes());
    b.extend_from_slice(&4u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&8u16.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&8u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&14u16.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&first_gid.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&4u16.to_be_bytes());
    b.extend_from_slice(&lig_gid.to_be_bytes());
    b.extend_from_slice(&2u16.to_be_bytes());
    b.extend_from_slice(&second_gid.to_be_bytes());
    b
}

#[inline]
pub(crate) fn r_u16(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 <= b.len() {
        Some(u16::from_be_bytes([b[off], b[off + 1]]))
    } else {
        None
    }
}

#[inline]
pub(crate) fn r_i16(b: &[u8], off: usize) -> Option<i16> {
    if off + 2 <= b.len() {
        Some(i16::from_be_bytes([b[off], b[off + 1]]))
    } else {
        None
    }
}

#[inline]
pub(crate) fn r_u32(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 <= b.len() {
        Some(u32::from_be_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        None
    }
}
