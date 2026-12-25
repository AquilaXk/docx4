//! OpenType Variable Font Engine: `STAT` style attributes, `ItemVariationStore` (IVS),
//! `HVAR` horizontal metric deltas, `MVAR` global metric deltas, and `gvar` glyph contour
//! variation deltas with IUP (Interpolation of Untouched Points).

use std::collections::BTreeMap;

use crate::ot_layout::BinReader;

/// Single axis peak/start/end region in normalized design space `[-1.0, 1.0]`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RegionAxisCoords {
    pub start: f32,
    pub peak: f32,
    pub end: f32,
}

/// Multi-axis variation region inside an `ItemVariationStore`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VariationRegion {
    pub axes: Vec<RegionAxisCoords>,
}

impl VariationRegion {
    /// Evaluates the scalar contribution `[0.0, 1.0]` at normalized `coords`.
    pub(crate) fn evaluate_scalar(&self, coords: &[f32]) -> f32 {
        let mut scalar = 1.0f32;
        for (i, axis) in self.axes.iter().enumerate() {
            let v = coords.get(i).copied().unwrap_or(0.0);
            if axis.peak == 0.0 || v == axis.peak {
                continue;
            }
            if axis.start > axis.peak || axis.peak > axis.end {
                return 0.0;
            }
            if (axis.start < 0.0 && axis.end > 0.0) || v <= axis.start || v >= axis.end {
                return 0.0;
            }
            let part = if v < axis.peak {
                (v - axis.start) / (axis.peak - axis.start)
            } else {
                (axis.end - v) / (axis.end - axis.peak)
            };
            scalar *= part;
        }
        scalar
    }
}

/// Single `ItemVariationData` subtable containing delta rows for a subset of regions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemVariationData {
    pub region_indices: Vec<u16>,
    pub delta_sets: Vec<Vec<i32>>,
}

/// Parsed OpenType `ItemVariationStore` shared by `HVAR`, `MVAR`, `GDEF`, and `CFF2`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemVariationStore {
    pub regions: Vec<VariationRegion>,
    pub data_subtables: Vec<ItemVariationData>,
}

impl ItemVariationStore {
    /// Parses an `ItemVariationStore` starting at `base`.
    pub fn parse(r: BinReader<'_>, base: usize) -> Option<Self> {
        let fmt = r.u16_at(base)?;
        if fmt != 1 {
            return None;
        }
        let reg_rel = r.u32_at(base + 2)? as usize;
        let data_cnt = r.u16_at(base + 6)? as usize;
        let regions = parse_region_list(r, base.checked_add(reg_rel)?)?;
        let mut data_subtables = Vec::with_capacity(data_cnt);
        for i in 0..data_cnt {
            let rel = r.u32_at(base + 8 + i * 4)? as usize;
            if rel == 0 {
                data_subtables.push(ItemVariationData::default());
            } else {
                data_subtables.push(parse_item_var_data(r, base.checked_add(rel)?)?);
            }
        }
        Some(Self {
            regions,
            data_subtables,
        })
    }

    /// Computes the interpolated delta for `(outer_idx, inner_idx)` at normalized `coords`.
    pub(crate) fn compute_delta(&self, outer_idx: u16, inner_idx: u16, coords: &[f32]) -> f32 {
        let sub = match self.data_subtables.get(outer_idx as usize) {
            Some(s) => s,
            None => return 0.0,
        };
        let row = match sub.delta_sets.get(inner_idx as usize) {
            Some(row) => row,
            None => return 0.0,
        };
        let mut acc = 0.0f32;
        for (i, &reg_idx) in sub.region_indices.iter().enumerate() {
            let delta = row.get(i).copied().unwrap_or(0) as f32;
            if delta == 0.0 {
                continue;
            }
            if let Some(region) = self.regions.get(reg_idx as usize) {
                acc += delta * region.evaluate_scalar(coords);
            }
        }
        acc
    }
}

fn parse_region_list(r: BinReader<'_>, base: usize) -> Option<Vec<VariationRegion>> {
    let axis_cnt = r.u16_at(base)? as usize;
    let reg_cnt = r.u16_at(base + 2)? as usize;
    let mut regions = Vec::with_capacity(reg_cnt);
    let mut cur = base + 4;
    for _ in 0..reg_cnt {
        let mut axes = Vec::with_capacity(axis_cnt);
        for _ in 0..axis_cnt {
            axes.push(RegionAxisCoords {
                start: r.f2dot14_at(cur)?,
                peak: r.f2dot14_at(cur + 2)?,
                end: r.f2dot14_at(cur + 4)?,
            });
            cur += 6;
        }
        regions.push(VariationRegion { axes });
    }
    Some(regions)
}

