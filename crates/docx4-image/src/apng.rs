// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust APNG (`acTL` / `fcTL` / `fdAT`) animated PNG decoder, frame compositor, and encoder.

use crate::budget::PixelBudget;
use crate::{DecodedImage, ImageDecodeError};
use docx4_flate::{self as zlib_ffi, crc32_ieee};

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_APNG_FRAMES: u32 = 1024;

/// APNG frame disposal method (`fcTL` byte 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApngDisposeOp {
    None,
    Background,
    Previous,
}

/// APNG frame blending mode (`fcTL` byte 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApngBlendOp {
    Source,
    Over,
}

/// Decoded APNG `fcTL` frame control metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApngFrameControl {
    pub sequence_number: u32,
    pub width: u32,
    pub height: u32,
    pub x_offset: u32,
    pub y_offset: u32,
    pub delay_num: u16,
    pub delay_den: u16,
    pub dispose_op: ApngDisposeOp,
    pub blend_op: ApngBlendOp,
}

impl ApngFrameControl {
    /// Returns the frame duration in milliseconds per APNG specification (`den == 0` -> `100`).
    pub fn delay_ms(&self) -> u32 {
        let den = if self.delay_den == 0 {
            100u32
        } else {
            self.delay_den as u32
        };
        ((self.delay_num as u32) * 1000) / den
    }
}

/// Composited full-canvas APNG frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApngFrame {
    pub image: DecodedImage,
    pub delay_ms: u32,
    pub dispose_op: ApngDisposeOp,
    pub blend_op: ApngBlendOp,
}

/// Complete decoded APNG animation sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApngAnimation {
    pub width: u32,
    pub height: u32,
    pub num_plays: u32,
    pub frames: Vec<ApngFrame>,
}

struct PngIhdr {
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
}

struct RawApngFrame {
    ctrl: ApngFrameControl,
    zlib_stream: Vec<u8>,
}

/// Decodes and composites all frames of an APNG (or single-frame PNG) respecting `PixelBudget`.
pub fn decode_apng_with_budget(
    bytes: &[u8],
    budget: &PixelBudget,
) -> Result<ApngAnimation, ImageDecodeError> {
    if bytes.len() < 33 || !bytes.starts_with(PNG_SIG) {
        return Err(ImageDecodeError::InvalidHeader("bad PNG/APNG signature"));
    }
    let parsed = parse_apng_chunks(bytes, budget)?;
    if parsed.raw_frames.is_empty() {
        let single = crate::decode_png_with_budget(bytes, budget)?;
        return Ok(ApngAnimation {
            width: single.width,
            height: single.height,
            num_plays: 1,
            frames: vec![ApngFrame {
                image: single,
                delay_ms: 0,
                dispose_op: ApngDisposeOp::None,
                blend_op: ApngBlendOp::Source,
            }],
        });
    }
    composite_apng_frames(&parsed, budget)
}

struct ParsedApng {
    ihdr: PngIhdr,
    palette: Vec<[u8; 3]>,
    trns: Vec<u8>,
    num_plays: u32,
    raw_frames: Vec<RawApngFrame>,
}

struct ApngParseAccum {
    ihdr: Option<PngIhdr>,
    palette: Vec<[u8; 3]>,
    trns: Vec<u8>,
    num_plays: u32,
    expected_frames: Option<u32>,
    expected_seq: u32,
    raw_frames: Vec<RawApngFrame>,
    seen_idat: bool,
}

