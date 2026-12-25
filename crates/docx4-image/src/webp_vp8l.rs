// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust RIFF WebP container parser and VP8L lossless bitstream decoder/encoder
//! supporting Huffman prefix codes, LZ77 back-references, color cache, and all 4 spatial transforms.

use crate::budget::PixelBudget;
use crate::{DecodedImage, ImageDecodeError};

const VP8L_SIGNATURE: u8 = 0x2F;
const MAX_HUFFMAN_BITS: usize = 15;
const MAX_VP8L_TRANSFORMS: usize = 4;
const COLOR_CACHE_MULT: u32 = 0x1e35_a7bd;
const NUM_LITERAL_CODES: usize = 256;
const NUM_LENGTH_CODES: usize = 24;
const NUM_DISTANCE_CODES: usize = 40;
const CODE_LENGTH_CODES: usize = 19;

const CODE_LENGTH_ORDER: [usize; CODE_LENGTH_CODES] = [
    17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];

const DISTANCE_MAP: [(i8, i8); 120] = [
    (0, 1),
    (1, 0),
    (1, 1),
    (-1, 1),
    (0, 2),
    (2, 0),
    (1, 2),
    (-1, 2),
    (2, 1),
    (-2, 1),
    (2, 2),
    (-2, 2),
    (0, 3),
    (3, 0),
    (1, 3),
    (-1, 3),
    (3, 1),
    (-3, 1),
    (2, 3),
    (-2, 3),
    (3, 2),
    (-3, 2),
    (0, 4),
    (4, 0),
    (1, 4),
    (-1, 4),
    (4, 1),
    (-4, 1),
    (3, 3),
    (-3, 3),
    (2, 4),
    (-2, 4),
    (4, 2),
    (-4, 2),
    (0, 5),
    (3, 4),
    (-3, 4),
    (4, 3),
    (-4, 3),
    (5, 0),
    (1, 5),
    (-1, 5),
    (5, 1),
    (-5, 1),
    (2, 5),
    (-2, 5),
    (5, 2),
    (-5, 2),
    (4, 4),
    (-4, 4),
    (3, 5),
    (-3, 5),
    (5, 3),
    (-5, 3),
    (0, 6),
    (6, 0),
    (1, 6),
    (-1, 6),
    (6, 1),
    (-6, 1),
    (2, 6),
    (-2, 6),
    (6, 2),
    (-6, 2),
    (4, 5),
    (-4, 5),
    (5, 4),
    (-5, 4),
    (3, 6),
    (-3, 6),
    (6, 3),
    (-6, 3),
    (0, 7),
    (7, 0),
    (1, 7),
    (-1, 7),
    (5, 5),
    (-5, 5),
    (7, 1),
    (-7, 1),
    (4, 6),
    (-4, 6),
    (6, 4),
    (-6, 4),
    (2, 7),
    (-2, 7),
    (7, 2),
    (-7, 2),
    (3, 7),
    (-3, 7),
    (7, 3),
    (-7, 3),
    (5, 6),
    (-5, 6),
    (6, 5),
    (-6, 5),
    (8, 0),
    (4, 7),
    (-4, 7),
    (7, 4),
    (-7, 4),
    (8, 1),
    (8, 2),
    (6, 6),
    (-6, 6),
    (8, 3),
    (5, 7),
    (-5, 7),
    (7, 5),
    (-7, 5),
    (8, 4),
    (6, 7),
    (-6, 7),
    (7, 6),
    (-7, 6),
    (8, 5),
    (7, 7),
    (-7, 7),
    (8, 6),
    (8, 7),
];

/// Decodes a RIFF `WEBP` container containing a `VP8L` lossless bitstream.
pub fn decode_webp_vp8l_with_budget(
    bytes: &[u8],
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    let payload = extract_vp8l_chunk(bytes)?;
    decode_vp8l_bitstream(payload, budget)
}

/// Extracts the `VP8L` chunk payload from a RIFF `WEBP` container.
pub(crate) fn extract_vp8l_chunk(bytes: &[u8]) -> Result<&[u8], ImageDecodeError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err(ImageDecodeError::InvalidHeader("bad RIFF WEBP header"));
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let tag = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(size)
            .ok_or(ImageDecodeError::TruncatedData)?;
        if data_end > bytes.len() {
            return Err(ImageDecodeError::TruncatedData);
        }
        if tag == b"VP8L" {
            return Ok(&bytes[data_start..data_end]);
        }
        pos = data_end + (size & 1);
    }
    Err(ImageDecodeError::UnsupportedFormat)
}