fn parse_item_var_data(r: BinReader<'_>, base: usize) -> Option<ItemVariationData> {
    let item_cnt = r.u16_at(base)? as usize;
    let word_delta_raw = r.u16_at(base + 2)?;
    let long_words = (word_delta_raw & 0x8000) != 0;
    let word_cnt = (word_delta_raw & 0x7FFF) as usize;
    let reg_cnt = r.u16_at(base + 4)? as usize;
    let mut region_indices = Vec::with_capacity(reg_cnt);
    for i in 0..reg_cnt {
        region_indices.push(r.u16_at(base + 6 + i * 2)?);
    }
    let mut cur = base + 6 + reg_cnt * 2;
    let mut delta_sets = Vec::with_capacity(item_cnt);
    for _ in 0..item_cnt {
        let row = read_delta_row(r, &mut cur, reg_cnt, word_cnt, long_words)?;
        delta_sets.push(row);
    }
    Some(ItemVariationData {
        region_indices,
        delta_sets,
    })
}

fn read_delta_row(
    r: BinReader<'_>,
    cur: &mut usize,
    reg_cnt: usize,
    word_cnt: usize,
    long_words: bool,
) -> Option<Vec<i32>> {
    let mut row = Vec::with_capacity(reg_cnt);
    for c in 0..reg_cnt {
        let v = if c < word_cnt && long_words {
            let x = r.i32_at(*cur)?;
            *cur += 4;
            x
        } else if c < word_cnt || long_words {
            let x = r.i16_at(*cur)? as i32;
            *cur += 2;
            x
        } else {
            let x = r.i8_at(*cur)? as i32;
            *cur += 1;
            x
        };
        row.push(v);
    }
    Some(row)
}

/// DeltaSetIndexMap mapping glyph IDs to `(outer_index, inner_index)` pairs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeltaSetIndexMap {
    entries: Vec<(u16, u16)>,
}

impl DeltaSetIndexMap {
    /// Parses a DeltaSetIndexMap Format 0 or Format 1 at `base`.
    pub fn parse(r: BinReader<'_>, base: usize) -> Option<Self> {
        let fmt = r.u8_at(base)?;
        let entry_fmt = r.u8_at(base + 1)?;
        let (map_cnt, data_start) = match fmt {
            0 => (r.u16_at(base + 2)? as usize, base + 4),
            1 => (r.u32_at(base + 2)? as usize, base + 6),
            _ => return None,
        };
        let inner_bits = ((entry_fmt & 0x0F) + 1) as u32;
        let entry_size = (((entry_fmt >> 4) & 0x03) + 1) as usize;
        let inner_mask = (1u32 << inner_bits) - 1;
        let mut entries = Vec::with_capacity(map_cnt);
        for i in 0..map_cnt {
            let p = data_start.checked_add(i.checked_mul(entry_size)?)?;
            let raw = read_be_uint(r, p, entry_size)?;
            let outer = (raw >> inner_bits) as u16;
            let inner = (raw & inner_mask) as u16;
            entries.push((outer, inner));
        }
        Some(Self { entries })
    }

    /// Maps `index` to `(outer, inner)`, clamping to the final entry per spec.
    pub(crate) fn map_index(&self, index: u16) -> (u16, u16) {
        if self.entries.is_empty() {
            return (0, index);
        }
        let i = (index as usize).min(self.entries.len() - 1);
        self.entries[i]
    }
}

fn read_be_uint(r: BinReader<'_>, off: usize, size: usize) -> Option<u32> {
    let mut acc = 0u32;
    for k in 0..size {
        acc = (acc << 8) | (r.u8_at(off + k)? as u32);
    }
    Some(acc)
}

/// Parsed OpenType `HVAR` (Horizontal Metrics Variations) table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HvarTable {
    pub store: ItemVariationStore,
    pub advance_map: Option<DeltaSetIndexMap>,
    pub lsb_map: Option<DeltaSetIndexMap>,
    pub rsb_map: Option<DeltaSetIndexMap>,
}

