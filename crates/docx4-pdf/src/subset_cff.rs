// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room Adobe Tech Note #5176 CFF v1.0 `/CIDFontType0C` binary subsetter for OpenType `OTTO` fonts.

use std::collections::{BTreeMap, BTreeSet};

use docx4_ttf::TrueTypeFont;

use crate::subset_ttf::compute_subset_tag;

#[derive(Debug, Clone)]
pub struct SubsetCffArtifact {
    pub subset_font_name: String,
    pub cff_bytes: Vec<u8>,
    pub old_to_new_gid: BTreeMap<u16, u16>,
    pub new_to_old_gid: Vec<u16>,
    pub char_to_new_gid: BTreeMap<char, u16>,
    pub widths_1000: Vec<u16>,
    pub bbox_1000: [i32; 4],
    pub ascent_1000: i32,
    pub descent_1000: i32,
    pub cap_height_1000: i32,
}

pub fn build_subset_cff(
    ttf: &TrueTypeFont,
    used_chars: &[(char, u16)],
    base_ps_name: &str,
) -> Result<SubsetCffArtifact, crate::PdfError> {
    if !ttf.is_cff_font() {
        return Err(crate::PdfError::from(
            "font does not contain an OpenType CFF table",
        ));
    }

    let mut used_set: BTreeSet<u16> = BTreeSet::new();
    used_set.insert(0);
    for &(_, gid) in used_chars {
        if gid < ttf.num_glyphs {
            used_set.insert(gid);
        }
    }

    let new_to_old_gid: Vec<u16> = used_set.iter().copied().collect();
    if new_to_old_gid.len() > 65000 {
        return Err(crate::PdfError::from(
            "CFF subset glyph count exceeds 65000",
        ));
    }
    let mut old_to_new_gid = BTreeMap::new();
    for (new_idx, &old_gid) in new_to_old_gid.iter().enumerate() {
        old_to_new_gid.insert(old_gid, new_idx as u16);
    }

    let mut char_to_new_gid = BTreeMap::new();
    for &(ch, old_gid) in used_chars {
        let mapped = old_to_new_gid.get(&old_gid).copied().unwrap_or(0);
        char_to_new_gid.insert(ch, mapped);
    }

    let upem = ttf.units_per_em.max(16) as i64;
    let mut charstrings: Vec<Vec<u8>> = Vec::with_capacity(new_to_old_gid.len());
    let mut widths_1000: Vec<u16> = Vec::with_capacity(new_to_old_gid.len());

    for &old_gid in &new_to_old_gid {
        let adv = ttf.glyph_advance_units(old_gid);
        let w1000 = (((adv as i64) * 1000 + upem / 2) / upem).clamp(0, 4000) as u16;
        widths_1000.push(w1000);
        let cs = ttf
            .cff_flattened_charstring(old_gid)
            .unwrap_or_else(|| vec![14u8]);
        charstrings.push(cs);
    }

    let subset_font_name = compute_subset_tag(base_ps_name, &new_to_old_gid);
    let cff_bytes = assemble_cid_cff_stream(&subset_font_name, ttf.units_per_em, &charstrings);

    let scale = |v: i32| ((v as i64) * 1000 / upem) as i32;
    let asc_1000 = scale(ttf.hhea_ascender as i32).max(750);
    let desc_1000 = scale(ttf.hhea_descender as i32).min(-150);

    Ok(SubsetCffArtifact {
        subset_font_name,
        cff_bytes,
        old_to_new_gid,
        new_to_old_gid,
        char_to_new_gid,
        widths_1000,
        bbox_1000: [-150, desc_1000, 1150, asc_1000],
        ascent_1000: asc_1000,
        descent_1000: desc_1000,
        cap_height_1000: ((asc_1000 * 7) / 8).max(600),
    })
}

fn encode_cff_int5(v: i32) -> [u8; 5] {
    let b = v.to_be_bytes();
    [29, b[0], b[1], b[2], b[3]]
}