/// Decodes a raw VP8L lossless bitstream (starting with signature `0x2F`).
pub fn decode_vp8l_bitstream(
    payload: &[u8],
    budget: &PixelBudget,
) -> Result<DecodedImage, ImageDecodeError> {
    if payload.len() < 5 || payload[0] != VP8L_SIGNATURE {
        return Err(ImageDecodeError::InvalidHeader("invalid VP8L signature"));
    }
    let mut br = BitReaderLsb::new(&payload[1..]);
    let width = br.read_bits(14)? + 1;
    let height = br.read_bits(14)? + 1;
    let _alpha_is_used = br.read_bits(1)?;
    let version = br.read_bits(3)?;
    if version != 0 {
        return Err(ImageDecodeError::InvalidHeader("unsupported VP8L version"));
    }
    budget.check_dimensions(width, height)?;
    let argb = decode_vp8l_image_stream(&mut br, width, height, true, budget)?;
    let mut rgba = budget.alloc_rgba8(width, height)?;
    for (i, &px) in argb.iter().enumerate() {
        let o = i * 4;
        rgba[o] = ((px >> 16) & 0xFF) as u8;
        rgba[o + 1] = ((px >> 8) & 0xFF) as u8;
        rgba[o + 2] = (px & 0xFF) as u8;
        rgba[o + 3] = ((px >> 24) & 0xFF) as u8;
    }
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

#[derive(Clone)]
enum Vp8lTransform {
    Predictor {
        bits: u32,
        sub_w: u32,
        data: Vec<u32>,
    },
    Color {
        bits: u32,
        sub_w: u32,
        data: Vec<u32>,
    },
    SubtractGreen,
    ColorIndexing {
        width_bits: u32,
        palette: Vec<u32>,
        orig_width: u32,
    },
}

fn decode_vp8l_image_stream(
    br: &mut BitReaderLsb<'_>,
    orig_width: u32,
    height: u32,
    is_top_level: bool,
    budget: &PixelBudget,
) -> Result<Vec<u32>, ImageDecodeError> {
    let mut transforms = Vec::new();
    let mut cur_width = orig_width;
    if is_top_level {
        parse_transforms(br, &mut cur_width, height, &mut transforms, budget)?;
    }
    let color_cache_bits = read_color_cache_bits(br)?;
    let (meta_bits, meta_w, meta_img, groups) = read_huffman_groups(
        br,
        cur_width,
        height,
        color_cache_bits,
        is_top_level,
        budget,
    )?;
    let mut pixels = decode_lz77_pixels(
        br,
        cur_width,
        height,
        color_cache_bits,
        meta_bits,
        meta_w,
        &meta_img,
        &groups,
    )?;
    apply_inverse_transforms(&transforms, &mut pixels, cur_width, height)?;
    Ok(pixels)
}

fn parse_transforms(
    br: &mut BitReaderLsb<'_>,
    cur_width: &mut u32,
    height: u32,
    transforms: &mut Vec<Vp8lTransform>,
    budget: &PixelBudget,
) -> Result<(), ImageDecodeError> {
    let mut seen_mask = 0u8;
    while br.read_bits(1)? == 1 {
        if transforms.len() >= MAX_VP8L_TRANSFORMS {
            return Err(ImageDecodeError::InvalidHeader("too many VP8L transforms"));
        }
        let kind = br.read_bits(2)?;
        let bit = 1u8 << kind;
        if (seen_mask & bit) != 0 {
            return Err(ImageDecodeError::InvalidHeader("duplicate VP8L transform"));
        }
        seen_mask |= bit;
        match kind {
            0 => transforms.push(read_predictor_transform(br, *cur_width, height, budget)?),
            1 => transforms.push(read_color_transform(br, *cur_width, height, budget)?),
            2 => transforms.push(Vp8lTransform::SubtractGreen),
            3 => transforms.push(read_color_index_transform(br, cur_width, budget)?),
            _ => return Err(ImageDecodeError::InvalidHeader("invalid VP8L transform")),
        }
    }
    Ok(())
}

fn read_predictor_transform(
    br: &mut BitReaderLsb<'_>,
    width: u32,
    height: u32,
    budget: &PixelBudget,
) -> Result<Vp8lTransform, ImageDecodeError> {
    let bits = br.read_bits(3)? + 2;
    let sub_w = sub_sample_size(width, bits);
    let sub_h = sub_sample_size(height, bits);
    let data = decode_vp8l_image_stream(br, sub_w, sub_h, false, budget)?;
    Ok(Vp8lTransform::Predictor { bits, sub_w, data })
}

fn read_color_transform(
    br: &mut BitReaderLsb<'_>,
    width: u32,
    height: u32,
    budget: &PixelBudget,
) -> Result<Vp8lTransform, ImageDecodeError> {
    let bits = br.read_bits(3)? + 2;
    let sub_w = sub_sample_size(width, bits);
    let sub_h = sub_sample_size(height, bits);
    let data = decode_vp8l_image_stream(br, sub_w, sub_h, false, budget)?;
    Ok(Vp8lTransform::Color { bits, sub_w, data })
}

fn read_color_index_transform(
    br: &mut BitReaderLsb<'_>,
    cur_width: &mut u32,
    budget: &PixelBudget,
) -> Result<Vp8lTransform, ImageDecodeError> {
    let pal_size = br.read_bits(8)? + 1;
    let mut palette = decode_vp8l_image_stream(br, pal_size, 1, false, budget)?;
    for i in 1..palette.len() {
        palette[i] = add_pixels_mod256(palette[i], palette[i - 1]);
    }
    let width_bits = if pal_size <= 2 {
        3
    } else if pal_size <= 4 {
        2
    } else if pal_size <= 16 {
        1
    } else {
        0
    };
    let orig_width = *cur_width;
    *cur_width = sub_sample_size(orig_width, width_bits);
    Ok(Vp8lTransform::ColorIndexing {
        width_bits,
        palette,
        orig_width,
    })
}

fn read_color_cache_bits(br: &mut BitReaderLsb<'_>) -> Result<u32, ImageDecodeError> {
    if br.read_bits(1)? == 0 {
        return Ok(0);
    }
    let bits = br.read_bits(4)?;
    if !(1..=11).contains(&bits) {
        return Err(ImageDecodeError::InvalidHeader(
            "VP8L color cache bits out of 1..=11",
        ));
    }
    Ok(bits)
}

#[derive(Clone)]
struct HuffmanGroup {
    green: PrefixCode,
    red: PrefixCode,
    blue: PrefixCode,
    alpha: PrefixCode,
    dist: PrefixCode,
}

fn read_huffman_groups(
    br: &mut BitReaderLsb<'_>,
    width: u32,
    height: u32,
    color_cache_bits: u32,
    is_top_level: bool,
    budget: &PixelBudget,
) -> Result<(u32, u32, Vec<u32>, Vec<HuffmanGroup>), ImageDecodeError> {
    let (meta_bits, meta_w, meta_img, num_groups) =
        read_meta_prefix_info(br, width, height, is_top_level, budget)?;
    let cache_size = if color_cache_bits > 0 {
        1usize << color_cache_bits
    } else {
        0
    };
    let green_alphabet = NUM_LITERAL_CODES + NUM_LENGTH_CODES + cache_size;
    let mut groups = Vec::with_capacity(num_groups);
    for _ in 0..num_groups {
        groups.push(HuffmanGroup {
            green: read_prefix_code(br, green_alphabet)?,
            red: read_prefix_code(br, NUM_LITERAL_CODES)?,
            blue: read_prefix_code(br, NUM_LITERAL_CODES)?,
            alpha: read_prefix_code(br, NUM_LITERAL_CODES)?,
            dist: read_prefix_code(br, NUM_DISTANCE_CODES)?,
        });
    }
    Ok((meta_bits, meta_w, meta_img, groups))
}

fn read_meta_prefix_info(
    br: &mut BitReaderLsb<'_>,
    width: u32,
    height: u32,
    is_top_level: bool,
    budget: &PixelBudget,
) -> Result<(u32, u32, Vec<u32>, usize), ImageDecodeError> {
    if !is_top_level || br.read_bits(1)? == 0 {
        return Ok((0, 0, Vec::new(), 1));
    }
    let meta_bits = br.read_bits(3)? + 2;
    let meta_w = sub_sample_size(width, meta_bits);
    let meta_h = sub_sample_size(height, meta_bits);
    let meta_img = decode_vp8l_image_stream(br, meta_w, meta_h, false, budget)?;
    let mut num_groups = 1usize;
    for &px in &meta_img {
        let gid = (((px >> 8) & 0xFFFF) as usize) + 1;
        if gid > num_groups {
            num_groups = gid;
        }
    }
    if num_groups > 4096 {
        return Err(ImageDecodeError::InvalidHeader(
            "excessive VP8L Huffman groups",
        ));
    }
    Ok((meta_bits, meta_w, meta_img, num_groups))
}

#[allow(clippy::too_many_arguments)]
fn decode_lz77_pixels(
    br: &mut BitReaderLsb<'_>,
    width: u32,
    height: u32,
    color_cache_bits: u32,
    meta_bits: u32,
    meta_w: u32,
    meta_img: &[u32],
    groups: &[HuffmanGroup],
) -> Result<Vec<u32>, ImageDecodeError> {
    let total = (width as usize)
        .checked_mul(height as usize)
        .ok_or(ImageDecodeError::DimensionsTooLarge { width, height })?;
    let mut out = vec![0u32; total];
    let mut cache = if color_cache_bits > 0 {
        vec![0u32; 1usize << color_cache_bits]
    } else {
        Vec::new()
    };
    let mut idx = 0usize;
    while idx < total {
        let group = select_huffman_group(idx, width, meta_bits, meta_w, meta_img, groups)?;
        decode_lz77_step(
            br,
            group,
            width as usize,
            color_cache_bits,
            &mut out,
            &mut cache,
            &mut idx,
        )?;
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn decode_lz77_step(
    br: &mut BitReaderLsb<'_>,
    group: &HuffmanGroup,
    width: usize,
    color_cache_bits: u32,
    out: &mut [u32],
    cache: &mut [u32],
    idx: &mut usize,
) -> Result<(), ImageDecodeError> {
    let sym = group.green.decode(br)? as usize;
    if sym < NUM_LITERAL_CODES {
        let r = group.red.decode(br)?;
        let b = group.blue.decode(br)?;
        let a = group.alpha.decode(br)?;
        let px = (a << 24) | (r << 16) | ((sym as u32) << 8) | b;
        out[*idx] = px;
        cache_insert(cache, color_cache_bits, px);
        *idx += 1;
    } else if sym < NUM_LITERAL_CODES + NUM_LENGTH_CODES {
        let len = read_prefix_extra(br, sym - NUM_LITERAL_CODES)?;
        let dist_sym = group.dist.decode(br)? as usize;
        let dist_code = read_prefix_extra(br, dist_sym)?;
        let dist = plane_code_to_distance(width, dist_code);
        copy_lz77_span(out, cache, color_cache_bits, idx, len, dist)?;
    } else {
        let c_idx = sym - (NUM_LITERAL_CODES + NUM_LENGTH_CODES);
        let px = *cache.get(c_idx).ok_or(ImageDecodeError::InvalidHeader(
            "VP8L color cache index out of bounds",
        ))?;
        out[*idx] = px;
        cache_insert(cache, color_cache_bits, px);
        *idx += 1;
    }
    Ok(())
}

fn select_huffman_group<'a>(
    idx: usize,
    width: u32,
    meta_bits: u32,
    meta_w: u32,
    meta_img: &[u32],
    groups: &'a [HuffmanGroup],
) -> Result<&'a HuffmanGroup, ImageDecodeError> {
    if meta_img.is_empty() {
        return groups.first().ok_or(ImageDecodeError::InvalidHeader(
            "missing VP8L Huffman group",
        ));
    }
    let x = (idx % (width as usize)) as u32;
    let y = (idx / (width as usize)) as u32;
    let mx = x >> meta_bits;
    let my = y >> meta_bits;
    let px = *meta_img
        .get((my * meta_w + mx) as usize)
        .ok_or(ImageDecodeError::InvalidHeader(
            "VP8L meta-prefix index out of range",
        ))?;
    let gid = ((px >> 8) & 0xFFFF) as usize;
    groups.get(gid).ok_or(ImageDecodeError::InvalidHeader(
        "VP8L Huffman group ID out of range",
    ))
}

fn copy_lz77_span(
    out: &mut [u32],
    cache: &mut [u32],
    cache_bits: u32,
    idx: &mut usize,
    len: usize,
    dist: usize,
) -> Result<(), ImageDecodeError> {
    if dist == 0 || dist > *idx || *idx + len > out.len() {
        return Err(ImageDecodeError::DecompressionError(
            "VP8L LZ77 back-reference out of bounds".to_string(),
        ));
    }
    for _ in 0..len {
        let px = out[*idx - dist];
        out[*idx] = px;
        cache_insert(cache, cache_bits, px);
        *idx += 1;
    }
    Ok(())
}

#[inline]
fn cache_insert(cache: &mut [u32], cache_bits: u32, px: u32) {
    if cache_bits > 0 {
        let slot = (px.wrapping_mul(COLOR_CACHE_MULT) >> (32 - cache_bits)) as usize;
        if let Some(entry) = cache.get_mut(slot) {
            *entry = px;
        }
    }
}

fn read_prefix_extra(br: &mut BitReaderLsb<'_>, code: usize) -> Result<usize, ImageDecodeError> {
    if code < 4 {
        return Ok(code + 1);
    }
    let extra_bits = ((code - 2) >> 1) as u32;
    if extra_bits > 24 {
        return Err(ImageDecodeError::InvalidHeader(
            "VP8L LZ77 prefix extra bits overflow",
        ));
    }
    let offset = (2 + (code & 1)) << extra_bits;
    let extra = br.read_bits(extra_bits)? as usize;
    Ok(offset + extra + 1)
}

fn plane_code_to_distance(xsize: usize, plane_code: usize) -> usize {
    if plane_code > 120 {
        return plane_code - 120;
    }
    let (dx, dy) = DISTANCE_MAP[plane_code - 1];
    let dist = (dy as isize) * (xsize as isize) + (dx as isize);
    dist.max(1) as usize
}

fn apply_inverse_transforms(
    transforms: &[Vp8lTransform],
    pixels: &mut Vec<u32>,
    mut width: u32,
    height: u32,
) -> Result<(), ImageDecodeError> {
    for tr in transforms.iter().rev() {
        match tr {
            Vp8lTransform::SubtractGreen => {
                for px in pixels.iter_mut() {
                    let g = (*px >> 8) & 0xFF;
                    let r = ((*px >> 16) + g) & 0xFF;
                    let b = (*px + g) & 0xFF;
                    *px = (*px & 0xFF00_FF00) | (r << 16) | b;
                }
            }
            Vp8lTransform::Color { bits, sub_w, data } => {
                inverse_color_transform(pixels, width, height, *bits, *sub_w, data);
            }
            Vp8lTransform::Predictor { bits, sub_w, data } => {
                inverse_predictor_transform(pixels, width, height, *bits, *sub_w, data);
            }
            Vp8lTransform::ColorIndexing {
                width_bits,
                palette,
                orig_width,
            } => {
                *pixels = inverse_color_indexing(
                    pixels,
                    width,
                    height,
                    *width_bits,
                    palette,
                    *orig_width,
                );
                width = *orig_width;
            }
        }
    }
    Ok(())
}

fn inverse_color_transform(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    bits: u32,
    sub_w: u32,
    data: &[u32],
) {
    let w = width as usize;
    for y in 0..(height as usize) {
        let ty = (y as u32) >> bits;
        for x in 0..w {
            let tx = (x as u32) >> bits;
            let ct = *data.get((ty * sub_w + tx) as usize).unwrap_or(&0);
            let g_to_r = (ct & 0xFF) as i8;
            let g_to_b = ((ct >> 8) & 0xFF) as i8;
            let r_to_b = ((ct >> 16) & 0xFF) as i8;
            let px = pixels[y * w + x];
            let g = ((px >> 8) & 0xFF) as i8;
            let mut r = ((px >> 16) & 0xFF) as u8;
            let mut b = (px & 0xFF) as u8;
            r = r.wrapping_add(color_delta(g_to_r, g));
            b = b.wrapping_add(color_delta(g_to_b, g));
            b = b.wrapping_add(color_delta(r_to_b, r as i8));
            pixels[y * w + x] = (px & 0xFF00_FF00) | ((r as u32) << 16) | (b as u32);
        }
    }
}

#[inline]
fn color_delta(t: i8, c: i8) -> u8 {
    (((t as i32) * (c as i32)) >> 5) as u8
}

fn inverse_predictor_transform(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    bits: u32,
    sub_w: u32,
    data: &[u32],
) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 {
        return;
    }
    pixels[0] = add_pixels_mod256(pixels[0], 0xFF00_0000);
    for x in 1..w {
        pixels[x] = add_pixels_mod256(pixels[x], pixels[x - 1]);
    }
    for y in 1..h {
        let row = y * w;
        pixels[row] = add_pixels_mod256(pixels[row], pixels[row - w]);
        let ty = (y as u32) >> bits;
        for x in 1..w {
            let tx = (x as u32) >> bits;
            let mode = ((*data.get((ty * sub_w + tx) as usize).unwrap_or(&0) >> 8) & 0xFF) as u8;
            let left = pixels[row + x - 1];
            let top = pixels[row - w + x];
            let tl = pixels[row - w + x - 1];
            let tr = if x + 1 < w {
                pixels[row - w + x + 1]
            } else {
                pixels[row]
            };
            let pred = eval_vp8l_predictor(mode, left, top, tl, tr);
            pixels[row + x] = add_pixels_mod256(pixels[row + x], pred);
        }
    }
}