impl HvarTable {
    /// Parses a binary `HVAR` table.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let r = BinReader::new(bytes);
        if bytes.len() < 20 || r.u16_at(0)? != 1 {
            return None;
        }
        let store = ItemVariationStore::parse(r, r.u32_at(4)? as usize)?;
        let adv_off = r.u32_at(8)? as usize;
        let lsb_off = r.u32_at(12)? as usize;
        let rsb_off = r.u32_at(16)? as usize;
        Some(Self {
            store,
            advance_map: if adv_off != 0 {
                DeltaSetIndexMap::parse(r, adv_off)
            } else {
                None
            },
            lsb_map: if lsb_off != 0 {
                DeltaSetIndexMap::parse(r, lsb_off)
            } else {
                None
            },
            rsb_map: if rsb_off != 0 {
                DeltaSetIndexMap::parse(r, rsb_off)
            } else {
                None
            },
        })
    }

    /// Evaluates the rounded advance width delta for `gid` at normalized `coords`.
    pub fn advance_delta(&self, gid: u16, coords: &[f32]) -> i32 {
        let (outer, inner) = match &self.advance_map {
            Some(m) => m.map_index(gid),
            None => (0, gid),
        };
        self.store.compute_delta(outer, inner, coords).round() as i32
    }

    /// Evaluates the rounded left-side-bearing delta for `gid` at normalized `coords`.
    pub fn lsb_delta(&self, gid: u16, coords: &[f32]) -> Option<i32> {
        let m = self.lsb_map.as_ref()?;
        let (outer, inner) = m.map_index(gid);
        Some(self.store.compute_delta(outer, inner, coords).round() as i32)
    }
}

/// Parsed OpenType `MVAR` (Metrics Variations) table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MvarTable {
    pub store: ItemVariationStore,
    pub value_records: BTreeMap<[u8; 4], (u16, u16)>,
}

impl MvarTable {
    /// Parses a binary `MVAR` table.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let r = BinReader::new(bytes);
        if bytes.len() < 12 || r.u16_at(0)? != 1 {
            return None;
        }
        let rec_size = r.u16_at(6)? as usize;
        let rec_cnt = r.u16_at(8)? as usize;
        let store_off = r.u16_at(10)? as usize;
        if rec_size < 8 {
            return None;
        }
        let store = ItemVariationStore::parse(r, store_off)?;
        let mut value_records = BTreeMap::new();
        for i in 0..rec_cnt {
            let p = 12 + i * rec_size;
            let tag = r.tag_at(p)?;
            let outer = r.u16_at(p + 4)?;
            let inner = r.u16_at(p + 6)?;
            value_records.insert(tag, (outer, inner));
        }
        Some(Self {
            store,
            value_records,
        })
    }

    /// Evaluates the rounded metric delta for a 4-byte `MVAR` tag (e.g. `b"hasc"`, `b"xhgt"`).
    pub fn metric_delta(&self, tag: &[u8; 4], coords: &[f32]) -> i32 {
        match self.value_records.get(tag) {
            Some(&(outer, inner)) => self.store.compute_delta(outer, inner, coords).round() as i32,
            None => 0,
        }
    }
}

/// Design axis record from the OpenType `STAT` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatDesignAxis {
    pub tag: [u8; 4],
    pub axis_name_id: u16,
    pub axis_ordering: u16,
}

/// Axis value entry from the OpenType `STAT` table (Formats 1..4).
#[derive(Debug, Clone, PartialEq)]
pub enum StatAxisValue {
    Format1 {
        axis_index: u16,
        flags: u16,
        value_name_id: u16,
        value: f32,
    },
    Format2 {
        axis_index: u16,
        flags: u16,
        value_name_id: u16,
        nominal_value: f32,
        range_min: f32,
        range_max: f32,
    },
    Format3 {
        axis_index: u16,
        flags: u16,
        value_name_id: u16,
        value: f32,
        linked_value: f32,
    },
    Format4 {
        flags: u16,
        value_name_id: u16,
        axis_values: Vec<(u16, f32)>,
    },
}

/// Parsed OpenType `STAT` (Style Attributes) table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatTable {
    pub design_axes: Vec<StatDesignAxis>,
    pub axis_values: Vec<StatAxisValue>,
    pub elided_fallback_name_id: Option<u16>,
}

