// SPDX-License-Identifier: MIT OR Apache-2.0
//! OpenType Variable Fonts (`fvar`, `avar`) axis normalization and `OS/2` `PANOSE` visual classifier.

#[derive(Debug, Clone, PartialEq)]
pub struct VariationAxisRecord {
    pub tag: [u8; 4],
    pub min_value: f32,
    pub default_value: f32,
    pub max_value: f32,
    pub flags: u16,
    pub axis_name_id: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NamedInstanceRecord {
    pub subfamily_name_id: u16,
    pub flags: u16,
    pub coordinates: Vec<f32>,
    pub postscript_name_id: Option<u16>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FvarTable {
    pub axes: Vec<VariationAxisRecord>,
    pub instances: Vec<NamedInstanceRecord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AvarSegmentMap {
    pub pairs: Vec<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AvarTable {
    pub axis_maps: Vec<AvarSegmentMap>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panose10(pub [u8; 10]);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Os2Metrics {
    pub version: u16,
    pub weight_class: u16,
    pub width_class: u16,
    pub fs_type: u16,
    pub fs_selection: u16,
    pub panose: Panose10,
    pub typo_ascender: i16,
    pub typo_descender: i16,
    pub typo_line_gap: i16,
    pub win_ascent: u16,
    pub win_descent: u16,
    pub sx_height: i16,
    pub s_cap_height: i16,
    pub strikeout_size: i16,
    pub strikeout_position: i16,
}

fn r_u16(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 <= b.len() {
        Some(u16::from_be_bytes([b[off], b[off + 1]]))
    } else {
        None
    }
}

fn r_i16(b: &[u8], off: usize) -> Option<i16> {
    r_u16(b, off).map(|v| v as i16)
}

fn r_fixed_16_16(b: &[u8], off: usize) -> Option<f32> {
    if off + 4 <= b.len() {
        let raw = i32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]);
        Some((raw as f32) / 65536.0)
    } else {
        None
    }
}

fn r_f2dot14(b: &[u8], off: usize) -> Option<f32> {
    r_i16(b, off).map(|v| (v as f32) / 16384.0)
}

impl FvarTable {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let major = r_u16(data, 0)?;
        if major != 1 {
            return None;
        }
        let axes_array_offset = r_u16(data, 4)? as usize;
        let axis_count = r_u16(data, 8)? as usize;
        let axis_size = r_u16(data, 10)? as usize;
        let instance_count = r_u16(data, 12)? as usize;
        let instance_size = r_u16(data, 14)? as usize;
        if axis_size < 20 {
            return None;
        }

        let mut axes = Vec::with_capacity(axis_count);
        for i in 0..axis_count {
            let off = axes_array_offset + i * axis_size;
            if off + 20 > data.len() {
                return None;
            }
            let tag = [data[off], data[off + 1], data[off + 2], data[off + 3]];
            axes.push(VariationAxisRecord {
                tag,
                min_value: r_fixed_16_16(data, off + 4)?,
                default_value: r_fixed_16_16(data, off + 8)?,
                max_value: r_fixed_16_16(data, off + 12)?,
                flags: r_u16(data, off + 16)?,
                axis_name_id: r_u16(data, off + 18)?,
            });
        }

        let inst_base = axes_array_offset + axis_count * axis_size;
        let mut instances = Vec::with_capacity(instance_count);
        let expected_coords_bytes = axis_count * 4;
        if instance_size >= 4 + expected_coords_bytes {
            for i in 0..instance_count {
                let off = inst_base + i * instance_size;
                if off + instance_size > data.len() {
                    break;
                }
                let subfamily_name_id = r_u16(data, off)?;
                let flags = r_u16(data, off + 2)?;
                let mut coordinates = Vec::with_capacity(axis_count);
                for a in 0..axis_count {
                    coordinates.push(r_fixed_16_16(data, off + 4 + a * 4)?);
                }
                let postscript_name_id = if instance_size >= 6 + expected_coords_bytes {
                    r_u16(data, off + 4 + expected_coords_bytes)
                } else {
                    None
                };
                instances.push(NamedInstanceRecord {
                    subfamily_name_id,
                    flags,
                    coordinates,
                    postscript_name_id,
                });
            }
        }

        Some(Self { axes, instances })
    }

    pub fn normalize_coordinates(
        &self,
        user_coords: &[(&[u8; 4], f32)],
        avar: Option<&AvarTable>,
    ) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.axes.len());
        for (idx, axis) in self.axes.iter().enumerate() {
            let val = user_coords
                .iter()
                .find(|(t, _)| *t == &axis.tag)
                .map(|(_, v)| *v)
                .unwrap_or(axis.default_value)
                .clamp(axis.min_value, axis.max_value);
            let mut norm = if (val - axis.default_value).abs() < 1e-6 {
                0.0
            } else if val < axis.default_value {
                let denom = axis.default_value - axis.min_value;
                if denom > 0.0 {
                    (val - axis.default_value) / denom
                } else {
                    0.0
                }
            } else {
                let denom = axis.max_value - axis.default_value;
                if denom > 0.0 {
                    (val - axis.default_value) / denom
                } else {
                    0.0
                }
            };
            norm = norm.clamp(-1.0, 1.0);
            if let Some(av) = avar {
                if let Some(seg) = av.axis_maps.get(idx) {
                    norm = seg.apply(norm);
                }
            }
            out.push(norm);
        }
        out
    }
}