/// Evaluates any of the 14 VP8L spatial predictor modes (`0..=13`).
pub fn eval_vp8l_predictor(mode: u8, l: u32, t: u32, tl: u32, tr: u32) -> u32 {
    match mode {
        0 => 0xFF00_0000,
        1 => l,
        2 => t,
        3 => tr,
        4 => tl,
        5 => avg2(avg2(l, tr), t),
        6 => avg2(l, tl),
        7 => avg2(l, t),
        8 => avg2(tl, t),
        9 => avg2(t, tr),
        10 => avg2(avg2(l, tl), avg2(t, tr)),
        11 => select_predictor(l, t, tl),
        12 => clamped_add_sub_full(l, t, tl),
        13 => clamped_add_sub_half(avg2(l, t), tl),
        _ => 0xFF00_0000,
    }
}

#[inline]
fn add_pixels_mod256(a: u32, b: u32) -> u32 {
    let alpha_and_green = (a & 0xFF00_FF00).wrapping_add(b & 0xFF00_FF00) & 0xFF00_FF00;
    let red_and_blue = (a & 0x00FF_00FF).wrapping_add(b & 0x00FF_00FF) & 0x00FF_00FF;
    alpha_and_green | red_and_blue
}

#[inline]
fn avg2(a: u32, b: u32) -> u32 {
    (((a ^ b) & 0xFEFE_FEFE) >> 1) + (a & b)
}