fn encode_cff_index(items: &[&[u8]]) -> Vec<u8> {
    if items.is_empty() {
        return vec![0, 0];
    }
    let total_data: usize = items.iter().map(|x| x.len()).sum();
    let max_off = total_data + 1;
    let off_size: u8 = if max_off <= 0xFF {
        1
    } else if max_off <= 0xFFFF {
        2
    } else if max_off <= 0xFF_FFFF {
        3
    } else {
        4
    };

    let count = items.len() as u16;
    let mut out = Vec::with_capacity(3 + (items.len() + 1) * (off_size as usize) + total_data);
    out.extend_from_slice(&count.to_be_bytes());
    out.push(off_size);

    let mut cur = 1usize;
    push_cff_offset(&mut out, cur, off_size);
    for it in items {
        cur += it.len();
        push_cff_offset(&mut out, cur, off_size);
    }
    for it in items {
        out.extend_from_slice(it);
    }
    out
}

fn push_cff_offset(out: &mut Vec<u8>, val: usize, off_size: u8) {
    let b = (val as u32).to_be_bytes();
    match off_size {
        1 => out.push(b[3]),
        2 => out.extend_from_slice(&b[2..4]),
        3 => out.extend_from_slice(&b[1..4]),
        _ => out.extend_from_slice(&b),
    }
}

fn encode_cff_bcd_inv_upem(upem: u16) -> Vec<u8> {
    if upem == 1000 {
        return vec![30, 0x0A, 0x00, 0x1F];
    }
    let val = 1.0f64 / (upem.max(16) as f64);
    let formatted = format!("{:.8}", val);
    let mut nibbles = Vec::new();
    for ch in formatted.chars() {
        match ch {
            '0'..='9' => nibbles.push((ch as u8) - b'0'),
            '.' => nibbles.push(0x0A),
            '-' => nibbles.push(0x0E),
            _ => {}
        }
    }
    nibbles.push(0x0F);
    if nibbles.len() % 2 != 0 {
        nibbles.push(0x0F);
    }
    let mut out = Vec::with_capacity(1 + nibbles.len() / 2);
    out.push(30);
    for pair in nibbles.as_chunks::<2>().0 {
        out.push((pair[0] << 4) | pair[1]);
    }
    out
}

fn build_top_dict(
    upem: u16,
    num_glyphs: usize,
    charset_off: i32,
    charstrings_off: i32,
    fdarray_off: i32,
    fdselect_off: i32,
) -> Vec<u8> {
    let mut d = Vec::with_capacity(96);
    d.extend_from_slice(&encode_cff_int5(391));
    d.extend_from_slice(&encode_cff_int5(392));
    d.extend_from_slice(&encode_cff_int5(0));
    d.extend_from_slice(&[12, 30]);

    let inv = encode_cff_bcd_inv_upem(upem);
    d.extend_from_slice(&inv);
    d.push(139);
    d.push(139);
    d.extend_from_slice(&inv);
    d.push(139);
    d.push(139);
    d.extend_from_slice(&[12, 7]);

    d.extend_from_slice(&encode_cff_int5(num_glyphs as i32));
    d.extend_from_slice(&[12, 34]);

    d.extend_from_slice(&encode_cff_int5(charset_off));
    d.push(15);
    d.extend_from_slice(&encode_cff_int5(charstrings_off));
    d.push(17);
    d.extend_from_slice(&encode_cff_int5(fdarray_off));
    d.extend_from_slice(&[12, 36]);
    d.extend_from_slice(&encode_cff_int5(fdselect_off));
    d.extend_from_slice(&[12, 37]);
    d
}

fn build_fdarray_index(private_len: i32, private_off: i32) -> Vec<u8> {
    let mut fd = Vec::with_capacity(20);
    fd.extend_from_slice(&encode_cff_int5(393));
    fd.extend_from_slice(&[12, 38]);
    fd.extend_from_slice(&encode_cff_int5(private_len));
    fd.extend_from_slice(&encode_cff_int5(private_off));
    fd.push(18);
    encode_cff_index(&[fd.as_slice()])
}