impl StatTable {
    /// Parses a binary `STAT` v1.1 or v1.2 table.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let r = BinReader::new(bytes);
        if bytes.len() < 18 || r.u16_at(0)? != 1 {
            return None;
        }
        let minor = r.u16_at(2)?;
        let axis_size = r.u16_at(4)? as usize;
        let axis_cnt = r.u16_at(6)? as usize;
        let axes_off = r.u32_at(8)? as usize;
        let val_cnt = r.u16_at(12)? as usize;
        let vals_off = r.u32_at(14)? as usize;
        let elided_fallback_name_id = if minor >= 1 && bytes.len() >= 20 {
            r.u16_at(18)
        } else {
            None
        };
        let design_axes = parse_stat_axes(r, axes_off, axis_cnt, axis_size)?;
        let axis_values = parse_stat_values(r, vals_off, val_cnt)?;
        Some(Self {
            design_axes,
            axis_values,
            elided_fallback_name_id,
        })
    }

    /// Resolves matching non-elidable style `name_id`s for a user-space coordinate map.
    pub fn match_style_name_ids(&self, user_coords: &[([u8; 4], f32)]) -> Vec<u16> {
        let mut matched = Vec::new();
        for av in &self.axis_values {
            if let Some((order, name_id, elidable)) = self.eval_axis_value(av, user_coords) {
                if !elidable {
                    matched.push((order, name_id));
                }
            }
        }
        matched.sort_by_key(|&(ord, _)| ord);
        let mut out: Vec<u16> = matched.into_iter().map(|(_, nid)| nid).collect();
        if out.is_empty() {
            if let Some(fb) = self.elided_fallback_name_id {
                out.push(fb);
            }
        }
        out
    }

    fn lookup_stat_axis(&self, ax_idx: u16, user_coords: &[([u8; 4], f32)]) -> Option<(u16, f32)> {
        let ax = self.design_axes.get(ax_idx as usize)?;
        let val = user_coords
            .iter()
            .find(|(t, _)| *t == ax.tag)
            .map(|(_, v)| *v)?;
        Some((ax.axis_ordering, val))
    }

    fn eval_axis_value(
        &self,
        av: &StatAxisValue,
        user_coords: &[([u8; 4], f32)],
    ) -> Option<(u16, u16, bool)> {
        match av {
            StatAxisValue::Format1 {
                axis_index,
                flags,
                value_name_id,
                value,
            }
            | StatAxisValue::Format3 {
                axis_index,
                flags,
                value_name_id,
                value,
                ..
            } => {
                let (ord, v) = self.lookup_stat_axis(*axis_index, user_coords)?;
                ((v - value).abs() < 1e-3).then_some((ord, *value_name_id, (flags & 2) != 0))
            }
            StatAxisValue::Format2 {
                axis_index,
                flags,
                value_name_id,
                range_min,
                range_max,
                ..
            } => {
                let (ord, v) = self.lookup_stat_axis(*axis_index, user_coords)?;
                (v >= *range_min && v <= *range_max).then_some((
                    ord,
                    *value_name_id,
                    (flags & 2) != 0,
                ))
            }
            StatAxisValue::Format4 {
                flags,
                value_name_id,
                axis_values,
            } => {
                let mut min_ord = u16::MAX;
                for &(ax_idx, expected) in axis_values {
                    let (ord, v) = self.lookup_stat_axis(ax_idx, user_coords)?;
                    if (v - expected).abs() >= 1e-3 {
                        return None;
                    }
                    min_ord = min_ord.min(ord);
                }
                Some((min_ord, *value_name_id, (flags & 2) != 0))
            }
        }
    }
}

fn parse_stat_axes(
    r: BinReader<'_>,
    base: usize,
    cnt: usize,
    size: usize,
) -> Option<Vec<StatDesignAxis>> {
    if size < 8 {
        return None;
    }
    let mut axes = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let p = base.checked_add(i.checked_mul(size)?)?;
        axes.push(StatDesignAxis {
            tag: r.tag_at(p)?,
            axis_name_id: r.u16_at(p + 4)?,
            axis_ordering: r.u16_at(p + 6)?,
        });
    }
    Some(axes)
}

fn parse_stat_values(r: BinReader<'_>, base: usize, cnt: usize) -> Option<Vec<StatAxisValue>> {
    if cnt == 0 || base == 0 {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let v_off = base.checked_add(r.u16_at(base + i * 2)? as usize)?;
        if let Some(av) = parse_one_stat_value(r, v_off) {
            out.push(av);
        }
    }
    Some(out)
}