fn select_predictor(l: u32, t: u32, tl: u32) -> u32 {
    let mut pa = 0i32;
    let mut pb = 0i32;
    for shift in [0, 8, 16, 24] {
        let cl = ((l >> shift) & 0xFF) as i32;
        let ct = ((t >> shift) & 0xFF) as i32;
        let ctl = ((tl >> shift) & 0xFF) as i32;
        pa += (ct - ctl).abs();
        pb += (cl - ctl).abs();
    }
    if pa <= pb {
        l
    } else {
        t
    }
}

fn clamped_add_sub_full(l: u32, t: u32, tl: u32) -> u32 {
    let mut out = 0u32;
    for shift in [0, 8, 16, 24] {
        let cl = ((l >> shift) & 0xFF) as i32;
        let ct = ((t >> shift) & 0xFF) as i32;
        let ctl = ((tl >> shift) & 0xFF) as i32;
        let v = (cl + ct - ctl).clamp(0, 255) as u32;
        out |= v << shift;
    }
    out
}

fn clamped_add_sub_half(avg: u32, tl: u32) -> u32 {
    let mut out = 0u32;
    for shift in [0, 8, 16, 24] {
        let ca = ((avg >> shift) & 0xFF) as i32;
        let ctl = ((tl >> shift) & 0xFF) as i32;
        let v = (ca + (ca - ctl) / 2).clamp(0, 255) as u32;
        out |= v << shift;
    }
    out
}