fn parse_apng_chunks(bytes: &[u8], budget: &PixelBudget) -> Result<ParsedApng, ImageDecodeError> {
    let mut acc = ApngParseAccum {
        ihdr: None,
        palette: Vec::new(),
        trns: Vec::new(),
        num_plays: 0,
        expected_frames: None,
        expected_seq: 0,
        raw_frames: Vec::new(),
        seen_idat: false,
    };
    let mut pos = 8usize;
    while pos + 12 <= bytes.len() {
        let (tag, chunk, next_pos) = read_png_chunk_checked(bytes, pos)?;
        pos = next_pos;
        if tag == b"IEND" {
            break;
        }
        process_apng_chunk(&mut acc, tag, chunk, budget)?;
    }
    let ihdr = acc
        .ihdr
        .ok_or(ImageDecodeError::InvalidHeader("missing IHDR"))?;
    if let Some(nf) = acc.expected_frames {
        if acc.raw_frames.len() != nf as usize {
            return Err(ImageDecodeError::InvalidHeader("acTL num_frames mismatch"));
        }
    }
    Ok(ParsedApng {
        ihdr,
        palette: acc.palette,
        trns: acc.trns,
        num_plays: acc.num_plays,
        raw_frames: acc.raw_frames,
    })
}

fn process_apng_chunk(
    acc: &mut ApngParseAccum,
    tag: &[u8],
    chunk: &[u8],
    budget: &PixelBudget,
) -> Result<(), ImageDecodeError> {
    match tag {
        b"IHDR" => acc.ihdr = Some(parse_ihdr(chunk, budget)?),
        b"PLTE" => parse_plte(chunk, &mut acc.palette)?,
        b"tRNS" => acc.trns = chunk.to_vec(),
        b"acTL" => {
            let (nf, np) = parse_actl(chunk)?;
            acc.expected_frames = Some(nf);
            acc.num_plays = np;
        }
        b"fcTL" => {
            let h = acc
                .ihdr
                .as_ref()
                .ok_or(ImageDecodeError::InvalidHeader("fcTL before IHDR"))?;
            let ctrl = parse_fctl(chunk, h, acc.expected_seq)?;
            acc.expected_seq = acc.expected_seq.wrapping_add(1);
            acc.raw_frames.push(RawApngFrame {
                ctrl,
                zlib_stream: Vec::new(),
            });
        }
        b"IDAT" => {
            acc.seen_idat = true;
            if let Some(frame) = acc.raw_frames.last_mut() {
                frame.zlib_stream.extend_from_slice(chunk);
            }
        }
        b"fdAT" => append_fdat_chunk(acc, chunk)?,
        _ => {}
    }
    Ok(())
}

fn append_fdat_chunk(acc: &mut ApngParseAccum, chunk: &[u8]) -> Result<(), ImageDecodeError> {
    if !acc.seen_idat || chunk.len() < 4 {
        return Err(ImageDecodeError::InvalidHeader("invalid fdAT chunk"));
    }
    let seq = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    if seq != acc.expected_seq {
        return Err(ImageDecodeError::InvalidHeader(
            "APNG sequence number mismatch",
        ));
    }
    acc.expected_seq = acc.expected_seq.wrapping_add(1);
    let frame = acc
        .raw_frames
        .last_mut()
        .ok_or(ImageDecodeError::InvalidHeader(
            "fdAT without preceding fcTL",
        ))?;
    frame.zlib_stream.extend_from_slice(&chunk[4..]);
    Ok(())
}

fn read_png_chunk_checked(
    bytes: &[u8],
    pos: usize,
) -> Result<(&[u8], &[u8], usize), ImageDecodeError> {
    let len =
        u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
    let tag = &bytes[pos + 4..pos + 8];
    let data_start = pos + 8;
    let data_end = data_start
        .checked_add(len)
        .ok_or(ImageDecodeError::TruncatedData)?;
    if data_end + 4 > bytes.len() {
        return Err(ImageDecodeError::TruncatedData);
    }
    let expected_crc = u32::from_be_bytes([
        bytes[data_end],
        bytes[data_end + 1],
        bytes[data_end + 2],
        bytes[data_end + 3],
    ]);
    let actual_crc = crc32_ieee(&bytes[pos + 4..data_end]);
    if actual_crc != expected_crc {
        return Err(ImageDecodeError::InvalidHeader("APNG chunk CRC32 mismatch"));
    }
    Ok((tag, &bytes[data_start..data_end], data_end + 4))
}