fn parse_one_stat_value(r: BinReader<'_>, off: usize) -> Option<StatAxisValue> {
    let fmt = r.u16_at(off)?;
    match fmt {
        1 => Some(StatAxisValue::Format1 {
            axis_index: r.u16_at(off + 2)?,
            flags: r.u16_at(off + 4)?,
            value_name_id: r.u16_at(off + 6)?,
            value: r.fixed16_16_at(off + 8)?,
        }),
        2 => Some(StatAxisValue::Format2 {
            axis_index: r.u16_at(off + 2)?,
            flags: r.u16_at(off + 4)?,
            value_name_id: r.u16_at(off + 6)?,
            nominal_value: r.fixed16_16_at(off + 8)?,
            range_min: r.fixed16_16_at(off + 12)?,
            range_max: r.fixed16_16_at(off + 16)?,
        }),
        3 => Some(StatAxisValue::Format3 {
            axis_index: r.u16_at(off + 2)?,
            flags: r.u16_at(off + 4)?,
            value_name_id: r.u16_at(off + 6)?,
            value: r.fixed16_16_at(off + 8)?,
            linked_value: r.fixed16_16_at(off + 12)?,
        }),
        4 => {
            let ac = r.u16_at(off + 2)? as usize;
            let flags = r.u16_at(off + 4)?;
            let value_name_id = r.u16_at(off + 6)?;
            let mut axis_values = Vec::with_capacity(ac);
            for k in 0..ac {
                let p = off + 8 + k * 6;
                axis_values.push((r.u16_at(p)?, r.fixed16_16_at(p + 2)?));
            }
            Some(StatAxisValue::Format4 {
                flags,
                value_name_id,
                axis_values,
            })
        }
        _ => None,
    }
}

/// Parsed OpenType `gvar` (Glyph Variations) table header & glyph data index.
#[derive(Debug, Clone, PartialEq)]
pub struct GvarTable {
    pub axis_count: u16,
    pub glyph_count: u16,
    pub shared_tuples: Vec<Vec<f32>>,
    pub glyph_var_data_offsets: Vec<usize>,
    pub raw_data: Vec<u8>,
}

/// Single tuple variation delta record parsed for a glyph.
#[derive(Debug, Clone, PartialEq)]
pub struct TupleVariation {
    pub peak: Vec<f32>,
    pub intermediate_start: Option<Vec<f32>>,
    pub intermediate_end: Option<Vec<f32>>,
    pub points: Option<Vec<u16>>,
    pub deltas_x: Vec<i16>,
    pub deltas_y: Vec<i16>,
}