fn inverse_color_indexing(
    packed: &[u32],
    packed_w: u32,
    height: u32,
    width_bits: u32,
    palette: &[u32],
    orig_width: u32,
) -> Vec<u32> {
    let mut out = vec![0u32; (orig_width as usize) * (height as usize)];
    let bits_per_px = 8u32 >> width_bits;
    let mask = (1u32 << bits_per_px) - 1;
    let px_per_word = 1usize << width_bits;
    for y in 0..(height as usize) {
        for x in 0..(orig_width as usize) {
            let src_idx = y * (packed_w as usize) + (x / px_per_word);
            let green = (packed.get(src_idx).copied().unwrap_or(0) >> 8) & 0xFF;
            let shift = ((x % px_per_word) as u32) * bits_per_px;
            let pal_idx = ((green >> shift) & mask) as usize;
            out[y * (orig_width as usize) + x] = palette.get(pal_idx).copied().unwrap_or(0);
        }
    }
    out
}

#[inline]
fn sub_sample_size(size: u32, bits: u32) -> u32 {
    (size + (1u32 << bits) - 1) >> bits
}

#[derive(Clone)]
struct PrefixCode {
    single_symbol: Option<u32>,
    table: Vec<(u32, u8)>,
    max_bits: u8,
}

impl PrefixCode {
    fn single(sym: u32) -> Self {
        Self {
            single_symbol: Some(sym),
            table: Vec::new(),
            max_bits: 0,
        }
    }