fn parse_ihdr(chunk: &[u8], budget: &PixelBudget) -> Result<PngIhdr, ImageDecodeError> {
    if chunk.len() != 13 {
        return Err(ImageDecodeError::InvalidHeader("invalid IHDR length"));
    }
    let width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    let height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
    budget.check_dimensions(width, height)?;
    let bit_depth = chunk[8];
    let color_type = chunk[9];
    if chunk[10] != 0 || chunk[11] != 0 || chunk[12] != 0 {
        return Err(ImageDecodeError::InvalidHeader(
            "unsupported APNG IHDR compression/interlace",
        ));
    }
    Ok(PngIhdr {
        width,
        height,
        bit_depth,
        color_type,
    })
}

fn parse_plte(chunk: &[u8], palette: &mut Vec<[u8; 3]>) -> Result<(), ImageDecodeError> {
    if !chunk.len().is_multiple_of(3) || chunk.len() > 768 {
        return Err(ImageDecodeError::InvalidHeader("invalid PLTE chunk"));
    }
    palette.clear();
    for rgb in chunk.as_chunks::<3>().0 {
        palette.push([rgb[0], rgb[1], rgb[2]]);
    }
    Ok(())
}

fn parse_actl(chunk: &[u8]) -> Result<(u32, u32), ImageDecodeError> {
    if chunk.len() != 8 {
        return Err(ImageDecodeError::InvalidHeader("invalid acTL chunk length"));
    }
    let num_frames = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    let num_plays = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
    if num_frames == 0 || num_frames > MAX_APNG_FRAMES {
        return Err(ImageDecodeError::InvalidHeader(
            "acTL num_frames out of bounds",
        ));
    }
    Ok((num_frames, num_plays))
}

fn parse_fctl(
    chunk: &[u8],
    ihdr: &PngIhdr,
    expected_seq: u32,
) -> Result<ApngFrameControl, ImageDecodeError> {
    if chunk.len() != 26 {
        return Err(ImageDecodeError::InvalidHeader("invalid fcTL chunk length"));
    }
    let seq = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    if seq != expected_seq {
        return Err(ImageDecodeError::InvalidHeader("fcTL sequence number gap"));
    }
    let width = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
    let height = u32::from_be_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]);
    let x_offset = u32::from_be_bytes([chunk[12], chunk[13], chunk[14], chunk[15]]);
    let y_offset = u32::from_be_bytes([chunk[16], chunk[17], chunk[18], chunk[19]]);
    if width == 0
        || height == 0
        || x_offset.saturating_add(width) > ihdr.width
        || y_offset.saturating_add(height) > ihdr.height
    {
        return Err(ImageDecodeError::InvalidHeader(
            "fcTL frame rect exceeds canvas",
        ));
    }
    let (dispose_op, blend_op) = decode_fctl_ops(chunk[24], chunk[25])?;
    Ok(ApngFrameControl {
        sequence_number: seq,
        width,
        height,
        x_offset,
        y_offset,
        delay_num: u16::from_be_bytes([chunk[20], chunk[21]]),
        delay_den: u16::from_be_bytes([chunk[22], chunk[23]]),
        dispose_op,
        blend_op,
    })
}

fn decode_fctl_ops(
    dispose: u8,
    blend: u8,
) -> Result<(ApngDisposeOp, ApngBlendOp), ImageDecodeError> {
    let d = match dispose {
        0 => ApngDisposeOp::None,
        1 => ApngDisposeOp::Background,
        2 => ApngDisposeOp::Previous,
        _ => return Err(ImageDecodeError::InvalidHeader("invalid fcTL dispose_op")),
    };
    let b = match blend {
        0 => ApngBlendOp::Source,
        1 => ApngBlendOp::Over,
        _ => return Err(ImageDecodeError::InvalidHeader("invalid fcTL blend_op")),
    };
    Ok((d, b))
}