impl GvarTable {
    /// Parses a binary `gvar` table.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let r = BinReader::new(bytes);
        if bytes.len() < 20 || r.u16_at(0)? != 1 {
            return None;
        }
        let axis_count = r.u16_at(4)?;
        let shared_cnt = r.u16_at(6)? as usize;
        let shared_off = r.u32_at(8)? as usize;
        let glyph_count = r.u16_at(12)?;
        let flags = r.u16_at(14)?;
        let data_base = r.u32_at(16)? as usize;
        let shared_tuples = parse_shared_tuples(r, shared_off, shared_cnt, axis_count as usize)?;
        let long_offsets = (flags & 1) != 0;
        let glyph_var_data_offsets =
            parse_gvar_offsets(r, 20, glyph_count as usize, long_offsets, data_base)?;
        Some(Self {
            axis_count,
            glyph_count,
            shared_tuples,
            glyph_var_data_offsets,
            raw_data: bytes.to_vec(),
        })
    }

    /// Computes `(dx, dy)` deltas for every contour point plus 4 phantom points of `gid`.
    pub fn compute_glyph_deltas(
        &self,
        gid: u16,
        orig_points: &[(f32, f32)],
        contour_ends: &[usize],
        coords: &[f32],
    ) -> Vec<(f32, f32)> {
        let total_pts = orig_points.len();
        let mut acc = vec![(0.0f32, 0.0f32); total_pts];
        let g = gid as usize;
        if g + 1 >= self.glyph_var_data_offsets.len() {
            return acc;
        }
        let start = self.glyph_var_data_offsets[g];
        let end = self.glyph_var_data_offsets[g + 1];
        if start >= end || end > self.raw_data.len() {
            return acc;
        }
        let tuples = match self.parse_glyph_tuples(&self.raw_data[start..end], total_pts) {
            Some(t) => t,
            None => return acc,
        };
        for tv in &tuples {
            let scalar = eval_tuple_scalar(tv, coords);
            if scalar == 0.0 {
                continue;
            }
            let resolved = resolve_tuple_deltas(tv, orig_points, contour_ends);
            for (i, &(dx, dy)) in resolved.iter().enumerate().take(total_pts) {
                acc[i].0 += dx * scalar;
                acc[i].1 += dy * scalar;
            }
        }
        acc
    }

    fn parse_glyph_tuples(&self, slice: &[u8], total_pts: usize) -> Option<Vec<TupleVariation>> {
        let r = BinReader::new(slice);
        let tv_cnt_raw = r.u16_at(0)?;
        let has_shared_pts = (tv_cnt_raw & 0x8000) != 0;
        let tv_cnt = (tv_cnt_raw & 0x0FFF) as usize;
        let mut data_off = r.u16_at(2)? as usize;
        let mut hdr_pos = 4usize;

        let shared_pts = if has_shared_pts {
            let (pts, consumed) = unpack_packed_points(slice, data_off)?;
            data_off = data_off.checked_add(consumed)?;
            pts
        } else {
            None
        };

        let mut out = Vec::with_capacity(tv_cnt);
        for _ in 0..tv_cnt {
            let (tv, next_hdr, next_data) =
                self.parse_one_tuple(slice, hdr_pos, data_off, &shared_pts, total_pts)?;
            out.push(tv);
            hdr_pos = next_hdr;
            data_off = next_data;
        }
        Some(out)
    }

    fn parse_one_tuple(
        &self,
        slice: &[u8],
        hdr_pos: usize,
        data_off: usize,
        shared_pts: &Option<Vec<u16>>,
        total_pts: usize,
    ) -> Option<(TupleVariation, usize, usize)> {
        let r = BinReader::new(slice);
        let var_data_size = r.u16_at(hdr_pos)? as usize;
        let tuple_idx = r.u16_at(hdr_pos + 2)?;
        let (peak, intermediate_start, intermediate_end, next_hdr) =
            self.parse_tuple_coords(r, hdr_pos + 4, tuple_idx)?;
        let next_data = data_off.checked_add(var_data_size)?;
        if next_data > slice.len() {
            return None;
        }
        let mut d_pos = data_off;
        let points = if (tuple_idx & 0x2000) != 0 {
            let (pts, consumed) = unpack_packed_points(slice, d_pos)?;
            d_pos = d_pos.checked_add(consumed)?;
            pts
        } else {
            shared_pts.clone()
        };
        let n_deltas = points.as_ref().map(|p| p.len()).unwrap_or(total_pts);
        let (deltas_x, used_x) = unpack_packed_deltas(slice, d_pos, n_deltas)?;
        let (deltas_y, _) = unpack_packed_deltas(slice, d_pos + used_x, n_deltas)?;
        Some((
            TupleVariation {
                peak,
                intermediate_start,
                intermediate_end,
                points,
                deltas_x,
                deltas_y,
            },
            next_hdr,
            next_data,
        ))
    }

    fn parse_tuple_coords(
        &self,
        r: BinReader<'_>,
        mut hdr_pos: usize,
        tuple_idx: u16,
    ) -> Option<ParsedTupleCoords> {
        let ac = self.axis_count as usize;
        let peak = if (tuple_idx & 0x8000) != 0 {
            let p = read_f2dot14_tuple(r, hdr_pos, ac)?;
            hdr_pos += ac * 2;
            p
        } else {
            self.shared_tuples
                .get((tuple_idx & 0x0FFF) as usize)?
                .clone()
        };
        let (start, end) = if (tuple_idx & 0x4000) != 0 {
            let st = read_f2dot14_tuple(r, hdr_pos, ac)?;
            let en = read_f2dot14_tuple(r, hdr_pos + ac * 2, ac)?;
            hdr_pos += ac * 4;
            (Some(st), Some(en))
        } else {
            (None, None)
        };
        Some((peak, start, end, hdr_pos))
    }
}

fn parse_shared_tuples(
    r: BinReader<'_>,
    base: usize,
    cnt: usize,
    axis_cnt: usize,
) -> Option<Vec<Vec<f32>>> {
    let mut out = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let p = base.checked_add(i.checked_mul(axis_cnt)?.checked_mul(2)?)?;
        out.push(read_f2dot14_tuple(r, p, axis_cnt)?);
    }
    Some(out)
}

fn read_f2dot14_tuple(r: BinReader<'_>, off: usize, count: usize) -> Option<Vec<f32>> {
    let mut v = Vec::with_capacity(count);
    for i in 0..count {
        v.push(r.f2dot14_at(off + i * 2)?);
    }
    Some(v)
}

