// SPDX-License-Identifier: MIT OR Apache-2.0
//! TrueType `glyf` outline decoding, `cmap` format 4/12 lookup, and embedded font unwrapping.

use crate::{GlyphOutline, LineSegmentF32, TableSlice, TtfError};

pub(crate) fn f2dot14_to_f32(raw: i16) -> f32 {
    (raw as f32) / 16384.0
}

pub(crate) fn decode_simple_glyph(
    data: &[u8],
    mut ptr: usize,
    limit: usize,
    num_contours: usize,
) -> Option<Vec<LineSegmentF32>> {
    if num_contours == 0 {
        return Some(Vec::new());
    }
    if ptr + num_contours * 2 + 2 > limit {
        return None;
    }
    let mut end_pts = Vec::with_capacity(num_contours);
    for i in 0..num_contours {
        end_pts.push(read_u16_be(data, ptr + i * 2).ok()? as usize);
    }
    ptr += num_contours * 2;
    let num_points = (*end_pts.last()?) + 1;

    let instr_len = read_u16_be(data, ptr).ok()? as usize;
    ptr += 2 + instr_len;
    if ptr > limit {
        return None;
    }

    let mut flags = Vec::with_capacity(num_points);
    while flags.len() < num_points {
        if ptr >= limit {
            return None;
        }
        let f = data[ptr];
        ptr += 1;
        flags.push(f);
        if (f & 0x08) != 0 {
            if ptr >= limit {
                return None;
            }
            let repeat = data[ptr] as usize;
            ptr += 1;
            for _ in 0..repeat {
                if flags.len() < num_points {
                    flags.push(f);
                }
            }
        }
    }

    let mut xs = Vec::with_capacity(num_points);
    let mut cur_x: i32 = 0;
    for &f in &flags {
        if (f & 0x02) != 0 {
            if ptr >= limit {
                return None;
            }
            let d = data[ptr] as i32;
            ptr += 1;
            cur_x += if (f & 0x10) != 0 { d } else { -d };
        } else if (f & 0x10) == 0 {
            if ptr + 2 > limit {
                return None;
            }
            cur_x += read_i16_be(data, ptr).ok()? as i32;
            ptr += 2;
        }
        xs.push(cur_x as f32);
    }

    let mut ys = Vec::with_capacity(num_points);
    let mut cur_y: i32 = 0;
    for &f in &flags {
        if (f & 0x04) != 0 {
            if ptr >= limit {
                return None;
            }
            let d = data[ptr] as i32;
            ptr += 1;
            cur_y += if (f & 0x20) != 0 { d } else { -d };
        } else if (f & 0x20) == 0 {
            if ptr + 2 > limit {
                return None;
            }
            cur_y += read_i16_be(data, ptr).ok()? as i32;
            ptr += 2;
        }
        ys.push(cur_y as f32);
    }

    let mut segments = Vec::new();
    let mut start_pt = 0usize;
    for &end_pt in &end_pts {
        if end_pt >= num_points || start_pt > end_pt {
            break;
        }
        flatten_quadratic_contour(
            &xs[start_pt..=end_pt],
            &ys[start_pt..=end_pt],
            &flags[start_pt..=end_pt],
            &mut segments,
        );
        start_pt = end_pt + 1;
    }
    Some(segments)
}

pub(crate) fn flatten_quadratic_contour(
    xs: &[f32],
    ys: &[f32],
    flags: &[u8],
    out: &mut Vec<LineSegmentF32>,
) {
    let n = xs.len();
    if n < 2 {
        return;
    }
    let on = |i: usize| (flags[i] & 0x01) != 0;

    let mut pts: Vec<(f32, f32, bool)> = Vec::with_capacity(n * 2);
    for i in 0..n {
        let cur_on = on(i);
        pts.push((xs[i], ys[i], cur_on));
        let next = (i + 1) % n;
        if !cur_on && !on(next) {
            pts.push(((xs[i] + xs[next]) * 0.5, (ys[i] + ys[next]) * 0.5, true));
        }
    }

    let first_on = match pts.iter().position(|p| p.2) {
        Some(idx) => idx,
        None => {
            let mx = (pts[0].0 + pts[pts.len() - 1].0) * 0.5;
            let my = (pts[0].1 + pts[pts.len() - 1].1) * 0.5;
            pts.insert(0, (mx, my, true));
            0
        }
    };

    let m = pts.len();
    let (mut cx, mut cy, _) = pts[first_on];
    let mut step = 1usize;
    while step <= m {
        let idx = (first_on + step) % m;
        let (px, py, is_on) = pts[idx];
        if is_on {
            if (cx - px).abs() > 1e-4 || (cy - py).abs() > 1e-4 {
                out.push(LineSegmentF32 {
                    x0: cx,
                    y0: cy,
                    x1: px,
                    y1: py,
                });
            }
            cx = px;
            cy = py;
            step += 1;
        } else {
            let next_idx = (idx + 1) % m;
            let (ex, ey, _) = pts[next_idx];
            const STEPS: usize = 6;
            let mut prev_x = cx;
            let mut prev_y = cy;
            for k in 1..=STEPS {
                let t = (k as f32) / (STEPS as f32);
                let omt = 1.0 - t;
                let bx = omt * omt * cx + 2.0 * omt * t * px + t * t * ex;
                let by = omt * omt * cy + 2.0 * omt * t * py + t * t * ey;
                out.push(LineSegmentF32 {
                    x0: prev_x,
                    y0: prev_y,
                    x1: bx,
                    y1: by,
                });
                prev_x = bx;
                prev_y = by;
            }
            cx = ex;
            cy = ey;
            step += 2;
        }
    }
}