    fn from_lengths(lengths: Vec<u8>) -> Result<Self, ImageDecodeError> {
        let mut counts = [0u32; MAX_HUFFMAN_BITS + 1];
        let mut max_bits = 0u8;
        let mut non_zero = 0usize;
        let mut last_sym = 0u32;
        for (sym, &len) in lengths.iter().enumerate() {
            if len as usize > MAX_HUFFMAN_BITS {
                return Err(ImageDecodeError::InvalidHeader(
                    "VP8L Huffman code > 15 bits",
                ));
            }
            if len > 0 {
                counts[len as usize] += 1;
                max_bits = max_bits.max(len);
                non_zero += 1;
                last_sym = sym as u32;
            }
        }
        if non_zero == 0 {
            return Ok(Self::single(0));
        }
        if non_zero == 1 {
            return Ok(Self::single(last_sym));
        }
        let table = build_lsb_huffman_table(&lengths, &counts, max_bits)?;
        Ok(Self {
            single_symbol: None,
            table,
            max_bits,
        })
    }

    fn decode(&self, br: &mut BitReaderLsb<'_>) -> Result<u32, ImageDecodeError> {
        if let Some(s) = self.single_symbol {
            return Ok(s);
        }
        let peek = br.peek_bits(self.max_bits as u32) as usize;
        let &(sym, len) = self.table.get(peek).ok_or(ImageDecodeError::InvalidHeader(
            "VP8L Huffman lookup out of bounds",
        ))?;
        if len == 0 {
            return Err(ImageDecodeError::InvalidHeader(
                "VP8L invalid Huffman symbol",
            ));
        }
        br.consume(len as u32)?;
        Ok(sym)
    }
}

fn build_lsb_huffman_table(
    lengths: &[u8],
    counts: &[u32; MAX_HUFFMAN_BITS + 1],
    max_bits: u8,
) -> Result<Vec<(u32, u8)>, ImageDecodeError> {
    let mut next_code = [0u32; MAX_HUFFMAN_BITS + 1];
    let mut code = 0u32;
    for bits in 1..=(max_bits as usize) {
        code = (code + counts[bits - 1]) << 1;
        next_code[bits] = code;
    }
    let table_size = 1usize << max_bits;
    let mut table = vec![(0u32, 0u8); table_size];
    for (sym, &len) in lengths.iter().enumerate() {
        if len == 0 {
            continue;
        }
        let c = next_code[len as usize];
        next_code[len as usize] += 1;
        let rev = reverse_bits(c, len) as usize;
        let step = 1usize << len;
        let mut idx = rev;
        while idx < table_size {
            table[idx] = (sym as u32, len);
            idx += step;
        }
    }
    Ok(table)
}

#[inline]
fn reverse_bits(mut v: u32, bits: u8) -> u32 {
    let mut out = 0u32;
    for _ in 0..bits {
        out = (out << 1) | (v & 1);
        v >>= 1;
    }
    out
}