fn composite_apng_frames(
    parsed: &ParsedApng,
    budget: &PixelBudget,
) -> Result<ApngAnimation, ImageDecodeError> {
    let canvas_bytes = budget.check_dimensions(parsed.ihdr.width, parsed.ihdr.height)?;
    if canvas_bytes.saturating_mul(parsed.raw_frames.len().max(1)) > budget.max_decoded_bytes {
        return Err(ImageDecodeError::DimensionsTooLarge {
            width: parsed.ihdr.width,
            height: parsed.ihdr.height,
        });
    }
    let mut canvas = vec![0u8; canvas_bytes];
    let mut frames = Vec::with_capacity(parsed.raw_frames.len());
    for raw in &parsed.raw_frames {
        let sub_rgba = decode_subframe_rgba(
            &raw.zlib_stream,
            raw.ctrl.width,
            raw.ctrl.height,
            &parsed.ihdr,
            &parsed.palette,
            &parsed.trns,
            budget,
        )?;
        let prev = (raw.ctrl.dispose_op == ApngDisposeOp::Previous).then(|| canvas.clone());
        blit_subframe(&mut canvas, parsed.ihdr.width, &sub_rgba, &raw.ctrl);
        frames.push(ApngFrame {
            image: DecodedImage {
                width: parsed.ihdr.width,
                height: parsed.ihdr.height,
                rgba: canvas.clone(),
            },
            delay_ms: raw.ctrl.delay_ms(),
            dispose_op: raw.ctrl.dispose_op,
            blend_op: raw.ctrl.blend_op,
        });
        apply_dispose(&mut canvas, parsed.ihdr.width, &raw.ctrl, prev);
    }
    Ok(ApngAnimation {
        width: parsed.ihdr.width,
        height: parsed.ihdr.height,
        num_plays: parsed.num_plays,
        frames,
    })
}

fn decode_subframe_rgba(
    zstream: &[u8],
    width: u32,
    height: u32,
    ihdr: &PngIhdr,
    palette: &[[u8; 3]],
    trns: &[u8],
    budget: &PixelBudget,
) -> Result<Vec<u8>, ImageDecodeError> {
    let channels: usize = match ihdr.color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => {
            return Err(ImageDecodeError::InvalidHeader(
                "unsupported APNG color_type",
            ))
        }
    };
    let bits_per_px = channels * (ihdr.bit_depth as usize);
    let stride = ((width as usize) * bits_per_px).div_ceil(8);
    let expected = (stride + 1) * (height as usize);
    let inflated = zlib_ffi::inflate_zlib_bounded(zstream, expected.max(4096))
        .map_err(|e| ImageDecodeError::DecompressionError(e.to_string()))?;
    if inflated.len() < expected {
        return Err(ImageDecodeError::TruncatedData);
    }
    let bpp = bits_per_px.div_ceil(8).max(1);
    let unfiltered = unfilter_scanlines(&inflated, height as usize, stride, bpp)?;
    expand_to_rgba8(&unfiltered, width, height, ihdr, palette, trns, budget)
}

fn unfilter_scanlines(
    inflated: &[u8],
    height: usize,
    stride: usize,
    bpp: usize,
) -> Result<Vec<u8>, ImageDecodeError> {
    let mut out = vec![0u8; height * stride];
    for y in 0..height {
        let src_row = y * (stride + 1);
        let filter = inflated[src_row];
        let src = &inflated[src_row + 1..src_row + 1 + stride];
        let dst_off = y * stride;
        for x in 0..stride {
            let a = if x >= bpp { out[dst_off + x - bpp] } else { 0 };
            let b = if y > 0 { out[dst_off - stride + x] } else { 0 };
            let c = if x >= bpp && y > 0 {
                out[dst_off - stride + x - bpp]
            } else {
                0
            };
            let recon = match filter {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => src[x].wrapping_add((((a as u16) + (b as u16)) / 2) as u8),
                4 => src[x].wrapping_add(paeth_predictor(a, b, c)),
                _ => {
                    return Err(ImageDecodeError::InvalidHeader(
                        "invalid APNG scanline filter",
                    ))
                }
            };
            out[dst_off + x] = recon;
        }
    }
    Ok(out)
}

