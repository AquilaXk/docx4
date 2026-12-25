// SPDX-License-Identifier: MIT OR Apache-2.0
//! Apple QuickDraw `PICT` v1 / v2 / Extended v2 vector and `PackBitsRect` PixMap interpreter.

use crate::{
    ArcMode, BrushSpec, ColorRgba, FillRule, LineCapStyle, LineDashStyle, LineJoinStyle,
    MetafileCommand, MetafileError, MetafileFontSpec, MetafileFormat, MetafileLimits,
    MetafilePicture, PenSpec, PointF, RectF,
};
use docx4_image::tiff::unpack_packbits;
use docx4_image::DecodedImage;

fn r_u16_be(b: &[u8], off: usize) -> Result<u16, MetafileError> {
    if off + 2 <= b.len() {
        Ok(u16::from_be_bytes([b[off], b[off + 1]]))
    } else {
        Err(MetafileError::TruncatedRecord)
    }
}

fn r_i16_be(b: &[u8], off: usize) -> Result<i16, MetafileError> {
    r_u16_be(b, off).map(|v| v as i16)
}

pub(crate) fn parse_pict(
    bytes: &[u8],
    limits: &MetafileLimits,
) -> Result<MetafilePicture, MetafileError> {
    let mut base = 0usize;
    let mut format = MetafileFormat::MacPictV2;
    for cand in [0usize, 512usize] {
        if bytes.len() >= cand + 14 {
            if r_u16_be(bytes, cand + 10)? == 0x0011 && r_u16_be(bytes, cand + 12)? == 0x02FF {
                base = cand;
                format = MetafileFormat::MacPictV2;
                break;
            }
            if bytes[cand + 10] == 0x11 && bytes[cand + 11] == 0x01 {
                base = cand;
                format = MetafileFormat::MacPictV1;
                break;
            }
        }
    }

    if bytes.len() < base + 12 {
        return Err(MetafileError::TruncatedRecord);
    }

    let f_top = r_i16_be(bytes, base + 2)? as f32;
    let f_left = r_i16_be(bytes, base + 4)? as f32;
    let f_bottom = r_i16_be(bytes, base + 6)? as f32;
    let f_right = r_i16_be(bytes, base + 8)? as f32;
    let scale = 20.0f32;
    let bounds_twip = RectF {
        left: 0.0,
        top: 0.0,
        right: ((f_right - f_left).abs().max(1.0)) * scale,
        bottom: ((f_bottom - f_top).abs().max(1.0)) * scale,
    };

    let map_pt = |x: f32, y: f32| PointF {
        x: (x - f_left) * scale,
        y: (y - f_top) * scale,
    };
    let map_rc = |t: f32, l: f32, b: f32, r: f32| {
        RectF {
            left: (l - f_left) * scale,
            top: (t - f_top) * scale,
            right: (r - f_left) * scale,
            bottom: (b - f_top) * scale,
        }
        .normalized()
    };

    let is_v2 = format == MetafileFormat::MacPictV2;
    let mut pos = if is_v2 { base + 14 } else { base + 12 };
    let mut fg = ColorRgba::BLACK;
    let mut bg = ColorRgba::WHITE;
    let mut pen_w = 20.0f32;
    let mut cur_pt = (0.0f32, 0.0f32);
    let mut last_rect = bounds_twip;
    let mut oval_rx = 80.0f32;
    let mut oval_ry = 80.0f32;
    let mut font = MetafileFontSpec::default();
    let mut commands = Vec::new();
    let mut record_count = 0usize;

    while pos < bytes.len() {
        if is_v2 && (pos & 1) != 0 {
            pos += 1;
            if pos >= bytes.len() {
                break;
            }
        }
        record_count += 1;
        if record_count > limits.max_records {
            return Err(MetafileError::RecordLimitExceeded {
                count: record_count,
                max: limits.max_records,
            });
        }
        let op = if is_v2 {
            if pos + 2 > bytes.len() {
                break;
            }
            let v = r_u16_be(bytes, pos)?;
            pos += 2;
            v
        } else {
            let v = bytes[pos] as u16;
            pos += 1;
            v
        };

        let make_pen = |c: ColorRgba, w: f32| PenSpec {
            style: LineDashStyle::Solid,
            width_twip: w.max(10.0),
            color: c,
            cap: LineCapStyle::Square,
            join: LineJoinStyle::Miter,
        };

        match op {
            0x0000 | 0x001E | 0x0038 | 0x0039 => {}
            0x00FF => break,
            0x0C00 => {
                if pos + 24 > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                pos += 24;
            }
            0x0001 => {
                let rgn_size = r_u16_be(bytes, pos)? as usize;
                if rgn_size < 10 || pos + rgn_size > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                let t = r_i16_be(bytes, pos + 2)? as f32;
                let l = r_i16_be(bytes, pos + 4)? as f32;
                let b = r_i16_be(bytes, pos + 6)? as f32;
                let r = r_i16_be(bytes, pos + 8)? as f32;
                pos += rgn_size;
                commands.push(MetafileCommand::IntersectClip(map_rc(t, l, b, r)));
            }
            0x0003 | 0x0005 | 0x0008 | 0x000D => {
                if pos + 2 > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                if op == 0x000D {
                    font.size_twip = (r_u16_be(bytes, pos)? as f32 * 20.0).max(120.0);
                }
                pos += 2;
            }
            0x0004 => {
                if pos >= bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                let face = bytes[pos];
                font.bold = (face & 1) != 0;
                font.italic = (face & 2) != 0;
                font.underline = (face & 4) != 0;
                pos += 1;
            }
            0x0007 => {
                let py = r_i16_be(bytes, pos)? as f32;
                let px = r_i16_be(bytes, pos + 2)? as f32;
                pen_w = ((px + py) * 0.5 * scale).max(10.0);
                pos += 4;
            }
            0x0009 | 0x000A | 0x0002 => {
                if pos + 8 > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                pos += 8;
            }
            0x000B => {
                oval_ry = (r_i16_be(bytes, pos)? as f32).abs() * scale * 0.5;
                oval_rx = (r_i16_be(bytes, pos + 2)? as f32).abs() * scale * 0.5;
                pos += 4;
            }
            0x001A => {
                let r = (r_u16_be(bytes, pos)? >> 8) as u8;
                let g = (r_u16_be(bytes, pos + 2)? >> 8) as u8;
                let b = (r_u16_be(bytes, pos + 4)? >> 8) as u8;
                fg = ColorRgba { r, g, b, a: 255 };
                pos += 6;
            }
            0x001B => {
                let r = (r_u16_be(bytes, pos)? >> 8) as u8;
                let g = (r_u16_be(bytes, pos + 2)? >> 8) as u8;
                let b = (r_u16_be(bytes, pos + 4)? >> 8) as u8;
                bg = ColorRgba { r, g, b, a: 255 };
                pos += 6;
            }
            0x0020 => {
                let y0 = r_i16_be(bytes, pos)? as f32;
                let x0 = r_i16_be(bytes, pos + 2)? as f32;
                let y1 = r_i16_be(bytes, pos + 4)? as f32;
                let x1 = r_i16_be(bytes, pos + 6)? as f32;
                pos += 8;
                cur_pt = (x1, y1);
                commands.push(MetafileCommand::DrawPolygon {
                    points: vec![map_pt(x0, y0), map_pt(x1, y1)],
                    closed: false,
                    pen: Some(make_pen(fg, pen_w)),
                    brush: None,
                    fill_rule: FillRule::EvenOdd,
                });
            }
            0x0021 => {
                let y1 = r_i16_be(bytes, pos)? as f32;
                let x1 = r_i16_be(bytes, pos + 2)? as f32;
                pos += 4;
                let p0 = map_pt(cur_pt.0, cur_pt.1);
                cur_pt = (x1, y1);
                commands.push(MetafileCommand::DrawPolygon {
                    points: vec![p0, map_pt(x1, y1)],
                    closed: false,
                    pen: Some(make_pen(fg, pen_w)),
                    brush: None,
                    fill_rule: FillRule::EvenOdd,
                });
            }
            0x0022 => {
                let y0 = r_i16_be(bytes, pos)? as f32;
                let x0 = r_i16_be(bytes, pos + 2)? as f32;
                if pos + 6 > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                let dx = (bytes[pos + 4] as i8) as f32;
                let dy = (bytes[pos + 5] as i8) as f32;
                pos += 6;
                cur_pt = (x0 + dx, y0 + dy);
                commands.push(MetafileCommand::DrawPolygon {
                    points: vec![map_pt(x0, y0), map_pt(cur_pt.0, cur_pt.1)],
                    closed: false,
                    pen: Some(make_pen(fg, pen_w)),
                    brush: None,
                    fill_rule: FillRule::EvenOdd,
                });
            }
            0x0023 => {
                if pos + 2 > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                let dx = (bytes[pos] as i8) as f32;
                let dy = (bytes[pos + 1] as i8) as f32;
                pos += 2;
                let p0 = map_pt(cur_pt.0, cur_pt.1);
                cur_pt = (cur_pt.0 + dx, cur_pt.1 + dy);
                commands.push(MetafileCommand::DrawPolygon {
                    points: vec![p0, map_pt(cur_pt.0, cur_pt.1)],
                    closed: false,
                    pen: Some(make_pen(fg, pen_w)),
                    brush: None,
                    fill_rule: FillRule::EvenOdd,
                });
            }
            0x0028 => {
                let ty = r_i16_be(bytes, pos)? as f32;
                let tx = r_i16_be(bytes, pos + 2)? as f32;
                if pos + 5 > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                let slen = bytes[pos + 4] as usize;
                pos += 5;
                if pos + slen > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                let text = String::from_utf8_lossy(&bytes[pos..pos + slen]).to_string();
                pos += slen;
                cur_pt = (tx, ty);
                commands.push(MetafileCommand::DrawText {
                    origin: map_pt(tx, ty),
                    text,
                    font: font.clone(),
                    color: fg,
                    bg: None,
                });
            }
            0x002C => {
                let blk_len = r_u16_be(bytes, pos)? as usize;
                if pos + 2 + blk_len > bytes.len() || blk_len < 3 {
                    return Err(MetafileError::TruncatedRecord);
                }
                let nlen = bytes[pos + 4] as usize;
                if 3 + nlen <= blk_len {
                    font.family =
                        String::from_utf8_lossy(&bytes[pos + 5..pos + 5 + nlen]).to_string();
                }
                pos += 2 + blk_len;
            }
            0x0030..=0x0034 => {
                let t = r_i16_be(bytes, pos)? as f32;
                let l = r_i16_be(bytes, pos + 2)? as f32;
                let b = r_i16_be(bytes, pos + 4)? as f32;
                let r = r_i16_be(bytes, pos + 6)? as f32;
                pos += 8;
                last_rect = map_rc(t, l, b, r);
                let pen = if op == 0x0030 {
                    Some(make_pen(fg, pen_w))
                } else {
                    None
                };
                let brush = match op {
                    0x0031 | 0x0034 => Some(BrushSpec::Solid(fg)),
                    0x0032 => Some(BrushSpec::Solid(bg)),
                    _ => None,
                };
                commands.push(MetafileCommand::DrawRect {
                    rect: last_rect,
                    corner_rx: 0.0,
                    corner_ry: 0.0,
                    pen,
                    brush,
                });
            }
            0x0038..=0x003C => {
                let pen = if op == 0x0038 {
                    Some(make_pen(fg, pen_w))
                } else {
                    None
                };
                let brush = if op == 0x0039 || op == 0x003C {
                    Some(BrushSpec::Solid(fg))
                } else {
                    None
                };
                commands.push(MetafileCommand::DrawRect {
                    rect: last_rect,
                    corner_rx: 0.0,
                    corner_ry: 0.0,
                    pen,
                    brush,
                });
            }
            0x0040..=0x0044 => {
                let t = r_i16_be(bytes, pos)? as f32;
                let l = r_i16_be(bytes, pos + 2)? as f32;
                let b = r_i16_be(bytes, pos + 4)? as f32;
                let r = r_i16_be(bytes, pos + 6)? as f32;
                pos += 8;
                let rect = map_rc(t, l, b, r);
                let pen = if op == 0x0040 {
                    Some(make_pen(fg, pen_w))
                } else {
                    None
                };
                let brush = if op == 0x0041 || op == 0x0044 {
                    Some(BrushSpec::Solid(fg))
                } else {
                    None
                };
                commands.push(MetafileCommand::DrawRect {
                    rect,
                    corner_rx: oval_rx,
                    corner_ry: oval_ry,
                    pen,
                    brush,
                });
            }
            0x0050..=0x0054 => {
                let t = r_i16_be(bytes, pos)? as f32;
                let l = r_i16_be(bytes, pos + 2)? as f32;
                let b = r_i16_be(bytes, pos + 4)? as f32;
                let r = r_i16_be(bytes, pos + 6)? as f32;
                pos += 8;
                let rect = map_rc(t, l, b, r);
                let pen = if op == 0x0050 {
                    Some(make_pen(fg, pen_w))
                } else {
                    None
                };
                let brush = if op == 0x0051 || op == 0x0054 {
                    Some(BrushSpec::Solid(fg))
                } else {
                    None
                };
                commands.push(MetafileCommand::DrawEllipse { rect, pen, brush });
            }
            0x0060..=0x0064 => {
                let t = r_i16_be(bytes, pos)? as f32;
                let l = r_i16_be(bytes, pos + 2)? as f32;
                let b = r_i16_be(bytes, pos + 4)? as f32;
                let r = r_i16_be(bytes, pos + 6)? as f32;
                let start = r_i16_be(bytes, pos + 8)? as f32;
                let sweep = r_i16_be(bytes, pos + 10)? as f32;
                pos += 12;
                let rect = map_rc(t, l, b, r);
                let is_open = op == 0x0060;
                commands.push(MetafileCommand::DrawArcPieChord {
                    rect,
                    start_deg: start - 90.0,
                    sweep_deg: sweep,
                    mode: if is_open {
                        ArcMode::OpenArc
                    } else {
                        ArcMode::Pie
                    },
                    pen: if is_open {
                        Some(make_pen(fg, pen_w))
                    } else {
                        None
                    },
                    brush: if !is_open {
                        Some(BrushSpec::Solid(fg))
                    } else {
                        None
                    },
                });
            }
            0x0070..=0x0074 => {
                let poly_size = r_u16_be(bytes, pos)? as usize;
                if poly_size < 10 || pos + poly_size > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                let cnt = (poly_size - 10) / 4;
                if cnt > limits.max_points_per_record {
                    return Err(MetafileError::PointLimitExceeded {
                        count: cnt,
                        max: limits.max_points_per_record,
                    });
                }
                let mut pts = Vec::with_capacity(cnt);
                for i in 0..cnt {
                    let py = r_i16_be(bytes, pos + 10 + i * 4)? as f32;
                    let px = r_i16_be(bytes, pos + 12 + i * 4)? as f32;
                    pts.push(map_pt(px, py));
                }
                pos += poly_size;
                let pen = if op == 0x0070 {
                    Some(make_pen(fg, pen_w))
                } else {
                    None
                };
                let brush = if op == 0x0071 || op == 0x0074 {
                    Some(BrushSpec::Solid(fg))
                } else {
                    None
                };
                commands.push(MetafileCommand::DrawPolygon {
                    points: pts,
                    closed: true,
                    pen,
                    brush,
                    fill_rule: FillRule::EvenOdd,
                });
            }
            0x0098 => {
                let row_bytes_raw = r_u16_be(bytes, pos)?;
                let is_pixmap = (row_bytes_raw & 0x8000) != 0;
                let row_bytes = (row_bytes_raw & 0x3FFF) as usize;
                let bt = r_i16_be(bytes, pos + 2)? as i32;
                let bl = r_i16_be(bytes, pos + 4)? as i32;
                let bb = r_i16_be(bytes, pos + 6)? as i32;
                let br = r_i16_be(bytes, pos + 8)? as i32;
                let bw = (br - bl).max(1) as u32;
                let bh = (bb - bt).max(1) as u32;
                let mut palette = vec![[255u8, 255, 255, 255], [0, 0, 0, 255]];

                if is_pixmap {
                    pos += 46;
                    let ct_flags_end = pos + 6;
                    if ct_flags_end + 2 > bytes.len() {
                        return Err(MetafileError::TruncatedRecord);
                    }
                    let ct_count = (r_u16_be(bytes, pos + 6)? as usize) + 1;
                    pos += 8;
                    palette.clear();
                    for _ in 0..ct_count {
                        if pos + 8 > bytes.len() {
                            return Err(MetafileError::TruncatedRecord);
                        }
                        let r = (r_u16_be(bytes, pos + 2)? >> 8) as u8;
                        let g = (r_u16_be(bytes, pos + 4)? >> 8) as u8;
                        let b = (r_u16_be(bytes, pos + 6)? >> 8) as u8;
                        palette.push([r, g, b, 255]);
                        pos += 8;
                    }
                } else {
                    pos += 10;
                }

                if pos + 18 > bytes.len() {
                    return Err(MetafileError::TruncatedRecord);
                }
                let dt = r_i16_be(bytes, pos + 8)? as f32;
                let dl = r_i16_be(bytes, pos + 10)? as f32;
                let db = r_i16_be(bytes, pos + 12)? as f32;
                let dr = r_i16_be(bytes, pos + 14)? as f32;
                pos += 18;

                let mut rgba = limits.pixel_budget.alloc_rgba8(bw, bh)?;
                for y in 0..(bh as usize) {
                    let packed_len = if row_bytes > 250 {
                        let v = r_u16_be(bytes, pos)? as usize;
                        pos += 2;
                        v
                    } else {
                        if pos >= bytes.len() {
                            return Err(MetafileError::TruncatedRecord);
                        }
                        let v = bytes[pos] as usize;
                        pos += 1;
                        v
                    };
                    if pos + packed_len > bytes.len() {
                        return Err(MetafileError::TruncatedRecord);
                    }
                    let unpacked = if row_bytes < 8 {
                        bytes[pos..pos + packed_len].to_vec()
                    } else {
                        unpack_packbits(&bytes[pos..pos + packed_len], row_bytes)?
                    };
                    pos += packed_len;
                    for x in 0..(bw as usize) {
                        let idx = if is_pixmap {
                            unpacked.get(x).copied().unwrap_or(0) as usize
                        } else {
                            let b = unpacked.get(x / 8).copied().unwrap_or(0);
                            ((b >> (7 - (x % 8))) & 1) as usize
                        };
                        let c = palette.get(idx).copied().unwrap_or([0, 0, 0, 255]);
                        let d = (y * (bw as usize) + x) * 4;
                        rgba[d..d + 4].copy_from_slice(&c);
                    }
                }
                commands.push(MetafileCommand::DrawBitmap {
                    dest: map_rc(dt, dl, db, dr),
                    image: DecodedImage {
                        width: bw,
                        height: bh,
                        rgba,
                    },
                });
            }
            0x00A0 => pos += 2,
            0x00A1 => {
                let clen = r_u16_be(bytes, pos + 2)? as usize;
                pos += 4 + clen;
            }
            _ => break,
        }
        if commands.len() > limits.max_commands {
            return Err(MetafileError::CommandLimitExceeded {
                count: commands.len(),
                max: limits.max_commands,
            });
        }
    }

    Ok(MetafilePicture {
        format,
        bounds_twip,
        commands,
        record_count,
    })
}