pub(crate) fn locate_cmap_subtables(
    data: &[u8],
    cmap: TableSlice,
) -> Result<(Option<usize>, Option<usize>), TtfError> {
    if cmap.length < 4 {
        return Err(TtfError::MalformedTable("cmap header"));
    }
    let num_sub = read_u16_be(data, cmap.offset + 2)? as usize;
    if cmap.offset + 4 + num_sub * 8 > data.len() {
        return Err(TtfError::TruncatedData);
    }
    let mut fmt12 = None;
    let mut fmt4 = None;

    for i in 0..num_sub {
        let rec = cmap.offset + 4 + i * 8;
        let platform = read_u16_be(data, rec)?;
        let encoding = read_u16_be(data, rec + 2)?;
        let rel_off = read_u32_be(data, rec + 4)? as usize;
        let sub_off = cmap.offset + rel_off;
        if sub_off + 4 > data.len() {
            continue;
        }
        let fmt = read_u16_be(data, sub_off)?;
        let unicode_compatible =
            platform == 0 || (platform == 3 && (encoding == 1 || encoding == 10));
        if !unicode_compatible {
            continue;
        }
        if fmt == 12 && fmt12.is_none() {
            fmt12 = Some(sub_off);
        } else if fmt == 4 && fmt4.is_none() {
            fmt4 = Some(sub_off);
        }
    }
    Ok((fmt12, fmt4))
}

pub(crate) fn lookup_cmap_format12(data: &[u8], off: usize, cp: u32) -> Option<u16> {
    if off + 16 > data.len() {
        return None;
    }
    let num_groups = read_u32_be(data, off + 12).ok()? as usize;
    let groups_start = off + 16;
    if groups_start + num_groups * 12 > data.len() {
        return None;
    }
    let mut lo = 0usize;
    let mut hi = num_groups;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let g = groups_start + mid * 12;
        let start_char = read_u32_be(data, g).ok()?;
        let end_char = read_u32_be(data, g + 4).ok()?;
        if cp < start_char {
            hi = mid;
        } else if cp > end_char {
            lo = mid + 1;
        } else {
            let start_gid = read_u32_be(data, g + 8).ok()?;
            return Some((start_gid + (cp - start_char)) as u16);
        }
    }
    None
}

pub(crate) fn lookup_cmap_format4(data: &[u8], off: usize, cp: u16) -> Option<u16> {
    if off + 14 > data.len() {
        return None;
    }
    let seg_count_x2 = read_u16_be(data, off + 6).ok()? as usize;
    let seg_count = seg_count_x2 / 2;
    let end_codes = off + 14;
    let start_codes = end_codes + seg_count_x2 + 2;
    let id_deltas = start_codes + seg_count_x2;
    let id_range_offsets = id_deltas + seg_count_x2;
    if id_range_offsets + seg_count_x2 > data.len() {
        return None;
    }

    let mut lo = 0usize;
    let mut hi = seg_count;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let end_c = read_u16_be(data, end_codes + mid * 2).ok()?;
        if cp > end_c {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo >= seg_count {
        return None;
    }
    let start_c = read_u16_be(data, start_codes + lo * 2).ok()?;
    if cp < start_c {
        return Some(0);
    }
    let delta = read_i16_be(data, id_deltas + lo * 2).ok()? as i32;
    let range_off_pos = id_range_offsets + lo * 2;
    let range_off = read_u16_be(data, range_off_pos).ok()? as usize;
    if range_off == 0 {
        Some(((cp as i32 + delta) & 0xFFFF) as u16)
    } else {
        let glyph_addr = range_off_pos + range_off + ((cp - start_c) as usize) * 2;
        if glyph_addr + 2 > data.len() {
            return None;
        }
        let g = read_u16_be(data, glyph_addr).ok()?;
        if g == 0 {
            Some(0)
        } else {
            Some(((g as i32 + delta) & 0xFFFF) as u16)
        }
    }
}

#[inline]
pub(crate) fn read_u16_be(data: &[u8], off: usize) -> Result<u16, TtfError> {
    if off + 2 > data.len() {
        return Err(TtfError::TruncatedData);
    }
    Ok(u16::from_be_bytes([data[off], data[off + 1]]))
}

#[inline]
pub(crate) fn read_i16_be(data: &[u8], off: usize) -> Result<i16, TtfError> {
    if off + 2 > data.len() {
        return Err(TtfError::TruncatedData);
    }
    Ok(i16::from_be_bytes([data[off], data[off + 1]]))
}

#[inline]
pub(crate) fn read_u32_be(data: &[u8], off: usize) -> Result<u32, TtfError> {
    if off + 4 > data.len() {
        return Err(TtfError::TruncatedData);
    }
    Ok(u32::from_be_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
    ]))
}