fn read_prefix_code(
    br: &mut BitReaderLsb<'_>,
    alphabet_size: usize,
) -> Result<PrefixCode, ImageDecodeError> {
    if br.read_bits(1)? == 1 {
        return read_simple_prefix_code(br, alphabet_size);
    }
    read_normal_prefix_code(br, alphabet_size)
}

fn read_simple_prefix_code(
    br: &mut BitReaderLsb<'_>,
    alphabet_size: usize,
) -> Result<PrefixCode, ImageDecodeError> {
    let num_symbols = br.read_bits(1)? + 1;
    let is_first_8bits = br.read_bits(1)?;
    let sym0 = br.read_bits(if is_first_8bits == 1 { 8 } else { 1 })? as usize;
    if sym0 >= alphabet_size {
        return Err(ImageDecodeError::InvalidHeader(
            "VP8L simple symbol out of range",
        ));
    }
    if num_symbols == 1 {
        return Ok(PrefixCode::single(sym0 as u32));
    }
    let sym1 = br.read_bits(8)? as usize;
    if sym1 >= alphabet_size {
        return Err(ImageDecodeError::InvalidHeader(
            "VP8L second simple symbol out of range",
        ));
    }
    let mut lengths = vec![0u8; alphabet_size];
    lengths[sym0] = 1;
    lengths[sym1] = 1;
    PrefixCode::from_lengths(lengths)
}

fn read_normal_prefix_code(
    br: &mut BitReaderLsb<'_>,
    alphabet_size: usize,
) -> Result<PrefixCode, ImageDecodeError> {
    let num_cl_codes = (br.read_bits(4)? as usize) + 4;
    if num_cl_codes > CODE_LENGTH_CODES {
        return Err(ImageDecodeError::InvalidHeader(
            "invalid VP8L code-length count",
        ));
    }
    let mut cl_lengths = vec![0u8; CODE_LENGTH_CODES];
    for &idx in CODE_LENGTH_ORDER.iter().take(num_cl_codes) {
        cl_lengths[idx] = br.read_bits(3)? as u8;
    }
    let cl_tree = PrefixCode::from_lengths(cl_lengths)?;
    let max_symbol = if br.read_bits(1)? == 1 {
        let len_nbits = 2 + 2 * br.read_bits(3)?;
        let m = (br.read_bits(len_nbits)? as usize) + 2;
        if m > alphabet_size {
            return Err(ImageDecodeError::InvalidHeader(
                "VP8L max_symbol exceeds alphabet",
            ));
        }
        m
    } else {
        alphabet_size
    };
    let lengths = decode_rle_code_lengths(br, &cl_tree, alphabet_size, max_symbol)?;
    PrefixCode::from_lengths(lengths)
}

fn decode_rle_code_lengths(
    br: &mut BitReaderLsb<'_>,
    cl_tree: &PrefixCode,
    alphabet_size: usize,
    mut max_symbol: usize,
) -> Result<Vec<u8>, ImageDecodeError> {
    let mut lengths = vec![0u8; alphabet_size];
    let mut prev_len = 8u8;
    let mut sym = 0usize;
    while sym < alphabet_size {
        if max_symbol == 0 {
            break;
        }
        max_symbol -= 1;
        let code = cl_tree.decode(br)?;
        if code < 16 {
            lengths[sym] = code as u8;
            sym += 1;
            if code != 0 {
                prev_len = code as u8;
            }
        } else {
            let (repeat, val) = match code {
                16 => ((br.read_bits(2)? as usize) + 3, prev_len),
                17 => ((br.read_bits(3)? as usize) + 3, 0),
                18 => ((br.read_bits(7)? as usize) + 11, 0),
                _ => return Err(ImageDecodeError::InvalidHeader("invalid VP8L RLE code")),
            };
            if sym + repeat > alphabet_size {
                return Err(ImageDecodeError::InvalidHeader(
                    "VP8L RLE code lengths overflow",
                ));
            }
            lengths[sym..sym + repeat].fill(val);
            sym += repeat;
        }
    }
    Ok(lengths)
}

struct BitReaderLsb<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bits_in_buf: u32,
}

impl<'a> BitReaderLsb<'a> {
    fn new(data: &'a [u8]) -> Self {
        let mut r = Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bits_in_buf: 0,
        };
        r.refill();
        r
    }

    fn refill(&mut self) {
        while self.bits_in_buf <= 56 && self.byte_pos < self.data.len() {
            self.bit_buf |= (self.data[self.byte_pos] as u64) << self.bits_in_buf;
            self.byte_pos += 1;
            self.bits_in_buf += 8;
        }
    }

    fn peek_bits(&mut self, n: u32) -> u32 {
        self.refill();
        if n == 0 {
            return 0;
        }
        (self.bit_buf & ((1u64 << n) - 1)) as u32
    }

    fn consume(&mut self, n: u32) -> Result<(), ImageDecodeError> {
        self.refill();
        if n > self.bits_in_buf {
            return Err(ImageDecodeError::TruncatedData);
        }
        self.bit_buf >>= n;
        self.bits_in_buf -= n;
        Ok(())
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, ImageDecodeError> {
        if n == 0 {
            return Ok(0);
        }
        self.refill();
        if n > self.bits_in_buf {
            return Err(ImageDecodeError::TruncatedData);
        }
        let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bits_in_buf -= n;
        Ok(val)
    }
}