#[inline]
fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let p = (a as i32) + (b as i32) - (c as i32);
    let pa = (p - (a as i32)).abs();
    let pb = (p - (b as i32)).abs();
    let pc = (p - (c as i32)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn expand_to_rgba8(
    raw: &[u8],
    width: u32,
    height: u32,
    ihdr: &PngIhdr,
    palette: &[[u8; 3]],
    trns: &[u8],
    budget: &PixelBudget,
) -> Result<Vec<u8>, ImageDecodeError> {
    let mut rgba = budget.alloc_rgba8(width, height)?;
    let px_count = (width as usize) * (height as usize);
    match (ihdr.color_type, ihdr.bit_depth) {
        (6, 8) => rgba.copy_from_slice(&raw[..px_count * 4]),
        (2, 8) => {
            for (i, rgb) in raw.as_chunks::<3>().0.iter().take(px_count).enumerate() {
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
        (0, 8) => {
            for (i, &v) in raw.iter().take(px_count).enumerate() {
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        (4, 8) => {
            for (i, ga) in raw.as_chunks::<2>().0.iter().take(px_count).enumerate() {
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[ga[0], ga[0], ga[0], ga[1]]);
            }
        }
        (3, 8) => {
            for (i, &idx) in raw.iter().take(px_count).enumerate() {
                let rgb = palette.get(idx as usize).copied().unwrap_or([0, 0, 0]);
                let a = trns.get(idx as usize).copied().unwrap_or(255);
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
            }
        }
        _ => {
            return Err(ImageDecodeError::InvalidHeader(
                "unsupported APNG bit depth/color type",
            ))
        }
    }
    Ok(rgba)
}

fn blit_subframe(canvas: &mut [u8], canvas_w: u32, sub_rgba: &[u8], ctrl: &ApngFrameControl) {
    let cw = canvas_w as usize;
    let sw = ctrl.width as usize;
    let sh = ctrl.height as usize;
    let ox = ctrl.x_offset as usize;
    let oy = ctrl.y_offset as usize;
    for y in 0..sh {
        for x in 0..sw {
            let s = (y * sw + x) * 4;
            let d = ((oy + y) * cw + (ox + x)) * 4;
            let src = [
                sub_rgba[s],
                sub_rgba[s + 1],
                sub_rgba[s + 2],
                sub_rgba[s + 3],
            ];
            match ctrl.blend_op {
                ApngBlendOp::Source => canvas[d..d + 4].copy_from_slice(&src),
                ApngBlendOp::Over => {
                    let dst = [canvas[d], canvas[d + 1], canvas[d + 2], canvas[d + 3]];
                    let blended = porter_duff_over_u8(src, dst);
                    canvas[d..d + 4].copy_from_slice(&blended);
                }
            }
        }
    }
}

fn apply_dispose(
    canvas: &mut [u8],
    canvas_w: u32,
    ctrl: &ApngFrameControl,
    prev_snapshot: Option<Vec<u8>>,
) {
    match ctrl.dispose_op {
        ApngDisposeOp::None => {}
        ApngDisposeOp::Previous => {
            if let Some(prev) = prev_snapshot {
                canvas.copy_from_slice(&prev);
            }
        }
        ApngDisposeOp::Background => {
            let cw = canvas_w as usize;
            let ox = ctrl.x_offset as usize;
            let oy = ctrl.y_offset as usize;
            for y in 0..(ctrl.height as usize) {
                let start = ((oy + y) * cw + ox) * 4;
                let end = start + (ctrl.width as usize) * 4;
                canvas[start..end].fill(0);
            }
        }
    }
}

#[inline]
fn porter_duff_over_u8(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let sa = (src[3] as f32) / 255.0;
    let da = (dst[3] as f32) / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        return [0, 0, 0, 0];
    }
    let blend = |sc: u8, dc: u8| -> u8 {
        let num = (sc as f32) * sa + (dc as f32) * da * (1.0 - sa);
        (num / out_a).round().clamp(0.0, 255.0) as u8
    };
    [
        blend(src[0], dst[0]),
        blend(src[1], dst[1]),
        blend(src[2], dst[2]),
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Frame specification for encoding an APNG file via `encode_apng_rgba8`.
#[derive(Debug, Clone)]
pub struct ApngEncodeFrame {
    pub image: DecodedImage,
    pub x_offset: u32,
    pub y_offset: u32,
    pub delay_num: u16,
    pub delay_den: u16,
    pub dispose_op: ApngDisposeOp,
    pub blend_op: ApngBlendOp,
}

/// Encodes one or more RGBA8 subframes into a valid APNG byte stream.
pub fn encode_apng_rgba8(
    canvas_w: u32,
    canvas_h: u32,
    num_plays: u32,
    frames: &[ApngEncodeFrame],
) -> Result<Vec<u8>, ImageDecodeError> {
    if frames.is_empty() || frames.len() > (MAX_APNG_FRAMES as usize) {
        return Err(ImageDecodeError::InvalidHeader("invalid APNG frame count"));
    }
    let mut out = Vec::from(&PNG_SIG[..]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&canvas_w.to_be_bytes());
    ihdr.extend_from_slice(&canvas_h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_png_chunk(&mut out, b"IHDR", &ihdr);

    let mut actl = Vec::with_capacity(8);
    actl.extend_from_slice(&(frames.len() as u32).to_be_bytes());
    actl.extend_from_slice(&num_plays.to_be_bytes());
    write_png_chunk(&mut out, b"acTL", &actl);

    let mut seq = 0u32;
    for (idx, frame) in frames.iter().enumerate() {
        let fctl = encode_fctl_payload(seq, frame);
        seq += 1;
        write_png_chunk(&mut out, b"fcTL", &fctl);
        let z = compress_rgba8_scanlines(&frame.image)?;
        if idx == 0 {
            write_png_chunk(&mut out, b"IDAT", &z);
        } else {
            let mut fdat = Vec::with_capacity(4 + z.len());
            fdat.extend_from_slice(&seq.to_be_bytes());
            seq += 1;
            fdat.extend_from_slice(&z);
            write_png_chunk(&mut out, b"fdAT", &fdat);
        }
    }
    write_png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn encode_fctl_payload(seq: u32, f: &ApngEncodeFrame) -> Vec<u8> {
    let mut p = Vec::with_capacity(26);
    p.extend_from_slice(&seq.to_be_bytes());
    p.extend_from_slice(&f.image.width.to_be_bytes());
    p.extend_from_slice(&f.image.height.to_be_bytes());
    p.extend_from_slice(&f.x_offset.to_be_bytes());
    p.extend_from_slice(&f.y_offset.to_be_bytes());
    p.extend_from_slice(&f.delay_num.to_be_bytes());
    p.extend_from_slice(&f.delay_den.to_be_bytes());
    p.push(match f.dispose_op {
        ApngDisposeOp::None => 0,
        ApngDisposeOp::Background => 1,
        ApngDisposeOp::Previous => 2,
    });
    p.push(match f.blend_op {
        ApngBlendOp::Source => 0,
        ApngBlendOp::Over => 1,
    });
    p
}

fn compress_rgba8_scanlines(img: &DecodedImage) -> Result<Vec<u8>, ImageDecodeError> {
    let row_bytes = (img.width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * (img.height as usize));
    for y in 0..(img.height as usize) {
        raw.push(0u8);
        raw.extend_from_slice(&img.rgba[y * row_bytes..(y + 1) * row_bytes]);
    }
    zlib_ffi::deflate_zlib(&raw, 6).map_err(|e| ImageDecodeError::DecompressionError(e.to_string()))
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32_ieee(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}
