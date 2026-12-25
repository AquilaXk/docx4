// SPDX-License-Identifier: MIT OR Apache-2.0
//! `[MS-EMF]` Enhanced Metafile 32-bit record interpreter (`EMR_HEADER` through `EMR_EOF`,
//! path brackets, 16-bit & 32-bit poly/Bezier curves, world transforms, DIB blits, and `EMF+` bridge).

use crate::emfplus::EmfPlusEngine;
use crate::gdi_state::{
    decode_gdi_brush, decode_gdi_pen_style, GdiObject, GdiPlaybackContext, XForm2D,
};
use crate::{
    ArcMode, BrushSpec, ColorRgba, FillRule, MetafileCommand, MetafileError, MetafileFontSpec,
    MetafileFormat, MetafileLimits, MetafilePicture, PathVerb, PenSpec, RectF,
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

fn r_i32(b: &[u8], off: usize) -> Result<i32, MetafileError> {
    r_u32(b, off).map(|v| v as i32)
}

fn r_f32(b: &[u8], off: usize) -> Result<f32, MetafileError> {
    r_u32(b, off).map(f32::from_bits)
}

fn read_xform(b: &[u8], off: usize) -> Result<XForm2D, MetafileError> {
    Ok(XForm2D {
        m11: r_f32(b, off)?,
        m12: r_f32(b, off + 4)?,
        m21: r_f32(b, off + 8)?,
        m22: r_f32(b, off + 12)?,
        dx: r_f32(b, off + 16)?,
        dy: r_f32(b, off + 20)?,
    })
}

pub(crate) fn parse_emf(
    bytes: &[u8],
    limits: &MetafileLimits,
) -> Result<MetafilePicture, MetafileError> {
    if bytes.len() < 88 || r_u32(bytes, 0)? != 1 || &bytes[40..44] != b" EMF" {
        return Err(MetafileError::MalformedHeader("invalid EMR_HEADER"));
    }
    let hdr_size = r_u32(bytes, 4)? as usize;
    if hdr_size < 88 || hdr_size > bytes.len() {
        return Err(MetafileError::TruncatedRecord);
    }

    let b_l = r_i32(bytes, 8)? as f32;
    let b_t = r_i32(bytes, 12)? as f32;
    let b_r = r_i32(bytes, 16)? as f32;
    let b_b = r_i32(bytes, 20)? as f32;
    let f_l = r_i32(bytes, 24)? as f32;
    let f_t = r_i32(bytes, 28)? as f32;
    let f_r = r_i32(bytes, 32)? as f32;
    let f_b = r_i32(bytes, 36)? as f32;

    let frame_w_mm100 = (f_r - f_l).abs();
    let frame_h_mm100 = (f_b - f_t).abs();
    let mm100_to_twip = 1440.0 / 2540.0;
    let bounds_twip = if frame_w_mm100 > 1.0 && frame_h_mm100 > 1.0 {
        RectF {
            left: 0.0,
            top: 0.0,
            right: (frame_w_mm100 * mm100_to_twip).max(20.0),
            bottom: (frame_h_mm100 * mm100_to_twip).max(20.0),
        }
    } else {
        RectF {
            left: 0.0,
            top: 0.0,
            right: ((b_r - b_l).abs() * 15.0).max(20.0),
            bottom: ((b_b - b_t).abs() * 15.0).max(20.0),
        }
    };

    let mut dc = GdiPlaybackContext::new(bounds_twip, *limits);
    let dev_w = (b_r - b_l).abs().max(1.0);
    let dev_h = (b_b - b_t).abs().max(1.0);
    dc.state.win_org = (b_l, b_t);
    dc.state.win_ext = (dev_w, dev_h);
    dc.state.vp_org = (0.0, 0.0);
    dc.state.vp_ext = (bounds_twip.width(), bounds_twip.height());

    let mut emfplus = EmfPlusEngine::new(bounds_twip, *limits);
    let mut saw_emfplus = false;
    let mut pos = hdr_size;
    let mut record_count = 1usize;

    while pos + 8 <= bytes.len() {
        record_count += 1;
        if record_count > limits.max_records {
            return Err(MetafileError::RecordLimitExceeded {
                count: record_count,
                max: limits.max_records,
            });
        }
        let rec_type = r_u32(bytes, pos)?;
        let rec_size = r_u32(bytes, pos + 4)? as usize;
        if rec_size < 8 || (rec_size & 3) != 0 {
            return Err(MetafileError::MalformedHeader("EMF record size invalid"));
        }
        if pos + rec_size > bytes.len() {
            return Err(MetafileError::TruncatedRecord);
        }
        let rec = &bytes[pos..pos + rec_size];
        pos += rec_size;

        if rec_type == 14 {
            break;
        }

        match rec_type {
            70 => {
                if rec.len() >= 20 && &rec[12..16] == b"EMF+" {
                    let data_size = r_u32(rec, 8)? as usize;
                    let end = (12 + data_size).min(rec.len());
                    if end > 16 {
                        saw_emfplus = true;
                        emfplus.process_chunk(&rec[16..end], &mut dc.commands)?;
                    }
                }
            }
            33 => dc.save_dc()?,
            34 => {
                if rec.len() >= 12 {
                    dc.restore_dc(r_i32(rec, 8)?)?;
                }
            }
            17 => {
                if rec.len() >= 12 {
                    dc.state.map_mode = r_u32(rec, 8)?;
                }
            }
            9 => {
                if rec.len() >= 16 {
                    dc.state.win_ext = (
                        (r_i32(rec, 8)? as f32).max(1.0),
                        (r_i32(rec, 12)? as f32).max(1.0),
                    );
                }
            }
            10 => {
                if rec.len() >= 16 {
                    dc.state.win_org = (r_i32(rec, 8)? as f32, r_i32(rec, 12)? as f32);
                }
            }
            11 => {
                if rec.len() >= 16 {
                    dc.state.vp_ext = (
                        (r_i32(rec, 8)? as f32).max(1.0),
                        (r_i32(rec, 12)? as f32).max(1.0),
                    );
                }
            }
            12 => {
                if rec.len() >= 16 {
                    dc.state.vp_org = (r_i32(rec, 8)? as f32, r_i32(rec, 12)? as f32);
                }
            }
            35 => {
                if rec.len() >= 32 {
                    dc.state.world_xform = read_xform(rec, 8)?;
                }
            }
            36 => {
                if rec.len() >= 36 {
                    let xf = read_xform(rec, 8)?;
                    let mode = r_u32(rec, 32)?;
                    match mode {
                        1 => dc.state.world_xform = XForm2D::IDENTITY,
                        2 => dc.state.world_xform = XForm2D::multiply(xf, dc.state.world_xform),
                        3 => dc.state.world_xform = XForm2D::multiply(dc.state.world_xform, xf),
                        4 => dc.state.world_xform = xf,
                        _ => {}
                    }
                }
            }
            18 => {
                if rec.len() >= 12 {
                    dc.state.bk_opaque = r_u32(rec, 8)? == 2;
                }
            }
            19 => {
                if rec.len() >= 12 {
                    dc.state.poly_fill_rule = if r_u32(rec, 8)? == 2 {
                        FillRule::NonZeroWinding
                    } else {
                        FillRule::EvenOdd
                    };
                }
            }
            24 => {
                if rec.len() >= 12 {
                    dc.state.text_color = ColorRgba::from_colorref(r_u32(rec, 8)?);
                }
            }
            25 => {
                if rec.len() >= 12 {
                    dc.state.bk_color = ColorRgba::from_colorref(r_u32(rec, 8)?);
                }
            }
            37 => {
                if rec.len() >= 12 {
                    dc.select_object(r_u32(rec, 8)?);
                }
            }
            40 => {
                if rec.len() >= 12 {
                    dc.delete_object(r_u32(rec, 8)?);
                }
            }
            38 => {
                if rec.len() >= 28 {
                    let ih = r_u32(rec, 8)?;
                    let st = r_u32(rec, 12)?;
                    let wx = (r_i32(rec, 16)? as f32).abs().max(1.0);
                    let clr = r_u32(rec, 24)?;
                    let (style, cap, join) = decode_gdi_pen_style(st);
                    dc.store_object_at(
                        ih,
                        GdiObject::Pen(PenSpec {
                            style,
                            width_twip: wx,
                            color: ColorRgba::from_colorref(clr),
                            cap,
                            join,
                        }),
                    );
                }
            }
            95 => {
                if rec.len() >= 52 {
                    let ih = r_u32(rec, 8)?;
                    let st = r_u32(rec, 28)?;
                    let wx = (r_u32(rec, 32)? as f32).max(1.0);
                    let clr = r_u32(rec, 40)?;
                    let (style, cap, join) = decode_gdi_pen_style(st);
                    dc.store_object_at(
                        ih,
                        GdiObject::Pen(PenSpec {
                            style,
                            width_twip: wx,
                            color: ColorRgba::from_colorref(clr),
                            cap,
                            join,
                        }),
                    );
                }
            }
            39 => {
                if rec.len() >= 24 {
                    let ih = r_u32(rec, 8)?;
                    let st = r_u32(rec, 12)?;
                    let clr = r_u32(rec, 16)?;
                    let hatch = r_u32(rec, 20)?;
                    let bk = if dc.state.bk_opaque {
                        Some(dc.state.bk_color)
                    } else {
                        None
                    };
                    dc.store_object_at(ih, GdiObject::Brush(decode_gdi_brush(st, clr, hatch, bk)));
                }
            }
            82 => {
                if rec.len() >= 104 {
                    let ih = r_u32(rec, 8)?;
                    let h = (r_i32(rec, 12)? as f32).abs().max(12.0);
                    let esc = r_i32(rec, 20)?;
                    let weight = r_i32(rec, 28)?;
                    let italic = rec[32] != 0;
                    let underline = rec[33] != 0;
                    let strikeout = rec[34] != 0;
                    let mut u16s = Vec::with_capacity(32);
                    for k in 0..32 {
                        let c = r_u16(rec, 40 + k * 2)?;
                        if c == 0 {
                            break;
                        }
                        u16s.push(c);
                    }
                    let family = String::from_utf16_lossy(&u16s).trim().to_string();
                    dc.store_object_at(
                        ih,
                        GdiObject::Font(MetafileFontSpec {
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
                        }),
                    );
                }
            }
            27 => {
                if rec.len() >= 16 {
                    let x = r_i32(rec, 8)? as f32;
                    let y = r_i32(rec, 12)? as f32;
                    dc.state.cur_pos = (x, y);
                    if dc.in_path_bracket {
                        dc.path_verbs.push(PathVerb::MoveTo(dc.map_point(x, y)));
                    }
                }
            }
            54 => {
                if rec.len() >= 16 {
                    let x = r_i32(rec, 8)? as f32;
                    let y = r_i32(rec, 12)? as f32;
                    let p0 = dc.map_point(dc.state.cur_pos.0, dc.state.cur_pos.1);
                    let p1 = dc.map_point(x, y);
                    dc.state.cur_pos = (x, y);
                    if dc.in_path_bracket {
                        if dc.path_verbs.is_empty() {
                            dc.path_verbs.push(PathVerb::MoveTo(p0));
                        }
                        dc.path_verbs.push(PathVerb::LineTo(p1));
                    } else {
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
            }
            59 => {
                dc.in_path_bracket = true;
                dc.path_verbs.clear();
            }
            60 => {
                dc.in_path_bracket = false;
            }
            61 => {
                if dc.in_path_bracket {
                    dc.path_verbs.push(PathVerb::Close);
                }
            }
            62..=64 => {
                if !dc.path_verbs.is_empty() {
                    let verbs = std::mem::take(&mut dc.path_verbs);
                    let pen = if rec_type == 63 || rec_type == 64 {
                        dc.active_pen()
                    } else {
                        None
                    };
                    let brush = if rec_type == 62 || rec_type == 63 {
                        dc.active_brush()
                    } else {
                        None
                    };
                    dc.push_cmd(MetafileCommand::DrawPath {
                        verbs,
                        pen,
                        brush,
                        fill_rule: dc.state.poly_fill_rule,
                    })?;
                }
            }
            2 | 3 | 4 | 5 | 6 | 85 | 86 | 87 | 88 | 89 => {
                let is_16 = rec_type >= 85;
                if rec.len() >= 28 {
                    let cnt = r_u32(rec, 24)? as usize;
                    if cnt > limits.max_points_per_record {
                        return Err(MetafileError::PointLimitExceeded {
                            count: cnt,
                            max: limits.max_points_per_record,
                        });
                    }
                    let step = if is_16 { 4usize } else { 8usize };
                    if rec.len() < 28 + cnt * step {
                        return Err(MetafileError::TruncatedRecord);
                    }
                    let mut pts = Vec::with_capacity(cnt);
                    let mut last_raw = dc.state.cur_pos;
                    for i in 0..cnt {
                        let (rx, ry) = if is_16 {
                            (
                                r_i16(rec, 28 + i * 4)? as f32,
                                r_i16(rec, 30 + i * 4)? as f32,
                            )
                        } else {
                            (
                                r_i32(rec, 28 + i * 8)? as f32,
                                r_i32(rec, 32 + i * 8)? as f32,
                            )
                        };
                        last_raw = (rx, ry);
                        pts.push(dc.map_point(rx, ry));
                    }
                    let is_to = matches!(rec_type, 5 | 6 | 88 | 89);
                    let is_bez = matches!(rec_type, 2 | 5 | 85 | 88);
                    let is_closed = matches!(rec_type, 3 | 86);
                    if is_to {
                        let start = dc.map_point(dc.state.cur_pos.0, dc.state.cur_pos.1);
                        dc.state.cur_pos = last_raw;
                        if dc.in_path_bracket {
                            if dc.path_verbs.is_empty() {
                                dc.path_verbs.push(PathVerb::MoveTo(start));
                            }
                            if is_bez {
                                let mut k = 0;
                                while k + 2 < pts.len() {
                                    dc.path_verbs.push(PathVerb::CubicTo(
                                        pts[k],
                                        pts[k + 1],
                                        pts[k + 2],
                                    ));
                                    k += 3;
                                }
                            } else {
                                for pt in pts {
                                    dc.path_verbs.push(PathVerb::LineTo(pt));
                                }
                            }
                        } else if is_bez {
                            let mut verbs = vec![PathVerb::MoveTo(start)];
                            let mut k = 0;
                            while k + 2 < pts.len() {
                                verbs.push(PathVerb::CubicTo(pts[k], pts[k + 1], pts[k + 2]));
                                k += 3;
                            }
                            let pen = dc.active_pen();
                            dc.push_cmd(MetafileCommand::DrawPath {
                                verbs,
                                pen,
                                brush: None,
                                fill_rule: dc.state.poly_fill_rule,
                            })?;
                        } else {
                            let mut all = vec![start];
                            all.extend(pts);
                            let pen = dc.active_pen();
                            dc.push_cmd(MetafileCommand::DrawPolygon {
                                points: all,
                                closed: false,
                                pen,
                                brush: None,
                                fill_rule: dc.state.poly_fill_rule,
                            })?;
                        }
                    } else if dc.in_path_bracket {
                        if let Some(&first) = pts.first() {
                            dc.path_verbs.push(PathVerb::MoveTo(first));
                            if is_bez {
                                let mut k = 1;
                                while k + 2 < pts.len() {
                                    dc.path_verbs.push(PathVerb::CubicTo(
                                        pts[k],
                                        pts[k + 1],
                                        pts[k + 2],
                                    ));
                                    k += 3;
                                }
                            } else {
                                for &pt in &pts[1..] {
                                    dc.path_verbs.push(PathVerb::LineTo(pt));
                                }
                                if is_closed {
                                    dc.path_verbs.push(PathVerb::Close);
                                }
                            }
                        }
                    } else if is_bez {
                        if let Some(&first) = pts.first() {
                            let mut verbs = vec![PathVerb::MoveTo(first)];
                            let mut k = 1;
                            while k + 2 < pts.len() {
                                verbs.push(PathVerb::CubicTo(pts[k], pts[k + 1], pts[k + 2]));
                                k += 3;
                            }
                            let pen = dc.active_pen();
                            dc.push_cmd(MetafileCommand::DrawPath {
                                verbs,
                                pen,
                                brush: None,
                                fill_rule: dc.state.poly_fill_rule,
                            })?;
                        }
                    } else {
                        let pen = dc.active_pen();
                        let brush = if is_closed { dc.active_brush() } else { None };
                        dc.push_cmd(MetafileCommand::DrawPolygon {
                            points: pts,
                            closed: is_closed,
                            pen,
                            brush,
                            fill_rule: dc.state.poly_fill_rule,
                        })?;
                    }
                }
            }
            8 | 91 => {
                let is_16 = rec_type == 91;
                if rec.len() >= 32 {
                    let n_polys = r_u32(rec, 24)? as usize;
                    let total_pts = r_u32(rec, 28)? as usize;
                    if total_pts > limits.max_points_per_record {
                        return Err(MetafileError::PointLimitExceeded {
                            count: total_pts,
                            max: limits.max_points_per_record,
                        });
                    }
                    let counts_end = 32 + n_polys * 4;
                    let step = if is_16 { 4usize } else { 8usize };
                    if rec.len() < counts_end + total_pts * step {
                        return Err(MetafileError::TruncatedRecord);
                    }
                    let mut counts = Vec::with_capacity(n_polys);
                    for i in 0..n_polys {
                        counts.push(r_u32(rec, 32 + i * 4)? as usize);
                    }
                    let mut pt_off = counts_end;
                    let mut rings = Vec::with_capacity(n_polys);
                    for c in counts {
                        let mut ring = Vec::with_capacity(c);
                        for _ in 0..c {
                            if pt_off + step > rec.len() {
                                break;
                            }
                            let (rx, ry) = if is_16 {
                                (r_i16(rec, pt_off)? as f32, r_i16(rec, pt_off + 2)? as f32)
                            } else {
                                (r_i32(rec, pt_off)? as f32, r_i32(rec, pt_off + 4)? as f32)
                            };
                            pt_off += step;
                            ring.push(dc.map_point(rx, ry));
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
            42 | 43 => {
                if rec.len() >= 24 {
                    let l = r_i32(rec, 8)? as f32;
                    let t = r_i32(rec, 12)? as f32;
                    let r = r_i32(rec, 16)? as f32;
                    let b = r_i32(rec, 20)? as f32;
                    let rect = dc.map_rect(l, t, r, b);
                    let pen = dc.active_pen();
                    let brush = dc.active_brush();
                    if rec_type == 42 {
                        dc.push_cmd(MetafileCommand::DrawEllipse { rect, pen, brush })?;
                    } else {
                        dc.push_cmd(MetafileCommand::DrawRect {
                            rect,
                            corner_rx: 0.0,
                            corner_ry: 0.0,
                            pen,
                            brush,
                        })?;
                    }
                }
            }
            44 => {
                if rec.len() >= 32 {
                    let l = r_i32(rec, 8)? as f32;
                    let t = r_i32(rec, 12)? as f32;
                    let r = r_i32(rec, 16)? as f32;
                    let b = r_i32(rec, 20)? as f32;
                    let rx = dc.map_scalar(r_i32(rec, 24)? as f32) * 0.5;
                    let ry = dc.map_scalar(r_i32(rec, 28)? as f32) * 0.5;
                    let rect = dc.map_rect(l, t, r, b);
                    let pen = dc.active_pen();
                    let brush = dc.active_brush();
                    dc.push_cmd(MetafileCommand::DrawRect {
                        rect,
                        corner_rx: rx,
                        corner_ry: ry,
                        pen,
                        brush,
                    })?;
                }
            }
            45..=47 => {
                if rec.len() >= 40 {
                    let l = r_i32(rec, 8)? as f32;
                    let t = r_i32(rec, 12)? as f32;
                    let r = r_i32(rec, 16)? as f32;
                    let b = r_i32(rec, 20)? as f32;
                    let sx = r_i32(rec, 24)? as f32;
                    let sy = r_i32(rec, 28)? as f32;
                    let ex = r_i32(rec, 32)? as f32;
                    let ey = r_i32(rec, 36)? as f32;
                    let cx = (l + r) * 0.5;
                    let cy = (t + b) * 0.5;
                    let start_deg = (sy - cy).atan2(sx - cx).to_degrees();
                    let end_deg = (ey - cy).atan2(ex - cx).to_degrees();
                    let mut sweep = end_deg - start_deg;
                    if sweep <= 0.0 {
                        sweep += 360.0;
                    }
                    let mode = match rec_type {
                        45 => ArcMode::OpenArc,
                        46 => ArcMode::Chord,
                        _ => ArcMode::Pie,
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
            30 => {
                if rec.len() >= 24 {
                    let l = r_i32(rec, 8)? as f32;
                    let t = r_i32(rec, 12)? as f32;
                    let r = r_i32(rec, 16)? as f32;
                    let b = r_i32(rec, 20)? as f32;
                    let rect = dc.map_rect(l, t, r, b);
                    dc.push_cmd(MetafileCommand::IntersectClip(rect))?;
                }
            }
            83 | 84 => {
                if rec.len() >= 76 {
                    let ref_x = r_i32(rec, 36)? as f32;
                    let ref_y = r_i32(rec, 40)? as f32;
                    let n_chars = r_u32(rec, 44)? as usize;
                    let off_str = r_u32(rec, 48)? as usize;
                    let text = if rec_type == 84 {
                        if off_str + n_chars * 2 <= rec.len() {
                            let mut u16s = Vec::with_capacity(n_chars);
                            for i in 0..n_chars {
                                u16s.push(r_u16(rec, off_str + i * 2)?);
                            }
                            String::from_utf16_lossy(&u16s)
                        } else {
                            String::new()
                        }
                    } else if off_str + n_chars <= rec.len() {
                        String::from_utf8_lossy(&rec[off_str..off_str + n_chars]).to_string()
                    } else {
                        String::new()
                    };
                    if !text.is_empty() {
                        let origin = dc.map_point(ref_x, ref_y);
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
            81 => {
                if rec.len() >= 80 {
                    let dx = r_i32(rec, 24)? as f32;
                    let dy = r_i32(rec, 28)? as f32;
                    let off_bmi = r_u32(rec, 48)? as usize;
                    let cb_bmi = r_u32(rec, 52)? as usize;
                    let off_bits = r_u32(rec, 56)? as usize;
                    let cb_bits = r_u32(rec, 60)? as usize;
                    let dw = r_i32(rec, 72)? as f32;
                    let dh = r_i32(rec, 76)? as f32;
                    if off_bmi + cb_bmi <= rec.len()
                        && off_bits + cb_bits <= rec.len()
                        && cb_bmi >= 12
                    {
                        let mut dib = Vec::with_capacity(cb_bmi + cb_bits);
                        dib.extend_from_slice(&rec[off_bmi..off_bmi + cb_bmi]);
                        dib.extend_from_slice(&rec[off_bits..off_bits + cb_bits]);
                        if let Ok(image) = decode_dib_headerless(&dib, &limits.pixel_budget) {
                            let dest = dc.map_rect(dx, dy, dx + dw, dy + dh);
                            dc.push_cmd(MetafileCommand::DrawBitmap { dest, image })?;
                        }
                    }
                }
            }
            118 if rec.len() >= 60 => {
                let n_ver = r_u32(rec, 24)? as usize;
                if n_ver >= 2 && rec.len() >= 36 + n_ver * 16 {
                    let x0 = r_i32(rec, 36)? as f32;
                    let y0 = r_i32(rec, 40)? as f32;
                    let r0 = (r_u16(rec, 44)? >> 8) as u8;
                    let g0 = (r_u16(rec, 46)? >> 8) as u8;
                    let b0 = (r_u16(rec, 48)? >> 8) as u8;
                    let off1 = 36 + (n_ver - 1) * 16;
                    let x1 = r_i32(rec, off1)? as f32;
                    let y1 = r_i32(rec, off1 + 4)? as f32;
                    let r1 = (r_u16(rec, off1 + 8)? >> 8) as u8;
                    let g1 = (r_u16(rec, off1 + 10)? >> 8) as u8;
                    let b1 = (r_u16(rec, off1 + 12)? >> 8) as u8;
                    let rect = dc.map_rect(x0, y0, x1, y1);
                    let p0 = dc.map_point(x0, y0);
                    let p1 = dc.map_point(x1, y1);
                    dc.push_cmd(MetafileCommand::DrawRect {
                        rect,
                        corner_rx: 0.0,
                        corner_ry: 0.0,
                        pen: None,
                        brush: Some(BrushSpec::LinearGradient {
                            start: p0,
                            end: p1,
                            c0: ColorRgba {
                                r: r0,
                                g: g0,
                                b: b0,
                                a: 255,
                            },
                            c1: ColorRgba {
                                r: r1,
                                g: g1,
                                b: b1,
                                a: 255,
                            },
                        }),
                    })?;
                }
            }
            _ => {}
        }
    }

    Ok(MetafilePicture {
        format: if saw_emfplus {
            MetafileFormat::EmfPlusDual
        } else {
            MetafileFormat::Emf
        },
        bounds_twip,
        commands: dc.commands,
        record_count,
    })
}
