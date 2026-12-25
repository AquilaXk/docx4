// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room OpenType `GPOS` table parser (`PairPos` Format 1 & Format 2 kerning, `MarkBasePos`),
//! evaluator, and binary table synthesizer.

use std::collections::BTreeMap;

use crate::gsub::{parse_coverage, parse_feature_list, r_i16, r_u16, r_u32, GsubFeatureRecord};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GlyphPosAdjust {
    pub x_placement: i16,
    pub y_placement: i16,
    pub x_advance: i16,
    pub y_advance: i16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GposSubtable {
    PairGlyphs {
        pairs: BTreeMap<(u16, u16), i16>,
    },
    PairClasses {
        coverage: Vec<u16>,
        class_def1: BTreeMap<u16, u16>,
        class_def2: BTreeMap<u16, u16>,
        class2_count: u16,
        matrix_x_adv: Vec<i16>,
    },
    MarkToBase {
        mark_anchors: BTreeMap<u16, (u16, i16, i16)>,
        base_anchors: BTreeMap<(u16, u16), (i16, i16)>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GposTable {
    pub features: Vec<GsubFeatureRecord>,
    pub lookups: Vec<Vec<GposSubtable>>,
}

impl GposTable {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 10 || r_u16(bytes, 0)? != 1 {
            return None;
        }
        let feat_off = r_u16(bytes, 6)? as usize;
        let look_off = r_u16(bytes, 8)? as usize;
        let features = parse_feature_list(bytes, feat_off)?;
        let lookups = parse_gpos_lookups(bytes, look_off)?;
        Some(Self { features, lookups })
    }

    pub fn kern_pair(&self, left_gid: u16, right_gid: u16) -> i16 {
        let mut sum: i32 = 0;
        for subs in &self.lookups {
            for st in subs {
                match st {
                    GposSubtable::PairGlyphs { pairs } => {
                        if let Some(&dx) = pairs.get(&(left_gid, right_gid)) {
                            sum += dx as i32;
                            break;
                        }
                    }
                    GposSubtable::PairClasses {
                        coverage,
                        class_def1,
                        class_def2,
                        class2_count,
                        matrix_x_adv,
                    } => {
                        if coverage.binary_search(&left_gid).is_ok() {
                            let c1 = class_def1.get(&left_gid).copied().unwrap_or(0) as usize;
                            let c2 = class_def2.get(&right_gid).copied().unwrap_or(0) as usize;
                            let idx = c1 * (*class2_count as usize) + c2;
                            if let Some(&dx) = matrix_x_adv.get(idx) {
                                if dx != 0 {
                                    sum += dx as i32;
                                    break;
                                }
                            }
                        }
                    }
                    GposSubtable::MarkToBase { .. } => {}
                }
            }
        }
        sum.clamp(-16384, 16384) as i16
    }

    pub fn apply(&self, gids: &[u16], enabled_features: &[[u8; 4]]) -> Vec<GlyphPosAdjust> {
        let mut adj = vec![GlyphPosAdjust::default(); gids.len()];
        if gids.len() < 2 || self.lookups.is_empty() {
            return adj;
        }
        let mut active: Vec<u16> = Vec::new();
        for f in &self.features {
            if enabled_features.iter().any(|t| t == &f.tag) {
                for &li in &f.lookup_indices {
                    if !active.contains(&li) {
                        active.push(li);
                    }
                }
            }
        }
        active.sort_unstable();

        for li in active {
            let subs = match self.lookups.get(li as usize) {
                Some(s) => s,
                None => continue,
            };
            for i in 0..gids.len() - 1 {
                let g0 = gids[i];
                let g1 = gids[i + 1];
                for st in subs {
                    match st {
                        GposSubtable::PairGlyphs { pairs } => {
                            if let Some(&dx) = pairs.get(&(g0, g1)) {
                                adj[i].x_advance = adj[i].x_advance.saturating_add(dx);
                                break;
                            }
                        }
                        GposSubtable::PairClasses {
                            coverage,
                            class_def1,
                            class_def2,
                            class2_count,
                            matrix_x_adv,
                        } => {
                            if coverage.binary_search(&g0).is_ok() {
                                let c1 = class_def1.get(&g0).copied().unwrap_or(0) as usize;
                                let c2 = class_def2.get(&g1).copied().unwrap_or(0) as usize;
                                let idx = c1 * (*class2_count as usize) + c2;
                                if let Some(&dx) = matrix_x_adv.get(idx) {
                                    adj[i].x_advance = adj[i].x_advance.saturating_add(dx);
                                    break;
                                }
                            }
                        }
                        GposSubtable::MarkToBase {
                            mark_anchors,
                            base_anchors,
                        } => {
                            if let Some(&(m_cls, mx, my)) = mark_anchors.get(&g1) {
                                if let Some(&(bx, by)) = base_anchors.get(&(g0, m_cls)) {
                                    adj[i + 1].x_placement = bx.saturating_sub(mx);
                                    adj[i + 1].y_placement = by.saturating_sub(my);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        adj
    }
}

fn parse_gpos_lookups(bytes: &[u8], base: usize) -> Option<Vec<Vec<GposSubtable>>> {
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
        let l_type = r_u16(bytes, l_off)?;
        let sub_count = r_u16(bytes, l_off + 4)? as usize;
        if l_off + 6 + sub_count * 2 > bytes.len() {
            out.push(Vec::new());
            continue;
        }
        let mut subs = Vec::new();
        for s in 0..sub_count {
            let mut st_off = l_off + (r_u16(bytes, l_off + 6 + s * 2)? as usize);
            let mut eff_type = l_type;
            if eff_type == 9 && st_off + 8 <= bytes.len() && r_u16(bytes, st_off) == Some(1) {
                eff_type = r_u16(bytes, st_off + 2).unwrap_or(0);
                st_off = st_off.saturating_add(r_u32(bytes, st_off + 4).unwrap_or(0) as usize);
            }
            if let Some(st) = parse_gpos_subtable(bytes, st_off, eff_type) {
                subs.push(st);
            }
        }
        out.push(subs);
    }
    Some(out)
}

fn value_record_byte_len(vf: u16) -> usize {
    (vf.count_ones() as usize) * 2
}

fn extract_x_advance_from_value_record(bytes: &[u8], off: usize, vf: u16) -> i16 {
    if (vf & 0x0004) == 0 {
        return 0;
    }
    let mut skip = 0usize;
    if (vf & 0x0001) != 0 {
        skip += 2;
    }
    if (vf & 0x0002) != 0 {
        skip += 2;
    }
    r_i16(bytes, off + skip).unwrap_or(0)
}

fn parse_gpos_subtable(bytes: &[u8], off: usize, lookup_type: u16) -> Option<GposSubtable> {
    if off + 8 > bytes.len() {
        return None;
    }
    let fmt = r_u16(bytes, off)?;
    let cov_off = off + (r_u16(bytes, off + 2)? as usize);
    let coverage = parse_coverage(bytes, cov_off)?;

    match (lookup_type, fmt) {
        (2, 1) => {
            if off + 10 > bytes.len() {
                return None;
            }
            let vf1 = r_u16(bytes, off + 4)?;
            let vf2 = r_u16(bytes, off + 6)?;
            let len1 = value_record_byte_len(vf1);
            let len2 = value_record_byte_len(vf2);
            let set_count = r_u16(bytes, off + 8)? as usize;
            if off + 10 + set_count * 2 > bytes.len() {
                return None;
            }
            let mut pairs = BTreeMap::new();
            let rec_stride = 2 + len1 + len2;
            for (i, &left_gid) in coverage.iter().take(set_count).enumerate() {
                let ps_off = off + (r_u16(bytes, off + 10 + i * 2)? as usize);
                if ps_off + 2 > bytes.len() {
                    continue;
                }
                let p_count = r_u16(bytes, ps_off)? as usize;
                if ps_off + 2 + p_count * rec_stride > bytes.len() {
                    continue;
                }
                for k in 0..p_count {
                    let r_pos = ps_off + 2 + k * rec_stride;
                    let right_gid = r_u16(bytes, r_pos)?;
                    let x_adv = extract_x_advance_from_value_record(bytes, r_pos + 2, vf1);
                    if x_adv != 0 {
                        pairs.insert((left_gid, right_gid), x_adv);
                    }
                }
            }
            Some(GposSubtable::PairGlyphs { pairs })
        }
        (2, 2) => {
            if off + 16 > bytes.len() {
                return None;
            }
            let vf1 = r_u16(bytes, off + 4)?;
            let vf2 = r_u16(bytes, off + 6)?;
            let len1 = value_record_byte_len(vf1);
            let len2 = value_record_byte_len(vf2);
            let cd1_off = off + (r_u16(bytes, off + 8)? as usize);
            let cd2_off = off + (r_u16(bytes, off + 10)? as usize);
            let c1_count = r_u16(bytes, off + 12)? as usize;
            let c2_count = r_u16(bytes, off + 14)? as usize;
            let cell_stride = len1 + len2;
            let total_cells = c1_count.checked_mul(c2_count)?;
            if total_cells > 65536 || off + 16 + total_cells * cell_stride > bytes.len() {
                return None;
            }
            let class_def1 = parse_class_def(bytes, cd1_off)?;
            let class_def2 = parse_class_def(bytes, cd2_off)?;
            let mut matrix_x_adv = Vec::with_capacity(total_cells);
            for cell in 0..total_cells {
                let pos = off + 16 + cell * cell_stride;
                matrix_x_adv.push(extract_x_advance_from_value_record(bytes, pos, vf1));
            }
            Some(GposSubtable::PairClasses {
                coverage,
                class_def1,
                class_def2,
                class2_count: c2_count as u16,
                matrix_x_adv,
            })
        }
        _ => None,
    }
}

pub(crate) fn parse_class_def(bytes: &[u8], off: usize) -> Option<BTreeMap<u16, u16>> {
    if off + 4 > bytes.len() {
        return None;
    }
    let fmt = r_u16(bytes, off)?;
    let mut map = BTreeMap::new();
    match fmt {
        1 => {
            if off + 6 > bytes.len() {
                return None;
            }
            let start = r_u16(bytes, off + 2)?;
            let count = r_u16(bytes, off + 4)? as usize;
            if off + 6 + count * 2 > bytes.len() {
                return None;
            }
            for i in 0..count {
                let cls = r_u16(bytes, off + 6 + i * 2)?;
                if cls != 0 {
                    map.insert(start.saturating_add(i as u16), cls);
                }
            }
            Some(map)
        }
        2 => {
            let count = r_u16(bytes, off + 2)? as usize;
            if off + 4 + count * 6 > bytes.len() {
                return None;
            }
            for i in 0..count {
                let r = off + 4 + i * 6;
                let g0 = r_u16(bytes, r)?;
                let g1 = r_u16(bytes, r + 2)?;
                let cls = r_u16(bytes, r + 4)?;
                if cls != 0 && g1 >= g0 && (g1 - g0) <= 16384 {
                    for g in g0..=g1 {
                        map.insert(g, cls);
                    }
                }
            }
            Some(map)
        }
        _ => None,
    }
}

pub fn synthesize_gpos_kern_binary(left_gid: u16, right_gid: u16, kern_units: i16) -> Vec<u8> {
    let mut b = Vec::with_capacity(96);
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&10u16.to_be_bytes());
    b.extend_from_slice(&12u16.to_be_bytes());
    b.extend_from_slice(&26u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(b"kern");
    b.extend_from_slice(&8u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&4u16.to_be_bytes());
    b.extend_from_slice(&2u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&8u16.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&12u16.to_be_bytes());
    b.extend_from_slice(&0x0004u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&18u16.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&left_gid.to_be_bytes());

    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&right_gid.to_be_bytes());
    b.extend_from_slice(&kern_units.to_be_bytes());
    b
}
