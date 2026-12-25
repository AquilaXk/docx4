// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust TrueType (`glyf`/`loca`/`hmtx`/`hhea`/`maxp`/`head`/`OS/2`/`name`/`post`/`cmap`) binary SFNT subsetter.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use docx4_ttf::TrueTypeFont;

#[derive(Debug, Clone)]
pub struct SubsetTtfArtifact {
    pub subset_font_name: String,
    pub sfnt_bytes: Vec<u8>,
    pub old_to_new_gid: BTreeMap<u16, u16>,
    pub new_to_old_gid: Vec<u16>,
    pub char_to_new_gid: BTreeMap<char, u16>,
    pub widths_1000: Vec<u16>,
    pub bbox_1000: [i32; 4],
    pub ascent_1000: i32,
    pub descent_1000: i32,
    pub cap_height_1000: i32,
}

pub fn compute_subset_tag(seed_name: &str, used_gids: &[u16]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed_name.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    for &g in used_gids {
        hash ^= g as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let mut tag = String::with_capacity(6);
    for _ in 0..6 {
        let letter = b'A' + ((hash % 26) as u8);
        tag.push(letter as char);
        hash /= 26;
    }
    let clean_base: String = seed_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let base = if clean_base.is_empty() {
        "Docx4Subset"
    } else {
        clean_base.as_str()
    };
    format!("{}+{}", tag, base)
}

pub fn build_subset_truetype(
    ttf: &TrueTypeFont,
    used_chars: &[(char, u16)],
    base_ps_name: &str,
) -> Result<SubsetTtfArtifact, crate::PdfError> {
    if !ttf.has_glyf_outlines() {
        return Err(crate::PdfError::from(
            "font does not contain TrueType glyf/loca tables",
        ));
    }

    let mut closure: BTreeSet<u16> = BTreeSet::new();
    closure.insert(0);
    let mut queue: VecDeque<u16> = VecDeque::new();
    for &(_, gid) in used_chars {
        if gid < ttf.num_glyphs && closure.insert(gid) {
            queue.push_back(gid);
        }
    }
    while let Some(g) = queue.pop_front() {
        for comp in ttf.composite_component_gids(g) {
            if comp < ttf.num_glyphs && closure.insert(comp) {
                queue.push_back(comp);
            }
        }
    }

    let new_to_old_gid: Vec<u16> = closure.iter().copied().collect();
    if new_to_old_gid.len() > 65535 {
        return Err(crate::PdfError::from("subset glyph count exceeds 65535"));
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
    let num_sub_glyphs = new_to_old_gid.len();
    let mut glyf_buf: Vec<u8> = Vec::with_capacity(num_sub_glyphs * 64);
    let mut loca_buf: Vec<u8> = Vec::with_capacity((num_sub_glyphs + 1) * 4);
    let mut hmtx_buf: Vec<u8> = Vec::with_capacity(num_sub_glyphs * 4);
    let mut widths_1000: Vec<u16> = Vec::with_capacity(num_sub_glyphs);

    let mut min_x: i16 = 0;
    let mut min_y: i16 = 0;
    let mut max_x: i16 = 0;
    let mut max_y: i16 = 0;
    let mut max_adv: u16 = 0;

    for &old_gid in &new_to_old_gid {
        loca_buf.extend_from_slice(&(glyf_buf.len() as u32).to_be_bytes());
        let adv = ttf.glyph_advance_units(old_gid);
        let lsb = ttf.glyph_lsb_units(old_gid);
        max_adv = max_adv.max(adv);
        hmtx_buf.extend_from_slice(&adv.to_be_bytes());
        hmtx_buf.extend_from_slice(&lsb.to_be_bytes());
        let w1000 = (((adv as i64) * 1000 + upem / 2) / upem).clamp(0, 4000) as u16;
        widths_1000.push(w1000);

        if let Some(raw_rec) = ttf.glyf_raw_record(old_gid) {
            if !raw_rec.is_empty() {
                let mut patched = raw_rec.to_vec();
                if patched.len() >= 10 {
                    let gx0 = i16::from_be_bytes([patched[2], patched[3]]);
                    let gy0 = i16::from_be_bytes([patched[4], patched[5]]);
                    let gx1 = i16::from_be_bytes([patched[6], patched[7]]);
                    let gy1 = i16::from_be_bytes([patched[8], patched[9]]);
                    min_x = min_x.min(gx0);
                    min_y = min_y.min(gy0);
                    max_x = max_x.max(gx1);
                    max_y = max_y.max(gy1);
                    let num_contours = i16::from_be_bytes([patched[0], patched[1]]);
                    if num_contours < 0 {
                        rewrite_composite_glyph_gids(&mut patched, &old_to_new_gid);
                    }
                }
                glyf_buf.extend_from_slice(&patched);
                while !glyf_buf.len().is_multiple_of(4) {
                    glyf_buf.push(0);
                }
            }
        }
    }
    if glyf_buf.is_empty() {
        glyf_buf.extend_from_slice(&[0u8; 4]);
    }
    loca_buf.extend_from_slice(&(glyf_buf.len() as u32).to_be_bytes());

    let head_tbl = build_subset_head_table(ttf, min_x, min_y, max_x, max_y);
    let hhea_tbl = build_subset_hhea_table(ttf, max_adv, num_sub_glyphs as u16);
    let maxp_tbl = build_subset_maxp_table(ttf, num_sub_glyphs as u16);
    let os2_tbl = build_subset_os2_table(ttf);
    let post_tbl = build_subset_post_table(ttf);
    let cmap_tbl = build_subset_cmap_table(&char_to_new_gid);
    let subset_font_name = compute_subset_tag(base_ps_name, &new_to_old_gid);
    let name_tbl = build_subset_name_table(&subset_font_name);

    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"OS/2", os2_tbl),
        (*b"cmap", cmap_tbl),
        (*b"glyf", glyf_buf),
        (*b"head", head_tbl),
        (*b"hhea", hhea_tbl),
        (*b"hmtx", hmtx_buf),
        (*b"loca", loca_buf),
        (*b"maxp", maxp_tbl),
        (*b"name", name_tbl),
        (*b"post", post_tbl),
    ];
    for opt_tag in [b"cvt ", b"fpgm", b"prep"] {
        if let Some(raw) = ttf.raw_table_bytes(opt_tag) {
            if !raw.is_empty() && raw.len() <= 65536 {
                tables.push((*opt_tag, raw.to_vec()));
            }
        }
    }
    tables.sort_by_key(|(tag, _)| *tag);

    let sfnt_bytes = assemble_sfnt_binary([0x00, 0x01, 0x00, 0x00], &tables);
    let scale = |v: i32| ((v as i64) * 1000 / upem) as i32;
    let asc_1000 = scale(ttf.hhea_ascender as i32).max(600);
    let desc_1000 = scale(ttf.hhea_descender as i32).min(-150);

    Ok(SubsetTtfArtifact {
        subset_font_name,
        sfnt_bytes,
        old_to_new_gid,
        new_to_old_gid,
        char_to_new_gid,
        widths_1000,
        bbox_1000: [
            scale(min_x as i32),
            scale(min_y as i32),
            scale(max_x as i32).max(500),
            scale(max_y as i32).max(asc_1000),
        ],
        ascent_1000: asc_1000,
        descent_1000: desc_1000,
        cap_height_1000: ((asc_1000 * 7) / 8).max(500),
    })
}