fn parse_gvar_offsets(
    r: BinReader<'_>,
    arr_off: usize,
    glyph_cnt: usize,
    long_offsets: bool,
    data_base: usize,
) -> Option<Vec<usize>> {
    let mut offs = Vec::with_capacity(glyph_cnt + 1);
    for i in 0..=glyph_cnt {
        let rel = if long_offsets {
            r.u32_at(arr_off + i * 4)? as usize
        } else {
            (r.u16_at(arr_off + i * 2)? as usize) * 2
        };
        offs.push(data_base.checked_add(rel)?);
    }
    Some(offs)
}

fn unpack_packed_points(slice: &[u8], off: usize) -> Option<(Option<Vec<u16>>, usize)> {
    let b0 = *slice.get(off)?;
    if b0 == 0 {
        return Some((None, 1));
    }
    let (total, mut pos) = if (b0 & 0x80) != 0 {
        let b1 = *slice.get(off + 1)?;
        ((((b0 & 0x7F) as usize) << 8) | (b1 as usize), off + 2)
    } else {
        (b0 as usize, off + 1)
    };
    let mut pts = Vec::with_capacity(total);
    let mut cur: u16 = 0;
    while pts.len() < total {
        let ctrl = *slice.get(pos)?;
        pos += 1;
        let run_len = ((ctrl & 0x7F) as usize) + 1;
        let is_words = (ctrl & 0x80) != 0;
        for _ in 0..run_len {
            if pts.len() >= total {
                break;
            }
            let delta = if is_words {
                let hi = *slice.get(pos)? as u16;
                let lo = *slice.get(pos + 1)? as u16;
                pos += 2;
                (hi << 8) | lo
            } else {
                let d = *slice.get(pos)? as u16;
                pos += 1;
                d
            };
            cur = cur.wrapping_add(delta);
            pts.push(cur);
        }
    }
    Some((Some(pts), pos - off))
}

fn unpack_packed_deltas(slice: &[u8], off: usize, count: usize) -> Option<(Vec<i16>, usize)> {
    let mut out = Vec::with_capacity(count);
    let mut pos = off;
    while out.len() < count {
        let ctrl = *slice.get(pos)?;
        pos += 1;
        let run_len = ((ctrl & 0x3F) as usize) + 1;
        let is_zero = (ctrl & 0x80) != 0;
        let is_words = (ctrl & 0x40) != 0;
        for _ in 0..run_len {
            if out.len() >= count {
                break;
            }
            if is_zero {
                out.push(0);
            } else if is_words {
                let b0 = *slice.get(pos)?;
                let b1 = *slice.get(pos + 1)?;
                pos += 2;
                out.push(i16::from_be_bytes([b0, b1]));
            } else {
                let d = *slice.get(pos)? as i8;
                pos += 1;
                out.push(d as i16);
            }
        }
    }
    Some((out, pos - off))
}

fn eval_tuple_scalar(tv: &TupleVariation, coords: &[f32]) -> f32 {
    let mut scalar = 1.0f32;
    for (i, &peak) in tv.peak.iter().enumerate() {
        if peak == 0.0 {
            continue;
        }
        let v = coords.get(i).copied().unwrap_or(0.0);
        if v == peak {
            continue;
        }
        let (start, end) = match (&tv.intermediate_start, &tv.intermediate_end) {
            (Some(s), Some(e)) => (
                s.get(i).copied().unwrap_or(0.0),
                e.get(i).copied().unwrap_or(0.0),
            ),
            _ => (peak.min(0.0), peak.max(0.0)),
        };
        if v <= start || v >= end {
            return 0.0;
        }
        let part = if v < peak {
            (v - start) / (peak - start)
        } else {
            (end - v) / (end - peak)
        };
        scalar *= part;
    }
    scalar
}

type ParsedTupleCoords = (Vec<f32>, Option<Vec<f32>>, Option<Vec<f32>>, usize);

fn resolve_tuple_deltas(
    tv: &TupleVariation,
    orig: &[(f32, f32)],
    contour_ends: &[usize],
) -> Vec<(f32, f32)> {
    let n = orig.len();
    let mut deltas = vec![(0.0f32, 0.0f32); n];
    let Some(ref pts) = tv.points else {
        for (slot, (&dx, &dy)) in deltas
            .iter_mut()
            .zip(tv.deltas_x.iter().zip(tv.deltas_y.iter()))
        {
            *slot = (dx as f32, dy as f32);
        }
        return deltas;
    };
    let mut touched = vec![false; n];
    for (k, &pidx) in pts.iter().enumerate() {
        let p = pidx as usize;
        if p < n {
            touched[p] = true;
            deltas[p] = (
                tv.deltas_x.get(k).copied().unwrap_or(0) as f32,
                tv.deltas_y.get(k).copied().unwrap_or(0) as f32,
            );
        }
    }
    let mut start = 0usize;
    for &end in contour_ends {
        if end < n && start <= end {
            iup_contour(
                &orig[start..=end],
                &touched[start..=end],
                &mut deltas[start..=end],
            );
        }
        start = end + 1;
    }
    deltas
}