struct BitWriterLsb {
    out: Vec<u8>,
    bit_buf: u64,
    bits_in_buf: u32,
}

impl BitWriterLsb {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            bit_buf: 0,
            bits_in_buf: 0,
        }
    }

    fn write_bits(&mut self, val: u32, n: u32) {
        if n == 0 {
            return;
        }
        let mask = (1u64 << n) - 1;
        self.bit_buf |= ((val as u64) & mask) << self.bits_in_buf;
        self.bits_in_buf += n;
        while self.bits_in_buf >= 8 {
            self.out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf >>= 8;
            self.bits_in_buf -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits_in_buf > 0 {
            self.out.push((self.bit_buf & 0xFF) as u8);
        }
        self.out
    }
}

/// Encodes an RGBA8 image into a valid RIFF `WEBP` `VP8L` lossless file.
pub fn encode_webp_vp8l(img: &DecodedImage) -> Result<Vec<u8>, ImageDecodeError> {
    if img.width == 0 || img.height == 0 || img.width > 16384 || img.height > 16384 {
        return Err(ImageDecodeError::DimensionsTooLarge {
            width: img.width,
            height: img.height,
        });
    }
    let mut bw = BitWriterLsb::new();
    bw.write_bits(img.width - 1, 14);
    bw.write_bits(img.height - 1, 14);
    bw.write_bits(1, 1);
    bw.write_bits(0, 3);
    bw.write_bits(1, 1);
    bw.write_bits(2, 2);
    bw.write_bits(0, 1);
    bw.write_bits(0, 1);
    bw.write_bits(0, 1);
    write_fixed_8bit_code(&mut bw, NUM_LITERAL_CODES + NUM_LENGTH_CODES);
    write_fixed_8bit_code(&mut bw, NUM_LITERAL_CODES);
    write_fixed_8bit_code(&mut bw, NUM_LITERAL_CODES);
    write_fixed_8bit_code(&mut bw, NUM_LITERAL_CODES);
    write_single_symbol_code(&mut bw, 0);
    for px in img.rgba.as_chunks::<4>().0 {
        let g = px[1];
        let r = px[0].wrapping_sub(g);
        let b = px[2].wrapping_sub(g);
        let a = px[3];
        bw.write_bits(reverse_bits(g as u32, 8), 8);
        bw.write_bits(reverse_bits(r as u32, 8), 8);
        bw.write_bits(reverse_bits(b as u32, 8), 8);
        bw.write_bits(reverse_bits(a as u32, 8), 8);
    }
    let mut vp8l = vec![VP8L_SIGNATURE];
    vp8l.extend_from_slice(&bw.finish());
    Ok(wrap_vp8l_in_riff(&vp8l))
}

fn write_single_symbol_code(bw: &mut BitWriterLsb, sym: u32) {
    bw.write_bits(1, 1);
    bw.write_bits(0, 1);
    bw.write_bits(0, 1);
    bw.write_bits(sym & 1, 1);
}

fn write_fixed_8bit_code(bw: &mut BitWriterLsb, alphabet_size: usize) {
    bw.write_bits(0, 1);
    bw.write_bits(15, 4);
    for &idx in &CODE_LENGTH_ORDER {
        let len = match idx {
            8 => 2,
            16 => 2,
            0 | 18 => 2,
            _ => 0,
        };
        bw.write_bits(len, 3);
    }
    bw.write_bits(0, 1);
    bw.write_bits(reverse_bits(1, 2), 2);
    let mut remaining = 255usize;
    while remaining > 0 {
        let run = remaining.min(6);
        bw.write_bits(reverse_bits(2, 2), 2);
        bw.write_bits((run - 3) as u32, 2);
        remaining -= run;
    }
    let tail_zeros = alphabet_size.saturating_sub(256);
    if tail_zeros > 0 {
        if tail_zeros >= 11 {
            bw.write_bits(reverse_bits(3, 2), 2);
            bw.write_bits((tail_zeros - 11) as u32, 7);
        } else {
            for _ in 0..tail_zeros {
                bw.write_bits(reverse_bits(0, 2), 2);
            }
        }
    }
}

fn wrap_vp8l_in_riff(vp8l: &[u8]) -> Vec<u8> {
    let pad = vp8l.len() & 1;
    let riff_size = (4 + 8 + vp8l.len() + pad) as u32;
    let mut out = Vec::with_capacity(12 + 8 + vp8l.len() + pad);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(b"VP8L");
    out.extend_from_slice(&(vp8l.len() as u32).to_le_bytes());
    out.extend_from_slice(vp8l);
    if pad == 1 {
        out.push(0);
    }
    out
}
