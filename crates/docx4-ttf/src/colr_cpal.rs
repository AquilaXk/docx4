// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room OpenType `CPAL` v0/v1 and `COLR` v0 multi-layer color glyph parser and builder.

use crate::gsub::{r_u16, r_u32};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaColor8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedColorLayer {
    pub layer_glyph_id: u16,
    pub color: RgbaColor8,
    pub uses_foreground_text_color: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CpalTable {
    pub num_palette_entries: u16,
    pub palettes: Vec<Vec<RgbaColor8>>,
}

impl CpalTable {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 12 {
            return None;
        }
        let version = r_u16(bytes, 0)?;
        if version > 1 {
            return None;
        }
        let num_palette_entries = r_u16(bytes, 2)?;
        let num_palettes = r_u16(bytes, 4)? as usize;
        let num_color_records = r_u16(bytes, 6)? as usize;
        let first_color_off = r_u32(bytes, 8)? as usize;

        if 12 + num_palettes * 2 > bytes.len()
            || first_color_off.checked_add(num_color_records * 4)? > bytes.len()
        {
            return None;
        }

        let mut records = Vec::with_capacity(num_color_records);
        for i in 0..num_color_records {
            let p = first_color_off + i * 4;
            records.push(RgbaColor8 {
                b: bytes[p],
                g: bytes[p + 1],
                r: bytes[p + 2],
                a: bytes[p + 3],
            });
        }

        let mut palettes = Vec::with_capacity(num_palettes);
        for p_idx in 0..num_palettes {
            let start = r_u16(bytes, 12 + p_idx * 2)? as usize;
            let end = start + (num_palette_entries as usize);
            if end > records.len() {
                return None;
            }
            palettes.push(records[start..end].to_vec());
        }
        Some(Self {
            num_palette_entries,
            palettes,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColrV0Table {
    base_records: Vec<(u16, u16, u16)>,
    layer_records: Vec<(u16, u16)>,
}

impl ColrV0Table {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 14 {
            return None;
        }
        let num_base = r_u16(bytes, 2)? as usize;
        let base_off = r_u32(bytes, 4)? as usize;
        let layer_off = r_u32(bytes, 8)? as usize;
        let num_layers = r_u16(bytes, 12)? as usize;

        if base_off.checked_add(num_base * 6)? > bytes.len()
            || layer_off.checked_add(num_layers * 4)? > bytes.len()
        {
            return None;
        }

        let mut base_records = Vec::with_capacity(num_base);
        for i in 0..num_base {
            let p = base_off + i * 6;
            base_records.push((r_u16(bytes, p)?, r_u16(bytes, p + 2)?, r_u16(bytes, p + 4)?));
        }

        let mut layer_records = Vec::with_capacity(num_layers);
        for i in 0..num_layers {
            let p = layer_off + i * 4;
            layer_records.push((r_u16(bytes, p)?, r_u16(bytes, p + 2)?));
        }

        Some(Self {
            base_records,
            layer_records,
        })
    }

    pub fn resolve_glyph_layers(
        &self,
        base_gid: u16,
        cpal: &CpalTable,
        palette_index: usize,
        foreground: RgbaColor8,
    ) -> Option<Vec<ResolvedColorLayer>> {
        let idx = self
            .base_records
            .binary_search_by_key(&base_gid, |&(g, _, _)| g)
            .ok()?;
        let (_, first_layer, count) = self.base_records[idx];
        let pal = cpal
            .palettes
            .get(palette_index)
            .or_else(|| cpal.palettes.first())?;
        let start = first_layer as usize;
        let end = start + (count as usize);
        if end > self.layer_records.len() {
            return None;
        }

        let mut out = Vec::with_capacity(count as usize);
        for &(lgid, pal_entry) in &self.layer_records[start..end] {
            if pal_entry == 0xFFFF {
                out.push(ResolvedColorLayer {
                    layer_glyph_id: lgid,
                    color: foreground,
                    uses_foreground_text_color: true,
                });
            } else {
                let col = pal.get(pal_entry as usize).copied().unwrap_or(foreground);
                out.push(ResolvedColorLayer {
                    layer_glyph_id: lgid,
                    color: col,
                    uses_foreground_text_color: false,
                });
            }
        }
        Some(out)
    }
}

pub fn synthesize_cpal_colr_pair(
    base_gid: u16,
    layers: &[(u16, RgbaColor8, bool)],
) -> (Vec<u8>, Vec<u8>) {
    let mut colors = Vec::new();
    let mut layer_entries = Vec::with_capacity(layers.len());
    for &(lgid, col, is_fg) in layers {
        if is_fg {
            layer_entries.push((lgid, 0xFFFFu16));
        } else {
            let pidx = colors.len() as u16;
            colors.push(col);
            layer_entries.push((lgid, pidx));
        }
    }
    if colors.is_empty() {
        colors.push(RgbaColor8 {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        });
    }

    let mut cpal = Vec::with_capacity(14 + colors.len() * 4);
    cpal.extend_from_slice(&0u16.to_be_bytes());
    cpal.extend_from_slice(&(colors.len() as u16).to_be_bytes());
    cpal.extend_from_slice(&1u16.to_be_bytes());
    cpal.extend_from_slice(&(colors.len() as u16).to_be_bytes());
    cpal.extend_from_slice(&14u32.to_be_bytes());
    cpal.extend_from_slice(&0u16.to_be_bytes());
    for c in &colors {
        cpal.extend_from_slice(&[c.b, c.g, c.r, c.a]);
    }

    let mut colr = Vec::with_capacity(20 + layer_entries.len() * 4);
    colr.extend_from_slice(&0u16.to_be_bytes());
    colr.extend_from_slice(&1u16.to_be_bytes());
    colr.extend_from_slice(&14u32.to_be_bytes());
    colr.extend_from_slice(&20u32.to_be_bytes());
    colr.extend_from_slice(&(layer_entries.len() as u16).to_be_bytes());
    colr.extend_from_slice(&base_gid.to_be_bytes());
    colr.extend_from_slice(&0u16.to_be_bytes());
    colr.extend_from_slice(&(layer_entries.len() as u16).to_be_bytes());
    for (lgid, pidx) in layer_entries {
        colr.extend_from_slice(&lgid.to_be_bytes());
        colr.extend_from_slice(&pidx.to_be_bytes());
    }
    (cpal, colr)
}