fn iup_contour(orig: &[(f32, f32)], touched: &[bool], deltas: &mut [(f32, f32)]) {
    let m = orig.len();
    let touched_indices: Vec<usize> = (0..m).filter(|&i| touched[i]).collect();
    if touched_indices.is_empty() {
        return;
    }
    if touched_indices.len() == 1 {
        let d = deltas[touched_indices[0]];
        for i in 0..m {
            if !touched[i] {
                deltas[i] = d;
            }
        }
        return;
    }
    for k in 0..touched_indices.len() {
        let i0 = touched_indices[k];
        let i1 = touched_indices[(k + 1) % touched_indices.len()];
        let mut p = (i0 + 1) % m;
        while p != i1 {
            let dx = iup_axis(
                orig[p].0,
                orig[i0].0,
                orig[i1].0,
                deltas[i0].0,
                deltas[i1].0,
            );
            let dy = iup_axis(
                orig[p].1,
                orig[i0].1,
                orig[i1].1,
                deltas[i0].1,
                deltas[i1].1,
            );
            deltas[p] = (dx, dy);
            p = (p + 1) % m;
        }
    }
}

fn iup_axis(coord: f32, c0: f32, c1: f32, d0: f32, d1: f32) -> f32 {
    if (c0 - c1).abs() < 1e-6 {
        return if (d0 - d1).abs() < 1e-6 { d0 } else { 0.0 };
    }
    let (lo, hi, d_lo, d_hi) = if c0 < c1 {
        (c0, c1, d0, d1)
    } else {
        (c1, c0, d1, d0)
    };
    if coord <= lo {
        d_lo
    } else if coord >= hi {
        d_hi
    } else {
        let t = (coord - lo) / (hi - lo);
        d_lo + t * (d_hi - d_lo)
    }
}

/// Synthesizes a valid binary `HVAR` table with 1 axis `(0.0, 1.0, 1.0)` and per-glyph advance deltas.
pub fn synthesize_hvar_binary(glyph_deltas: &[i16]) -> Vec<u8> {
    let mut ivs = Vec::new();
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&12u32.to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&22u32.to_be_bytes());

    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&0i16.to_be_bytes());
    ivs.extend_from_slice(&16384i16.to_be_bytes());
    ivs.extend_from_slice(&16384i16.to_be_bytes());

    ivs.extend_from_slice(&(glyph_deltas.len() as u16).to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&0u16.to_be_bytes());
    for &d in glyph_deltas {
        ivs.extend_from_slice(&d.to_be_bytes());
    }

    let mut out = Vec::with_capacity(20 + ivs.len());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&20u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&ivs);
    out
}

/// Synthesizes a valid binary `MVAR` table with 1 axis `(0.0, 1.0, 1.0)` and tagged deltas.
pub fn synthesize_mvar_binary(records: &[([u8; 4], i16)]) -> Vec<u8> {
    let header_len = 12 + records.len() * 8;
    let mut ivs = Vec::new();
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&12u32.to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&22u32.to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&0i16.to_be_bytes());
    ivs.extend_from_slice(&16384i16.to_be_bytes());
    ivs.extend_from_slice(&16384i16.to_be_bytes());
    ivs.extend_from_slice(&(records.len() as u16).to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&1u16.to_be_bytes());
    ivs.extend_from_slice(&0u16.to_be_bytes());
    for &(_, d) in records {
        ivs.extend_from_slice(&d.to_be_bytes());
    }

    let mut out = Vec::with_capacity(header_len + ivs.len());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&8u16.to_be_bytes());
    out.extend_from_slice(&(records.len() as u16).to_be_bytes());
    out.extend_from_slice(&(header_len as u16).to_be_bytes());
    for (idx, &(tag, _)) in records.iter().enumerate() {
        out.extend_from_slice(&tag);
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&(idx as u16).to_be_bytes());
    }
    out.extend_from_slice(&ivs);
    out
}