impl AvarSegmentMap {
    pub fn apply(&self, v: f32) -> f32 {
        if self.pairs.is_empty() {
            return v;
        }
        if v <= self.pairs[0].0 {
            return self.pairs[0].1;
        }
        for w in self.pairs.windows(2) {
            let (x0, y0) = w[0];
            let (x1, y1) = w[1];
            if v >= x0 && v <= x1 {
                let span = x1 - x0;
                if span.abs() < 1e-6 {
                    return y0;
                }
                let t = (v - x0) / span;
                return y0 + t * (y1 - y0);
            }
        }
        self.pairs[self.pairs.len() - 1].1
    }
}

impl AvarTable {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let major = r_u16(data, 0)?;
        if major != 1 {
            return None;
        }
        let axis_count = r_u16(data, 6)? as usize;
        let mut off = 8usize;
        let mut axis_maps = Vec::with_capacity(axis_count);
        for _ in 0..axis_count {
            let pair_count = r_u16(data, off)? as usize;
            off += 2;
            let mut pairs = Vec::with_capacity(pair_count);
            for _ in 0..pair_count {
                let from_c = r_f2dot14(data, off)?;
                let to_c = r_f2dot14(data, off + 2)?;
                off += 4;
                pairs.push((from_c, to_c));
            }
            axis_maps.push(AvarSegmentMap { pairs });
        }
        Some(Self { axis_maps })
    }
}

impl Panose10 {
    pub fn is_monospace(&self) -> bool {
        self.0[0] == 2 && self.0[3] == 9
    }

    pub fn is_serif(&self) -> bool {
        self.0[0] == 2 && (2..=10).contains(&self.0[1])
    }

    pub fn is_sans_serif(&self) -> bool {
        self.0[0] == 2 && (11..=15).contains(&self.0[1])
    }

    pub fn visual_distance(&self, other: &Self) -> u32 {
        if self.0[0] != 0 && other.0[0] != 0 && self.0[0] != other.0[0] {
            return 10_000;
        }
        let weights: [u32; 10] = [50, 18, 14, 22, 8, 6, 5, 5, 5, 6];
        let mut acc = 0u32;
        for (i, &weight) in weights.iter().enumerate() {
            let a = self.0[i] as i32;
            let b = other.0[i] as i32;
            if a == 0 || b == 0 {
                acc += weight * 2;
            } else {
                let d = (a - b).unsigned_abs();
                acc += weight * d * d;
            }
        }
        acc
    }
}

impl Os2Metrics {
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 78 {
            return None;
        }
        let version = r_u16(data, 0)?;
        let weight_class = r_u16(data, 4)?;
        let width_class = r_u16(data, 6)?;
        let fs_type = r_u16(data, 8)?;
        let strikeout_size = r_i16(data, 26)?;
        let strikeout_position = r_i16(data, 28)?;
        let mut pan = [0u8; 10];
        pan.copy_from_slice(&data[32..42]);
        let fs_selection = r_u16(data, 62)?;
        let typo_ascender = r_i16(data, 68)?;
        let typo_descender = r_i16(data, 70)?;
        let typo_line_gap = r_i16(data, 72)?;
        let win_ascent = r_u16(data, 74)?;
        let win_descent = r_u16(data, 76)?;
        let (sx_height, s_cap_height) = if version >= 2 && data.len() >= 90 {
            (r_i16(data, 86).unwrap_or(0), r_i16(data, 88).unwrap_or(0))
        } else {
            (
                ((i32::from(typo_ascender) * 53) / 100) as i16,
                ((i32::from(typo_ascender) * 72) / 100) as i16,
            )
        };
        Some(Self {
            version,
            weight_class,
            width_class,
            fs_type,
            fs_selection,
            panose: Panose10(pan),
            typo_ascender,
            typo_descender,
            typo_line_gap,
            win_ascent,
            win_descent,
            sx_height,
            s_cap_height,
            strikeout_size,
            strikeout_position,
        })
    }

    pub fn embedding_restricted_no_subset(&self) -> bool {
        (self.fs_type & 0x0100) != 0 || (self.fs_type & 0x000F) == 0x0002
    }

    pub fn use_typo_metrics(&self) -> bool {
        (self.fs_selection & 0x0080) != 0
    }
}

pub fn synthesize_fvar_binary(axes: &[([u8; 4], f32, f32, f32)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&16u16.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&(axes.len() as u16).to_be_bytes());
    out.extend_from_slice(&20u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(4 + (axes.len() as u16) * 4).to_be_bytes());
    for (idx, (tag, min_v, def_v, max_v)) in axes.iter().enumerate() {
        out.extend_from_slice(tag);
        out.extend_from_slice(&((min_v * 65536.0) as i32).to_be_bytes());
        out.extend_from_slice(&((def_v * 65536.0) as i32).to_be_bytes());
        out.extend_from_slice(&((max_v * 65536.0) as i32).to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&(256 + idx as u16).to_be_bytes());
    }
    out
}