fn rewrite_composite_glyph_gids(glyf_rec: &mut [u8], old_to_new: &BTreeMap<u16, u16>) {
    let mut ptr = 10usize;
    while ptr + 4 <= glyf_rec.len() {
        let flags = u16::from_be_bytes([glyf_rec[ptr], glyf_rec[ptr + 1]]);
        let old_comp = u16::from_be_bytes([glyf_rec[ptr + 2], glyf_rec[ptr + 3]]);
        let new_comp = old_to_new.get(&old_comp).copied().unwrap_or(0);
        let nb = new_comp.to_be_bytes();
        glyf_rec[ptr + 2] = nb[0];
        glyf_rec[ptr + 3] = nb[1];
        ptr += 4;
        ptr += if (flags & 0x0001) != 0 { 4 } else { 2 };
        if (flags & 0x0008) != 0 {
            ptr += 2;
        } else if (flags & 0x0040) != 0 {
            ptr += 4;
        } else if (flags & 0x0080) != 0 {
            ptr += 8;
        }
        if (flags & 0x0020) == 0 {
            break;
        }
    }
}

fn build_subset_head_table(
    ttf: &TrueTypeFont,
    min_x: i16,
    min_y: i16,
    max_x: i16,
    max_y: i16,
) -> Vec<u8> {
    let mut head = match ttf.raw_table_bytes(b"head") {
        Some(raw) if raw.len() >= 54 => raw[..54].to_vec(),
        _ => {
            let mut h = vec![0u8; 54];
            h[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
            h[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
            h[16..18].copy_from_slice(&0x000Bu16.to_be_bytes());
            h[18..20].copy_from_slice(&ttf.units_per_em.to_be_bytes());
            h
        }
    };
    head[8..12].copy_from_slice(&0u32.to_be_bytes());
    head[36..38].copy_from_slice(&min_x.to_be_bytes());
    head[38..40].copy_from_slice(&min_y.to_be_bytes());
    head[40..42].copy_from_slice(&max_x.to_be_bytes());
    head[42..44].copy_from_slice(&max_y.to_be_bytes());
    head[50..52].copy_from_slice(&1i16.to_be_bytes());
    head
}

fn build_subset_hhea_table(ttf: &TrueTypeFont, max_adv: u16, num_h_metrics: u16) -> Vec<u8> {
    let mut hhea = match ttf.raw_table_bytes(b"hhea") {
        Some(raw) if raw.len() >= 36 => raw[..36].to_vec(),
        _ => {
            let mut h = vec![0u8; 36];
            h[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
            h[4..6].copy_from_slice(&ttf.hhea_ascender.to_be_bytes());
            h[6..8].copy_from_slice(&ttf.hhea_descender.to_be_bytes());
            h[8..10].copy_from_slice(&ttf.hhea_line_gap.to_be_bytes());
            h
        }
    };
    hhea[10..12].copy_from_slice(&max_adv.to_be_bytes());
    hhea[34..36].copy_from_slice(&num_h_metrics.to_be_bytes());
    hhea
}

fn build_subset_maxp_table(ttf: &TrueTypeFont, num_glyphs: u16) -> Vec<u8> {
    let mut maxp = match ttf.raw_table_bytes(b"maxp") {
        Some(raw) if raw.len() >= 32 => raw[..32].to_vec(),
        _ => {
            let mut m = vec![0u8; 32];
            m[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
            m[6..8].copy_from_slice(&256u16.to_be_bytes());
            m[8..10].copy_from_slice(&32u16.to_be_bytes());
            m[28..30].copy_from_slice(&8u16.to_be_bytes());
            m[30..32].copy_from_slice(&8u16.to_be_bytes());
            m
        }
    };
    maxp[4..6].copy_from_slice(&num_glyphs.to_be_bytes());
    maxp
}

fn build_subset_os2_table(ttf: &TrueTypeFont) -> Vec<u8> {
    if let Some(raw) = ttf.raw_table_bytes(b"OS/2") {
        if raw.len() >= 78 {
            return raw.to_vec();
        }
    }
    let mut os2 = vec![0u8; 96];
    os2[0..2].copy_from_slice(&4u16.to_be_bytes());
    os2[4..6].copy_from_slice(&400u16.to_be_bytes());
    os2[6..8].copy_from_slice(&5u16.to_be_bytes());
    let fs_sel: u16 = if ttf.use_typo_metrics {
        0x0080 | 0x0040
    } else {
        0x0040
    };
    os2[62..64].copy_from_slice(&fs_sel.to_be_bytes());
    os2[68..70].copy_from_slice(&ttf.s_typo_ascender.to_be_bytes());
    os2[70..72].copy_from_slice(&ttf.s_typo_descender.to_be_bytes());
    os2[72..74].copy_from_slice(&ttf.s_typo_line_gap.to_be_bytes());
    os2[74..76].copy_from_slice(&ttf.us_win_ascent.to_be_bytes());
    os2[76..78].copy_from_slice(&ttf.us_win_descent.to_be_bytes());
    os2
}

fn build_subset_post_table(ttf: &TrueTypeFont) -> Vec<u8> {
    let mut post = vec![0u8; 32];
    post[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    if let Some(raw) = ttf.raw_table_bytes(b"post") {
        if raw.len() >= 16 {
            post[4..16].copy_from_slice(&raw[4..16]);
        }
    }
    post
}

fn build_subset_name_table(subset_ps_name: &str) -> Vec<u8> {
    let entries: [(u16, &str); 4] = [
        (1, subset_ps_name),
        (2, "Regular"),
        (4, subset_ps_name),
        (6, subset_ps_name),
    ];
    let mut str_storage = Vec::new();
    let mut records = Vec::new();
    for &(name_id, val) in &entries {
        let start = str_storage.len() as u16;
        let mut u16_bytes = Vec::new();
        let mut buf = [0u16; 2];
        for ch in val.chars() {
            for u in ch.encode_utf16(&mut buf) {
                u16_bytes.extend_from_slice(&u.to_be_bytes());
            }
        }
        let len = u16_bytes.len() as u16;
        str_storage.extend_from_slice(&u16_bytes);
        records.push((3u16, 1u16, 0x0409u16, name_id, len, start));
    }

    let count = records.len() as u16;
    let storage_off = 6 + count * 12;
    let mut out = Vec::with_capacity((storage_off as usize) + str_storage.len());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    out.extend_from_slice(&storage_off.to_be_bytes());
    for (plat, enc, lang, nid, len, off) in records {
        out.extend_from_slice(&plat.to_be_bytes());
        out.extend_from_slice(&enc.to_be_bytes());
        out.extend_from_slice(&lang.to_be_bytes());
        out.extend_from_slice(&nid.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&off.to_be_bytes());
    }
    out.extend_from_slice(&str_storage);
    out
}

fn build_subset_cmap_table(char_to_gid: &BTreeMap<char, u16>) -> Vec<u8> {
    let mut bmp_pairs: Vec<(u16, u16)> = Vec::new();
    let mut full_pairs: Vec<(u32, u32)> = Vec::new();
    for (&ch, &gid) in char_to_gid {
        if gid == 0 {
            continue;
        }
        let cp = ch as u32;
        full_pairs.push((cp, gid as u32));
        if cp <= 0xFFFE {
            bmp_pairs.push((cp as u16, gid));
        }
    }

    let fmt4 = encode_cmap_format4(&bmp_pairs);
    let fmt12 = encode_cmap_format12(&full_pairs);

    let header_len = 4 + 2 * 8;
    let fmt4_off = header_len as u32;
    let fmt12_off = (header_len + fmt4.len()) as u32;
    let mut out = Vec::with_capacity(header_len + fmt4.len() + fmt12.len());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&3u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&fmt4_off.to_be_bytes());
    out.extend_from_slice(&3u16.to_be_bytes());
    out.extend_from_slice(&10u16.to_be_bytes());
    out.extend_from_slice(&fmt12_off.to_be_bytes());
    out.extend_from_slice(&fmt4);
    out.extend_from_slice(&fmt12);
    out
}

fn encode_cmap_format4(pairs: &[(u16, u16)]) -> Vec<u8> {
    let mut segs: Vec<(u16, u16, i16)> = Vec::new();
    let mut i = 0usize;
    while i < pairs.len() {
        let (c0, g0) = pairs[i];
        let delta = (g0 as i32 - c0 as i32) as i16;
        let mut end = i;
        while end + 1 < pairs.len() {
            let (cn, gn) = pairs[end + 1];
            if cn == pairs[end].0.saturating_add(1) && ((gn as i32 - cn as i32) as i16) == delta {
                end += 1;
            } else {
                break;
            }
        }
        segs.push((c0, pairs[end].0, delta));
        i = end + 1;
    }
    segs.push((0xFFFF, 0xFFFF, 1));

    let seg_count = segs.len() as u16;
    let seg_count_x2 = seg_count * 2;
    let mut max_pow2 = 1u16;
    let mut entry_sel = 0u16;
    while max_pow2 * 2 <= seg_count {
        max_pow2 *= 2;
        entry_sel += 1;
    }
    let search_range = max_pow2 * 2;
    let range_shift = seg_count_x2.saturating_sub(search_range);
    let total_len = 16 + (seg_count as usize) * 8;

    let mut buf = Vec::with_capacity(total_len);
    buf.extend_from_slice(&4u16.to_be_bytes());
    buf.extend_from_slice(&(total_len as u16).to_be_bytes());
    buf.extend_from_slice(&0u16.to_be_bytes());
    buf.extend_from_slice(&seg_count_x2.to_be_bytes());
    buf.extend_from_slice(&search_range.to_be_bytes());
    buf.extend_from_slice(&entry_sel.to_be_bytes());
    buf.extend_from_slice(&range_shift.to_be_bytes());
    for &(_, end_c, _) in &segs {
        buf.extend_from_slice(&end_c.to_be_bytes());
    }
    buf.extend_from_slice(&0u16.to_be_bytes());
    for &(start_c, _, _) in &segs {
        buf.extend_from_slice(&start_c.to_be_bytes());
    }
    for &(_, _, delta) in &segs {
        buf.extend_from_slice(&delta.to_be_bytes());
    }
    for _ in 0..segs.len() {
        buf.extend_from_slice(&0u16.to_be_bytes());
    }
    buf
}

fn encode_cmap_format12(pairs: &[(u32, u32)]) -> Vec<u8> {
    let mut groups: Vec<(u32, u32, u32)> = Vec::new();
    let mut i = 0usize;
    while i < pairs.len() {
        let (c0, g0) = pairs[i];
        let mut end = i;
        while end + 1 < pairs.len()
            && pairs[end + 1].0 == pairs[end].0 + 1
            && pairs[end + 1].1 == pairs[end].1 + 1
        {
            end += 1;
        }
        groups.push((c0, pairs[end].0, g0));
        i = end + 1;
    }
    let total_len = (16 + groups.len() * 12) as u32;
    let mut buf = Vec::with_capacity(total_len as usize);
    buf.extend_from_slice(&12u16.to_be_bytes());
    buf.extend_from_slice(&0u16.to_be_bytes());
    buf.extend_from_slice(&total_len.to_be_bytes());
    buf.extend_from_slice(&0u32.to_be_bytes());
    buf.extend_from_slice(&(groups.len() as u32).to_be_bytes());
    for (c0, c1, g0) in groups {
        buf.extend_from_slice(&c0.to_be_bytes());
        buf.extend_from_slice(&c1.to_be_bytes());
        buf.extend_from_slice(&g0.to_be_bytes());
    }
    buf
}

pub(crate) fn sfnt_table_checksum(bytes: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    let (chunks, rem) = bytes.as_chunks::<4>();
    for &c in chunks {
        sum = sum.wrapping_add(u32::from_be_bytes(c));
    }
    if !rem.is_empty() {
        let mut tail = [0u8; 4];
        tail[..rem.len()].copy_from_slice(rem);
        sum = sum.wrapping_add(u32::from_be_bytes(tail));
    }
    sum
}

pub(crate) fn assemble_sfnt_binary(
    sfnt_version: [u8; 4],
    tables: &[([u8; 4], Vec<u8>)],
) -> Vec<u8> {
    let num_tables = tables.len() as u16;
    let mut max_pow2 = 1u16;
    let mut entry_selector = 0u16;
    while max_pow2 * 2 <= num_tables {
        max_pow2 *= 2;
        entry_selector += 1;
    }
    let search_range = max_pow2 * 16;
    let range_shift = num_tables * 16 - search_range;

    let dir_size = 12 + (num_tables as usize) * 16;
    let mut cur_offset = dir_size;
    let mut records: Vec<([u8; 4], u32, u32, u32)> = Vec::with_capacity(tables.len());
    let mut head_offset_in_file = None;

    for (tag, data) in tables {
        if tag == b"head" {
            head_offset_in_file = Some(cur_offset);
        }
        let csum = sfnt_table_checksum(data);
        let len = data.len() as u32;
        records.push((*tag, csum, cur_offset as u32, len));
        let padded = (data.len() + 3) & !3;
        cur_offset += padded;
    }

    let mut out = Vec::with_capacity(cur_offset);
    out.extend_from_slice(&sfnt_version);
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    for &(tag, csum, off, len) in &records {
        out.extend_from_slice(&tag);
        out.extend_from_slice(&csum.to_be_bytes());
        out.extend_from_slice(&off.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
    }

    for (_, data) in tables {
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }

    if let Some(hoff) = head_offset_in_file {
        if hoff + 12 <= out.len() {
            let whole_sum = sfnt_table_checksum(&out);
            let adj = 0xB1B0_AFBAu32.wrapping_sub(whole_sum);
            out[hoff + 8..hoff + 12].copy_from_slice(&adj.to_be_bytes());
        }
    }
    out
}

pub fn verify_sfnt_checksums(sfnt_bytes: &[u8]) -> Result<usize, crate::PdfError> {
    verify_sfnt_checksums_inner(sfnt_bytes).map_err(crate::PdfError::from)
}

fn verify_sfnt_checksums_inner(sfnt_bytes: &[u8]) -> Result<usize, String> {
    if sfnt_bytes.len() < 12 {
        return Err(String::from("SFNT buffer shorter than 12 bytes"));
    }
    let num_tables = u16::from_be_bytes([sfnt_bytes[4], sfnt_bytes[5]]) as usize;
    if 12 + num_tables * 16 > sfnt_bytes.len() {
        return Err(String::from("SFNT directory truncated"));
    }
    for i in 0..num_tables {
        let rec = 12 + i * 16;
        let tag = &sfnt_bytes[rec..rec + 4];
        let expected_sum = u32::from_be_bytes([
            sfnt_bytes[rec + 4],
            sfnt_bytes[rec + 5],
            sfnt_bytes[rec + 6],
            sfnt_bytes[rec + 7],
        ]);
        let off = u32::from_be_bytes([
            sfnt_bytes[rec + 8],
            sfnt_bytes[rec + 9],
            sfnt_bytes[rec + 10],
            sfnt_bytes[rec + 11],
        ]) as usize;
        let len = u32::from_be_bytes([
            sfnt_bytes[rec + 12],
            sfnt_bytes[rec + 13],
            sfnt_bytes[rec + 14],
            sfnt_bytes[rec + 15],
        ]) as usize;
        if off + len > sfnt_bytes.len() {
            return Err(String::from("SFNT table extends past EOF"));
        }
        if tag != b"head" {
            let actual = sfnt_table_checksum(&sfnt_bytes[off..off + len]);
            if actual != expected_sum {
                return Err(format!("SFNT table checksum mismatch on {:?}", tag));
            }
        }
    }
    let total_sum = sfnt_table_checksum(sfnt_bytes);
    if total_sum != 0xB1B0_AFBA {
        return Err(format!(
            "whole-font checksum 0x{:08X} != 0xB1B0AFBA",
            total_sum
        ));
    }
    Ok(num_tables)
}
