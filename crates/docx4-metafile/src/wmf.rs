// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-WMF]` 16-bit record interpreter (Aldus placeable & standard WMF) and WMF binary writer.

use crate::gdi_state::{decode_gdi_brush, decode_gdi_pen_style, GdiObject, GdiPlaybackContext};
use crate::{
    ArcMode, BrushSpec, ColorRgba, FillRule, LineDashStyle, MetafileCommand, MetafileError,
    MetafileFontSpec, MetafileFormat, MetafileLimits, MetafilePicture, PenSpec, RectF,
};
use docx4_image::bmp::decode_dib_headerless;

fn r_u16(b: &[u8], off: usize) -> Result<u16, MetafileError> {
    if off + 2 <= b.len() {
        Ok(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        Err(MetafileError::TruncatedRecord)
    }
}

fn r_i16(b: &[u8], off: usize) -> Result<i16, MetafileError> {
    r_u16(b, off).map(|v| v as i16)
}

fn r_u32(b: &[u8], off: usize) -> Result<u32, MetafileError> {
    if off + 4 <= b.len() {
        Ok(u32::from_le_bytes([
            b[off],
            b[off + 1],
            b[off + 2],
            b[off + 3],
        ]))
    } else {
        Err(MetafileError::TruncatedRecord)
    }
}

pub fn parse_wmf(bytes: &[u8], limits: &MetafileLimits) -> Result<MetafilePicture, MetafileError> {
    let (format, mut pos, bounds_twip, init_win_org, init_win_ext) =
        if bytes.len() >= 22 && bytes[0..4] == [0xD7, 0xCD, 0xC6, 0x9A] {
            let left = r_i16(bytes, 6)? as f32;
            let top = r_i16(bytes, 8)? as f32;
            let right = r_i16(bytes, 10)? as f32;
            let bottom = r_i16(bytes, 12)? as f32;
            let inch = (r_u16(bytes, 14)? as f32).max(1.0);
            let scale = 1440.0 / inch;
            let b = RectF {
                left: 0.0,
                top: 0.0,
                right: ((right - left).abs().max(1.0)) * scale,
                bottom: ((bottom - top).abs().max(1.0)) * scale,
            };
            (
                MetafileFormat::AldusPlaceableWmf,
                22usize,
                b,
                (left, top),
                ((right - left).max(1.0), (bottom - top).max(1.0)),
            )
        } else {
            let b = RectF {
                left: 0.0,
                top: 0.0,
                right: 4320.0,
                bottom: 2880.0,
            };
            (
                MetafileFormat::StandardWmf,
                0usize,
                b,
                (0.0, 0.0),
                (4320.0, 2880.0),
            )
        };

    if pos + 18 > bytes.len() {
        return Err(MetafileError::TruncatedRecord);
    }
    let mt = r_u16(bytes, pos)?;
    let hdr_words = r_u16(bytes, pos + 2)? as usize;
    if (mt != 1 && mt != 2) || hdr_words < 9 {
        return Err(MetafileError::MalformedHeader("invalid WMF META_HEADER"));
    }
    pos += hdr_words * 2;

    let mut dc = GdiPlaybackContext::new(bounds_twip, *limits);
    dc.state.win_org = init_win_org;
    dc.state.win_ext = init_win_ext;
    dc.state.vp_org = (0.0, 0.0);
    dc.state.vp_ext = (bounds_twip.width(), bounds_twip.height());

    let mut record_count = 0usize;
    while pos + 6 <= bytes.len() {
        record_count += 1;
        if record_count > limits.max_records {
            return Err(MetafileError::RecordLimitExceeded {
                count: record_count,
                max: limits.max_records,
            });
        }
        let size_words = r_u32(bytes, pos)? as usize;
        let func = r_u16(bytes, pos + 4)?;
        if func == 0x0000 {
            break;
        }
        if size_words < 3 {
            return Err(MetafileError::MalformedHeader("WMF record size_words < 3"));
        }
        let rec_bytes = size_words.saturating_mul(2);
        if pos + rec_bytes > bytes.len() {
            return Err(MetafileError::TruncatedRecord);
        }
        let params = &bytes[pos + 6..pos + rec_bytes];
        pos += rec_bytes;

        match func {
            0x001E => dc.save_dc()?,
            0x0127 => {
                let rel = if params.len() >= 2 {
                    r_i16(params, 0)? as i32
                } else {
                    -1
                };
                dc.restore_dc(rel)?;
            }
            0x0103 => {
                if params.len() >= 2 {
                    dc.state.map_mode = r_u16(params, 0)? as u32;
                }
            }
            0x020B => {
                if params.len() >= 4 {
                    let y = r_i16(params, 0)? as f32;
                    let x = r_i16(params, 2)? as f32;
                    dc.state.win_org = (x, y);
                }
            }
            0x020C => {
                if params.len() >= 4 {
                    let y = r_i16(params, 0)? as f32;
                    let x = r_i16(params, 2)? as f32;
                    dc.state.win_ext = (
                        if x == 0.0 { 1.0 } else { x },
                        if y == 0.0 { 1.0 } else { y },
                    );
                }
            }
            0x020D => {
                if params.len() >= 4 {
                    let y = r_i16(params, 0)? as f32;
                    let x = r_i16(params, 2)? as f32;
                    dc.state.vp_org = (x, y);
                }
            }
            0x020E => {
                if params.len() >= 4 {
                    let y = r_i16(params, 0)? as f32;
                    let x = r_i16(params, 2)? as f32;
                    dc.state.vp_ext = (
                        if x == 0.0 { 1.0 } else { x },
                        if y == 0.0 { 1.0 } else { y },
                    );
                }
            }
            0x0102 => {
                if params.len() >= 2 {
                    dc.state.bk_opaque = r_u16(params, 0)? == 2;
                }
            }
            0x0201 => {
                if params.len() >= 4 {
                    dc.state.bk_color = ColorRgba::from_colorref(r_u32(params, 0)?);
                }
            }
            0x0209 => {
                if params.len() >= 4 {
                    dc.state.text_color = ColorRgba::from_colorref(r_u32(params, 0)?);
                }
            }
            0x0106 => {
                if params.len() >= 2 {
                    dc.state.poly_fill_rule = if r_u16(params, 0)? == 2 {
                        FillRule::NonZeroWinding
                    } else {
                        FillRule::EvenOdd
                    };
                }
            }
            0x012D => {
                if params.len() >= 2 {
                    dc.select_object(r_u16(params, 0)? as u32);
                }
            }
            0x01F0 => {
                if params.len() >= 2 {
                    dc.delete_object(r_u16(params, 0)? as u32);
                }
            }
            0x02FA => {
                if params.len() >= 10 {
                    let st = r_u16(params, 0)? as u32;
                    let wx = (r_i16(params, 2)? as f32).abs().max(1.0);
                    let clr = r_u32(params, 6)?;
                    let (style, cap, join) = decode_gdi_pen_style(st);
                    dc.store_object_first_free(GdiObject::Pen(PenSpec {
                        style,
                        width_twip: wx,
                        color: ColorRgba::from_colorref(clr),
                        cap,
                        join,
                    }));
                }
            }
            0x02FC => {
                if params.len() >= 8 {
                    let st = r_u16(params, 0)? as u32;
                    let clr = r_u32(params, 2)?;
                    let hatch = r_u16(params, 6)? as u32;
                    let bk = if dc.state.bk_opaque {
                        Some(dc.state.bk_color)
                    } else {
                        None
                    };
                    dc.store_object_first_free(GdiObject::Brush(decode_gdi_brush(
                        st, clr, hatch, bk,
                    )));
                }
            }
            0x02FB => {
                if params.len() >= 18 {
                    let h = (r_i16(params, 0)? as f32).abs().max(12.0);
                    let esc = r_i16(params, 4)? as i32;
                    let weight = r_i16(params, 8)?;
                    let italic = params[10] != 0;
                    let underline = params[11] != 0;
                    let strikeout = params[12] != 0;
                    let name_bytes = &params[18..];
                    let end = name_bytes
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(name_bytes.len());
                    let family = String::from_utf8_lossy(&name_bytes[..end])
                        .trim()
                        .to_string();
                    dc.store_object_first_free(GdiObject::Font(MetafileFontSpec {
                        family: if family.is_empty() {
                            "Arial".to_string()
                        } else {
                            family
                        },
                        size_twip: dc.map_scalar(h),
                        bold: weight >= 600,
                        italic,
                        underline,
                        strikeout,
                        escapement_tenths_deg: esc,
                    }));
                }
            }
            0x00F7 => {
                dc.store_object_first_free(GdiObject::Palette);
            }
            0x0214 => {
                if params.len() >= 4 {
                    let y = r_i16(params, 0)? as f32;
                    let x = r_i16(params, 2)? as f32;
                    dc.state.cur_pos = (x, y);
                }
            }
            0x0213 => {
                if params.len() >= 4 {
                    let y = r_i16(params, 0)? as f32;
                    let x = r_i16(params, 2)? as f32;
                    let p0 = dc.map_point(dc.state.cur_pos.0, dc.state.cur_pos.1);
                    let p1 = dc.map_point(x, y);
                    dc.state.cur_pos = (x, y);
                    let pen = dc.active_pen();
                    dc.push_cmd(MetafileCommand::DrawPolygon {
                        points: vec![p0, p1],
                        closed: false,
                        pen,
                        brush: None,
                        fill_rule: dc.state.poly_fill_rule,
                    })?;
                }
            }
            0x0324 | 0x0325 => {
                if params.len() >= 2 {
                    let cnt = r_u16(params, 0)? as usize;
                    if cnt > limits.max_points_per_record {
                        return Err(MetafileError::PointLimitExceeded {
                            count: cnt,
                            max: limits.max_points_per_record,
                        });
                    }
                    if params.len() < 2 + cnt * 4 {
                        return Err(MetafileError::TruncatedRecord);
                    }
                    let mut pts = Vec::with_capacity(cnt);
                    for i in 0..cnt {
                        let px = r_i16(params, 2 + i * 4)? as f32;
                        let py = r_i16(params, 4 + i * 4)? as f32;
                        pts.push(dc.map_point(px, py));
                    }
                    let is_poly = func == 0x0324;
                    let pen = dc.active_pen();
                    let brush = if is_poly { dc.active_brush() } else { None };
                    dc.push_cmd(MetafileCommand::DrawPolygon {
                        points: pts,
                        closed: is_poly,
                        pen,
                        brush,
                        fill_rule: dc.state.poly_fill_rule,
                    })?;
                }
            }
            0x0538 => {
                if params.len() >= 2 {
                    let n_polys = r_u16(params, 0)? as usize;
                    if params.len() < 2 + n_polys * 2 {
                        return Err(MetafileError::TruncatedRecord);
                    }
                    let mut counts = Vec::with_capacity(n_polys);
                    let mut total_pts = 0usize;
                    for i in 0..n_polys {
                        let c = r_u16(params, 2 + i * 2)? as usize;
                        total_pts = total_pts.saturating_add(c);
                        counts.push(c);
                    }
                    if total_pts > limits.max_points_per_record {
                        return Err(MetafileError::PointLimitExceeded {
                            count: total_pts,
                            max: limits.max_points_per_record,
                        });
                    }
                    let mut pt_off = 2 + n_polys * 2;
                    if params.len() < pt_off + total_pts * 4 {
                        return Err(MetafileError::TruncatedRecord);
                    }
                    let mut rings = Vec::with_capacity(n_polys);
                    for c in counts {
                        let mut ring = Vec::with_capacity(c);
                        for _ in 0..c {
                            let px = r_i16(params, pt_off)? as f32;
                            let py = r_i16(params, pt_off + 2)? as f32;
                            pt_off += 4;
                            ring.push(dc.map_point(px, py));
                        }
                        rings.push(ring);
                    }
                    let pen = dc.active_pen();
                    let brush = dc.active_brush();
                    dc.push_cmd(MetafileCommand::DrawPolyPolygon {
                        rings,
                        pen,
                        brush,
                        fill_rule: dc.state.poly_fill_rule,
                    })?;
                }
            }
            0x041B => {
                if params.len() >= 8 {
                    let b = r_i16(params, 0)? as f32;
                    let r = r_i16(params, 2)? as f32;
                    let t = r_i16(params, 4)? as f32;
                    let l = r_i16(params, 6)? as f32;
                    let rect = dc.map_rect(l, t, r, b);
                    let pen = dc.active_pen();
                    let brush = dc.active_brush();
                    dc.push_cmd(MetafileCommand::DrawRect {
                        rect,
                        corner_rx: 0.0,
                        corner_ry: 0.0,
                        pen,
                        brush,
                    })?;
                }
            }
            0x061C => {
                if params.len() >= 12 {
                    let eh = dc.map_scalar(r_i16(params, 0)? as f32) * 0.5;
                    let ew = dc.map_scalar(r_i16(params, 2)? as f32) * 0.5;
                    let b = r_i16(params, 4)? as f32;
                    let r = r_i16(params, 6)? as f32;
                    let t = r_i16(params, 8)? as f32;
                    let l = r_i16(params, 10)? as f32;
                    let rect = dc.map_rect(l, t, r, b);
                    let pen = dc.active_pen();
                    let brush = dc.active_brush();
                    dc.push_cmd(MetafileCommand::DrawRect {
                        rect,
                        corner_rx: ew,
                        corner_ry: eh,
                        pen,
                        brush,
                    })?;
                }
            }
            0x0418 => {
                if params.len() >= 8 {
                    let b = r_i16(params, 0)? as f32;
                    let r = r_i16(params, 2)? as f32;
                    let t = r_i16(params, 4)? as f32;
                    let l = r_i16(params, 6)? as f32;
                    let rect = dc.map_rect(l, t, r, b);
                    let pen = dc.active_pen();
                    let brush = dc.active_brush();
                    dc.push_cmd(MetafileCommand::DrawEllipse { rect, pen, brush })?;
                }
            }
            0x0817 | 0x081A | 0x0830 => {
                if params.len() >= 16 {
                    let ey = r_i16(params, 0)? as f32;
                    let ex = r_i16(params, 2)? as f32;
                    let sy = r_i16(params, 4)? as f32;
                    let sx = r_i16(params, 6)? as f32;
                    let b = r_i16(params, 8)? as f32;
                    let r = r_i16(params, 10)? as f32;
                    let t = r_i16(params, 12)? as f32;
                    let l = r_i16(params, 14)? as f32;
                    let cx = (l + r) * 0.5;
                    let cy = (t + b) * 0.5;
                    let start_deg = (sy - cy).atan2(sx - cx).to_degrees();
                    let end_deg = (ey - cy).atan2(ex - cx).to_degrees();
                    let mut sweep = end_deg - start_deg;
                    if sweep <= 0.0 {
                        sweep += 360.0;
                    }
                    let mode = match func {
                        0x0817 => ArcMode::OpenArc,
                        0x081A => ArcMode::Pie,
                        _ => ArcMode::Chord,
                    };
                    let rect = dc.map_rect(l, t, r, b);
                    let pen = dc.active_pen();
                    let brush = if mode == ArcMode::OpenArc {
                        None
                    } else {
                        dc.active_brush()
                    };
                    dc.push_cmd(MetafileCommand::DrawArcPieChord {
                        rect,
                        start_deg,
                        sweep_deg: sweep,
                        mode,
                        pen,
                        brush,
                    })?;
                }
            }
            0x0416 => {
                if params.len() >= 8 {
                    let b = r_i16(params, 0)? as f32;
                    let r = r_i16(params, 2)? as f32;
                    let t = r_i16(params, 4)? as f32;
                    let l = r_i16(params, 6)? as f32;
                    let rect = dc.map_rect(l, t, r, b);
                    dc.push_cmd(MetafileCommand::IntersectClip(rect))?;
                }
            }
            0x0521 => {
                if params.len() >= 6 {
                    let len = r_u16(params, 0)? as usize;
                    if params.len() >= 2 + len + 4 {
                        let text = String::from_utf8_lossy(&params[2..2 + len]).to_string();
                        let pad = len + (len & 1);
                        if params.len() >= 2 + pad + 4 {
                            let y = r_i16(params, 2 + pad)? as f32;
                            let x = r_i16(params, 4 + pad)? as f32;
                            let origin = dc.map_point(x, y);
                            let bg = if dc.state.bk_opaque {
                                Some(dc.state.bk_color)
                            } else {
                                None
                            };
                            dc.push_cmd(MetafileCommand::DrawText {
                                origin,
                                text,
                                font: dc.state.font.clone(),
                                color: dc.state.text_color,
                                bg,
                            })?;
                        }
                    }
                }
            }
            0x0A32 => {
                if params.len() >= 8 {
                    let y = r_i16(params, 0)? as f32;
                    let x = r_i16(params, 2)? as f32;
                    let len = r_u16(params, 4)? as usize;
                    let opts = r_u16(params, 6)?;
                    let str_off = if (opts & 0x0006) != 0 {
                        16usize
                    } else {
                        8usize
                    };
                    if params.len() >= str_off + len {
                        let text =
                            String::from_utf8_lossy(&params[str_off..str_off + len]).to_string();
                        let origin = dc.map_point(x, y);
                        let bg = if dc.state.bk_opaque {
                            Some(dc.state.bk_color)
                        } else {
                            None
                        };
                        dc.push_cmd(MetafileCommand::DrawText {
                            origin,
                            text,
                            font: dc.state.font.clone(),
                            color: dc.state.text_color,
                            bg,
                        })?;
                    }
                }
            }
            0x0B41 | 0x0F43 => {
                let dib_off = if func == 0x0F43 { 22usize } else { 20usize };
                if params.len() > dib_off + 12 {
                    let (dh, dw, dy, dx) = if func == 0x0F43 {
                        (
                            r_i16(params, 14)? as f32,
                            r_i16(params, 16)? as f32,
                            r_i16(params, 18)? as f32,
                            r_i16(params, 20)? as f32,
                        )
                    } else {
                        (
                            r_i16(params, 12)? as f32,
                            r_i16(params, 14)? as f32,
                            r_i16(params, 16)? as f32,
                            r_i16(params, 18)? as f32,
                        )
                    };
                    if let Ok(image) =
                        decode_dib_headerless(&params[dib_off..], &limits.pixel_budget)
                    {
                        let dest = dc.map_rect(dx, dy, dx + dw, dy + dh);
                        dc.push_cmd(MetafileCommand::DrawBitmap { dest, image })?;
                    }
                }
            }
            _ => {}
        }
    }

    Ok(MetafilePicture {
        format,
        bounds_twip,
        commands: dc.commands,
        record_count,
    })
}

pub fn encode_picture_to_wmf(pic: &MetafilePicture) -> Vec<u8> {
    let w = pic.bounds_twip.width().round().clamp(1.0, 30000.0) as i16;
    let h = pic.bounds_twip.height().round().clamp(1.0, 30000.0) as i16;

    let mut records: Vec<Vec<u8>> = Vec::new();
    let mut max_record_words = 3u32;

    let mut push_rec = |func: u16, payload: &[u8]| {
        let mut r = Vec::with_capacity(6 + payload.len() + 2);
        let padded_len = payload.len() + (payload.len() & 1);
        let words = (6 + padded_len) / 2;
        if (words as u32) > max_record_words {
            max_record_words = words as u32;
        }
        r.extend_from_slice(&(words as u32).to_le_bytes());
        r.extend_from_slice(&func.to_le_bytes());
        r.extend_from_slice(payload);
        if (payload.len() & 1) != 0 {
            r.push(0);
        }
        records.push(r);
    };

    push_rec(0x020B, &[0, 0, 0, 0]);
    let mut ext_p = Vec::new();
    ext_p.extend_from_slice(&h.to_le_bytes());
    ext_p.extend_from_slice(&w.to_le_bytes());
    push_rec(0x020C, &ext_p);

    let mut num_objects = 0u16;
    for cmd in &pic.commands {
        match cmd {
            MetafileCommand::DrawRect {
                rect, pen, brush, ..
            } => {
                emit_wmf_pen_brush(
                    &mut push_rec,
                    &mut num_objects,
                    pen.as_ref(),
                    brush.as_ref(),
                );
                let mut p = Vec::new();
                p.extend_from_slice(&(rect.bottom.round() as i16).to_le_bytes());
                p.extend_from_slice(&(rect.right.round() as i16).to_le_bytes());
                p.extend_from_slice(&(rect.top.round() as i16).to_le_bytes());
                p.extend_from_slice(&(rect.left.round() as i16).to_le_bytes());
                push_rec(0x041B, &p);
            }
            MetafileCommand::DrawEllipse { rect, pen, brush } => {
                emit_wmf_pen_brush(
                    &mut push_rec,
                    &mut num_objects,
                    pen.as_ref(),
                    brush.as_ref(),
                );
                let mut p = Vec::new();
                p.extend_from_slice(&(rect.bottom.round() as i16).to_le_bytes());
                p.extend_from_slice(&(rect.right.round() as i16).to_le_bytes());
                p.extend_from_slice(&(rect.top.round() as i16).to_le_bytes());
                p.extend_from_slice(&(rect.left.round() as i16).to_le_bytes());
                push_rec(0x0418, &p);
            }
            MetafileCommand::DrawPolygon {
                points,
                closed,
                pen,
                brush,
                ..
            } if !points.is_empty() => {
                emit_wmf_pen_brush(
                    &mut push_rec,
                    &mut num_objects,
                    pen.as_ref(),
                    brush.as_ref(),
                );
                let mut p = Vec::with_capacity(2 + points.len() * 4);
                p.extend_from_slice(&(points.len() as u16).to_le_bytes());
                for pt in points {
                    p.extend_from_slice(&(pt.x.round() as i16).to_le_bytes());
                    p.extend_from_slice(&(pt.y.round() as i16).to_le_bytes());
                }
                push_rec(if *closed { 0x0324 } else { 0x0325 }, &p);
            }
            MetafileCommand::DrawText {
                origin,
                text,
                color,
                ..
            } => {
                push_rec(0x0209, &color.to_colorref().to_le_bytes());
                let tb = text.as_bytes();
                let mut p = Vec::new();
                p.extend_from_slice(&(origin.y.round() as i16).to_le_bytes());
                p.extend_from_slice(&(origin.x.round() as i16).to_le_bytes());
                p.extend_from_slice(&(tb.len() as u16).to_le_bytes());
                p.extend_from_slice(&0u16.to_le_bytes());
                p.extend_from_slice(tb);
                push_rec(0x0A32, &p);
            }
            _ => {}
        }
    }
    push_rec(0x0000, &[]);

    let body_bytes: usize = records.iter().map(|r| r.len()).sum();
    let total_words = (18 + body_bytes) / 2;

    let mut out = Vec::with_capacity(22 + 18 + body_bytes);
    let mut aldus = Vec::with_capacity(22);
    aldus.extend_from_slice(&[0xD7, 0xCD, 0xC6, 0x9A]);
    aldus.extend_from_slice(&0u16.to_le_bytes());
    aldus.extend_from_slice(&0i16.to_le_bytes());
    aldus.extend_from_slice(&0i16.to_le_bytes());
    aldus.extend_from_slice(&w.to_le_bytes());
    aldus.extend_from_slice(&h.to_le_bytes());
    aldus.extend_from_slice(&1440u16.to_le_bytes());
    aldus.extend_from_slice(&0u32.to_le_bytes());
    let mut csum = 0u16;
    for i in 0..10 {
        csum ^= u16::from_le_bytes([aldus[i * 2], aldus[i * 2 + 1]]);
    }
    aldus.extend_from_slice(&csum.to_le_bytes());
    out.extend_from_slice(&aldus);

    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&9u16.to_le_bytes());
    out.extend_from_slice(&0x0300u16.to_le_bytes());
    out.extend_from_slice(&(total_words as u32).to_le_bytes());
    out.extend_from_slice(&num_objects.max(2).to_le_bytes());
    out.extend_from_slice(&max_record_words.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    for r in records {
        out.extend_from_slice(&r);
    }
    out
}

fn emit_wmf_pen_brush<F: FnMut(u16, &[u8])>(
    push_rec: &mut F,
    num_objects: &mut u16,
    pen: Option<&PenSpec>,
    brush: Option<&BrushSpec>,
) {
    let mut pen_b = Vec::with_capacity(10);
    match pen {
        Some(p) if p.style != LineDashStyle::Null => {
            let st: u16 = match p.style {
                LineDashStyle::Solid => 0,
                LineDashStyle::Dash => 1,
                LineDashStyle::Dot => 2,
                LineDashStyle::DashDot => 3,
                LineDashStyle::DashDotDot => 4,
                LineDashStyle::Null => 5,
            };
            pen_b.extend_from_slice(&st.to_le_bytes());
            pen_b.extend_from_slice(&(p.width_twip.round().max(1.0) as i16).to_le_bytes());
            pen_b.extend_from_slice(&0i16.to_le_bytes());
            pen_b.extend_from_slice(&p.color.to_colorref().to_le_bytes());
        }
        _ => {
            pen_b.extend_from_slice(&5u16.to_le_bytes());
            pen_b.extend_from_slice(&0i16.to_le_bytes());
            pen_b.extend_from_slice(&0i16.to_le_bytes());
            pen_b.extend_from_slice(&0u32.to_le_bytes());
        }
    }
    let pen_slot = 0u16;
    if *num_objects > 0 {
        push_rec(0x01F0, &pen_slot.to_le_bytes());
    }
    push_rec(0x02FA, &pen_b);
    push_rec(0x012D, &pen_slot.to_le_bytes());

    let mut br_b = Vec::with_capacity(8);
    match brush {
        Some(BrushSpec::Solid(c)) => {
            br_b.extend_from_slice(&0u16.to_le_bytes());
            br_b.extend_from_slice(&c.to_colorref().to_le_bytes());
            br_b.extend_from_slice(&0u16.to_le_bytes());
        }
        Some(BrushSpec::LinearGradient { c0, .. }) => {
            br_b.extend_from_slice(&0u16.to_le_bytes());
            br_b.extend_from_slice(&c0.to_colorref().to_le_bytes());
            br_b.extend_from_slice(&0u16.to_le_bytes());
        }
        Some(BrushSpec::Hatch { fg, .. }) => {
            br_b.extend_from_slice(&2u16.to_le_bytes());
            br_b.extend_from_slice(&fg.to_colorref().to_le_bytes());
            br_b.extend_from_slice(&4u16.to_le_bytes());
        }
        _ => {
            br_b.extend_from_slice(&1u16.to_le_bytes());
            br_b.extend_from_slice(&0u32.to_le_bytes());
            br_b.extend_from_slice(&0u16.to_le_bytes());
        }
    }
    let br_slot = 1u16;
    if *num_objects > 1 {
        push_rec(0x01F0, &br_slot.to_le_bytes());
    }
    push_rec(0x02FC, &br_b);
    push_rec(0x012D, &br_slot.to_le_bytes());
    *num_objects = 2;
}