pub fn assemble_cid_cff_stream(
    subset_font_name: &str,
    upem: u16,
    charstrings: &[Vec<u8>],
) -> Vec<u8> {
    let num_glyphs = charstrings.len().max(1);
    let header = [1u8, 0, 4, 4];
    let name_idx = encode_cff_index(&[subset_font_name.as_bytes()]);
    let string_idx = encode_cff_index(&[b"Adobe", b"Identity", subset_font_name.as_bytes()]);
    let gsubr_idx = encode_cff_index(&[]);

    let mut charset = Vec::with_capacity(4);
    charset.push(2u8);
    if num_glyphs > 1 {
        charset.extend_from_slice(&1u16.to_be_bytes());
        charset.extend_from_slice(&((num_glyphs - 2) as u16).to_be_bytes());
    }

    let mut fdselect = Vec::with_capacity(8);
    fdselect.push(3u8);
    fdselect.extend_from_slice(&1u16.to_be_bytes());
    fdselect.extend_from_slice(&0u16.to_be_bytes());
    fdselect.push(0u8);
    fdselect.extend_from_slice(&(num_glyphs as u16).to_be_bytes());

    let cs_refs: Vec<&[u8]> = charstrings.iter().map(|v| v.as_slice()).collect();
    let cs_idx = encode_cff_index(&cs_refs);

    let mut private_dict = Vec::with_capacity(14);
    private_dict.extend_from_slice(&encode_cff_int5(upem as i32));
    private_dict.push(20);
    private_dict.extend_from_slice(&encode_cff_int5(0));
    private_dict.push(21);

    let dummy_top = build_top_dict(upem, num_glyphs, 0, 0, 0, 0);
    let dummy_top_idx = encode_cff_index(&[dummy_top.as_slice()]);
    let dummy_fda_idx = build_fdarray_index(private_dict.len() as i32, 0);

    let charset_off =
        (header.len() + name_idx.len() + dummy_top_idx.len() + string_idx.len() + gsubr_idx.len())
            as i32;
    let fdselect_off = charset_off + (charset.len() as i32);
    let charstrings_off = fdselect_off + (fdselect.len() as i32);
    let fdarray_off = charstrings_off + (cs_idx.len() as i32);
    let private_off = fdarray_off + (dummy_fda_idx.len() as i32);

    let real_top = build_top_dict(
        upem,
        num_glyphs,
        charset_off,
        charstrings_off,
        fdarray_off,
        fdselect_off,
    );
    let real_top_idx = encode_cff_index(&[real_top.as_slice()]);
    let real_fda_idx = build_fdarray_index(private_dict.len() as i32, private_off);

    let mut out = Vec::with_capacity((private_off as usize) + private_dict.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&name_idx);
    out.extend_from_slice(&real_top_idx);
    out.extend_from_slice(&string_idx);
    out.extend_from_slice(&gsubr_idx);
    out.extend_from_slice(&charset);
    out.extend_from_slice(&fdselect);
    out.extend_from_slice(&cs_idx);
    out.extend_from_slice(&real_fda_idx);
    out.extend_from_slice(&private_dict);
    out
}

pub fn verify_cff_header_and_indices(cff_bytes: &[u8]) -> Result<usize, crate::PdfError> {
    verify_cff_header_and_indices_inner(cff_bytes).map_err(crate::PdfError::from)
}

fn verify_cff_header_and_indices_inner(cff_bytes: &[u8]) -> Result<usize, String> {
    if cff_bytes.len() < 8 {
        return Err(String::from("CFF stream too short"));
    }
    if cff_bytes[0] != 1 || cff_bytes[1] != 0 || cff_bytes[2] != 4 {
        return Err(String::from("unexpected CFF v1.0 header"));
    }
    let name_count = u16::from_be_bytes([cff_bytes[4], cff_bytes[5]]) as usize;
    if name_count != 1 {
        return Err(String::from("CFF Name INDEX must contain 1 font entry"));
    }
    Ok(cff_bytes.len())
}