type SimpleGlyphRawPoints = (Vec<(f32, f32)>, Vec<u8>, Vec<usize>);

pub(crate) fn decode_simple_glyph_raw_points(slice: &[u8]) -> Option<SimpleGlyphRawPoints> {
    let nc = read_i16_be(slice, 0).ok()? as usize;
    if nc == 0 || 10 + nc * 2 + 2 > slice.len() {
        return None;
    }
    let mut ends = Vec::with_capacity(nc);
    for i in 0..nc {
        ends.push(read_u16_be(slice, 10 + i * 2).ok()? as usize);
    }
    let npts = (*ends.last()?) + 1;
    let instr_len = read_u16_be(slice, 10 + nc * 2).ok()? as usize;
    let mut ptr = 12 + nc * 2 + instr_len;
    let flags = read_glyf_flags(slice, &mut ptr, npts)?;
    let xs = read_glyf_coords(slice, &mut ptr, &flags, 0x02, 0x10)?;
    let ys = read_glyf_coords(slice, &mut ptr, &flags, 0x04, 0x20)?;
    let pts = xs.into_iter().zip(ys).collect();
    Some((pts, flags, ends))
}

fn read_glyf_flags(slice: &[u8], ptr: &mut usize, npts: usize) -> Option<Vec<u8>> {
    let mut flags = Vec::with_capacity(npts);
    while flags.len() < npts {
        let f = *slice.get(*ptr)?;
        *ptr += 1;
        flags.push(f);
        if (f & 0x08) != 0 {
            let rep = *slice.get(*ptr)? as usize;
            *ptr += 1;
            for _ in 0..rep {
                if flags.len() < npts {
                    flags.push(f);
                }
            }
        }
    }
    Some(flags)
}

fn read_glyf_coords(
    slice: &[u8],
    ptr: &mut usize,
    flags: &[u8],
    short_bit: u8,
    same_or_pos_bit: u8,
) -> Option<Vec<f32>> {
    let mut out = Vec::with_capacity(flags.len());
    let mut cur: i32 = 0;
    for &f in flags {
        if (f & short_bit) != 0 {
            let d = *slice.get(*ptr)? as i32;
            *ptr += 1;
            cur += if (f & same_or_pos_bit) != 0 { d } else { -d };
        } else if (f & same_or_pos_bit) == 0 {
            cur += read_i16_be(slice, *ptr).ok()? as i32;
            *ptr += 2;
        }
        out.push(cur as f32);
    }
    Some(out)
}

pub(crate) fn flatten_varied_contours(
    pts: &[(f32, f32)],
    flags: &[u8],
    ends: &[usize],
) -> GlyphOutline {
    let xs: Vec<f32> = pts.iter().map(|p| p.0).collect();
    let ys: Vec<f32> = pts.iter().map(|p| p.1).collect();
    let mut segments = Vec::new();
    let mut start = 0usize;
    for &end in ends {
        if end < pts.len() && start <= end {
            flatten_quadratic_contour(
                &xs[start..=end],
                &ys[start..=end],
                &flags[start..=end],
                &mut segments,
            );
        }
        start = end + 1;
    }
    if segments.is_empty() {
        return GlyphOutline::default();
    }
    let mut b = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for s in &segments {
        b.0 = b.0.min(s.x0).min(s.x1);
        b.1 = b.1.min(s.y0).min(s.y1);
        b.2 = b.2.max(s.x0).max(s.x1);
        b.3 = b.3.max(s.y0).max(s.y1);
    }
    GlyphOutline {
        xmin: b.0.floor() as i16,
        ymin: b.1.floor() as i16,
        xmax: b.2.ceil() as i16,
        ymax: b.3.ceil() as i16,
        segments,
    }
}

pub fn decode_embedded_or_web_font(
    raw: &[u8],
    odttf_guid: Option<&str>,
) -> Result<Vec<u8>, TtfError> {
    if let Some(guid) = odttf_guid {
        return crate::woff_odttf::xor_odttf_font_bytes(raw, guid)
            .map_err(|_| TtfError::MalformedTable("odttf guid"));
    }
    if raw.starts_with(b"wOFF") {
        return crate::woff_odttf::decode_woff1_to_sfnt(raw)
            .map_err(|_| TtfError::MalformedTable("WOFF1"));
    }
    Ok(raw.to_vec())
}
