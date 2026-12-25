// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `[MS-EMF]` Enhanced Metafile binary writer (`encode_picture_to_emf`).

use crate::{
    BrushSpec, FillRule, LineDashStyle, MetafileCommand, MetafilePicture, PathVerb, PenSpec,
};
use docx4_image::bmp::encode_bmp_rgba32;

pub fn encode_picture_to_emf(pic: &MetafilePicture) -> Vec<u8> {
    let w_twip = pic.bounds_twip.width().round().max(20.0) as i32;
    let h_twip = pic.bounds_twip.height().round().max(20.0) as i32;
    let w_mm100 = ((w_twip as f64) * 2540.0 / 1440.0).round() as i32;
    let h_mm100 = ((h_twip as f64) * 2540.0 / 1440.0).round() as i32;

    let mut body = Vec::new();
    let mut rec_count = 1u32;

    let mut emit_rec = |rtype: u32, payload: &[u8]| {
        let pad = (4 - (payload.len() % 4)) % 4;
        let rsize = (8 + payload.len() + pad) as u32;
        body.extend_from_slice(&rtype.to_le_bytes());
        body.extend_from_slice(&rsize.to_le_bytes());
        body.extend_from_slice(payload);
        body.resize(body.len() + pad, 0);
        rec_count += 1;
    };

    let mut win_ext = Vec::with_capacity(8);
    win_ext.extend_from_slice(&w_twip.to_le_bytes());
    win_ext.extend_from_slice(&h_twip.to_le_bytes());
    emit_rec(9, &win_ext);
    emit_rec(11, &win_ext);

    for cmd in &pic.commands {
        match cmd {
            MetafileCommand::SaveClip => emit_rec(33, &[]),
            MetafileCommand::RestoreClip => emit_rec(34, &(-1i32).to_le_bytes()),
            MetafileCommand::IntersectClip(r) => {
                let mut p = Vec::with_capacity(16);
                p.extend_from_slice(&(r.left.round() as i32).to_le_bytes());
                p.extend_from_slice(&(r.top.round() as i32).to_le_bytes());
                p.extend_from_slice(&(r.right.round() as i32).to_le_bytes());
                p.extend_from_slice(&(r.bottom.round() as i32).to_le_bytes());
                emit_rec(30, &p);
            }
            MetafileCommand::DrawRect {
                rect,
                corner_rx,
                corner_ry,
                pen,
                brush,
            } => {
                select_emf_pen_brush(&mut emit_rec, pen.as_ref(), brush.as_ref());
                let mut p = Vec::with_capacity(24);
                p.extend_from_slice(&(rect.left.round() as i32).to_le_bytes());
                p.extend_from_slice(&(rect.top.round() as i32).to_le_bytes());
                p.extend_from_slice(&(rect.right.round() as i32).to_le_bytes());
                p.extend_from_slice(&(rect.bottom.round() as i32).to_le_bytes());
                if *corner_rx > 0.5 || *corner_ry > 0.5 {
                    p.extend_from_slice(&((corner_rx * 2.0).round() as i32).to_le_bytes());
                    p.extend_from_slice(&((corner_ry * 2.0).round() as i32).to_le_bytes());
                    emit_rec(44, &p);
                } else {
                    emit_rec(43, &p);
                }
            }
            MetafileCommand::DrawEllipse { rect, pen, brush } => {
                select_emf_pen_brush(&mut emit_rec, pen.as_ref(), brush.as_ref());
                let mut p = Vec::with_capacity(16);
                p.extend_from_slice(&(rect.left.round() as i32).to_le_bytes());
                p.extend_from_slice(&(rect.top.round() as i32).to_le_bytes());
                p.extend_from_slice(&(rect.right.round() as i32).to_le_bytes());
                p.extend_from_slice(&(rect.bottom.round() as i32).to_le_bytes());
                emit_rec(42, &p);
            }
            MetafileCommand::DrawPolygon {
                points,
                closed,
                pen,
                brush,
                fill_rule,
            } if !points.is_empty() => {
                emit_rec(
                    19,
                    &(if *fill_rule == FillRule::NonZeroWinding {
                        2u32
                    } else {
                        1u32
                    })
                    .to_le_bytes(),
                );
                select_emf_pen_brush(&mut emit_rec, pen.as_ref(), brush.as_ref());
                let mut p = Vec::with_capacity(20 + points.len() * 8);
                p.extend_from_slice(&[0u8; 16]);
                p.extend_from_slice(&(points.len() as u32).to_le_bytes());
                for pt in points {
                    p.extend_from_slice(&(pt.x.round() as i32).to_le_bytes());
                    p.extend_from_slice(&(pt.y.round() as i32).to_le_bytes());
                }
                emit_rec(if *closed { 3 } else { 4 }, &p);
            }
            MetafileCommand::DrawPath {
                verbs,
                pen,
                brush,
                fill_rule,
            } if !verbs.is_empty() => {
                emit_rec(
                    19,
                    &(if *fill_rule == FillRule::NonZeroWinding {
                        2u32
                    } else {
                        1u32
                    })
                    .to_le_bytes(),
                );
                select_emf_pen_brush(&mut emit_rec, pen.as_ref(), brush.as_ref());
                emit_rec(59, &[]);
                for v in verbs {
                    match *v {
                        PathVerb::MoveTo(pt) => {
                            let mut p = Vec::with_capacity(8);
                            p.extend_from_slice(&(pt.x.round() as i32).to_le_bytes());
                            p.extend_from_slice(&(pt.y.round() as i32).to_le_bytes());
                            emit_rec(27, &p);
                        }
                        PathVerb::LineTo(pt) => {
                            let mut p = Vec::with_capacity(8);
                            p.extend_from_slice(&(pt.x.round() as i32).to_le_bytes());
                            p.extend_from_slice(&(pt.y.round() as i32).to_le_bytes());
                            emit_rec(54, &p);
                        }
                        PathVerb::CubicTo(a, b, c) => {
                            let mut p = Vec::with_capacity(44);
                            p.extend_from_slice(&[0u8; 16]);
                            p.extend_from_slice(&3u32.to_le_bytes());
                            for pt in [a, b, c] {
                                p.extend_from_slice(&(pt.x.round() as i32).to_le_bytes());
                                p.extend_from_slice(&(pt.y.round() as i32).to_le_bytes());
                            }
                            emit_rec(5, &p);
                        }
                        PathVerb::Close => emit_rec(61, &[]),
                    }
                }
                emit_rec(60, &[]);
                let has_pen = matches!(pen, Some(p) if p.style != LineDashStyle::Null);
                let has_brush = matches!(brush, Some(b) if !matches!(b, BrushSpec::Null));
                match (has_pen, has_brush) {
                    (true, true) => emit_rec(63, &[]),
                    (false, true) => emit_rec(62, &[]),
                    (true, false) => emit_rec(64, &[]),
                    (false, false) => {}
                }
            }
            MetafileCommand::DrawText {
                origin,
                text,
                color,
                ..
            } => {
                emit_rec(24, &color.to_colorref().to_le_bytes());
                let u16s: Vec<u16> = text.encode_utf16().collect();
                let mut p = Vec::with_capacity(68 + u16s.len() * 2);
                p.extend_from_slice(&[0u8; 16]);
                p.extend_from_slice(&1u32.to_le_bytes());
                p.extend_from_slice(&1.0f32.to_bits().to_le_bytes());
                p.extend_from_slice(&1.0f32.to_bits().to_le_bytes());
                p.extend_from_slice(&(origin.x.round() as i32).to_le_bytes());
                p.extend_from_slice(&(origin.y.round() as i32).to_le_bytes());
                p.extend_from_slice(&(u16s.len() as u32).to_le_bytes());
                p.extend_from_slice(&76u32.to_le_bytes());
                p.extend_from_slice(&0u32.to_le_bytes());
                p.extend_from_slice(&[0u8; 16]);
                p.extend_from_slice(&0u32.to_le_bytes());
                for ch in u16s {
                    p.extend_from_slice(&ch.to_le_bytes());
                }
                emit_rec(84, &p);
            }
            MetafileCommand::DrawBitmap { dest, image } => {
                let bmp = encode_bmp_rgba32(image);
                if bmp.len() > 54 {
                    let bmi = &bmp[14..54];
                    let bits = &bmp[54..];
                    let off_bmi = 80u32;
                    let cb_bmi = bmi.len() as u32;
                    let off_bits = off_bmi + cb_bmi;
                    let cb_bits = bits.len() as u32;
                    let mut p = Vec::with_capacity(72 + bmi.len() + bits.len());
                    p.extend_from_slice(&[0u8; 16]);
                    p.extend_from_slice(&(dest.left.round() as i32).to_le_bytes());
                    p.extend_from_slice(&(dest.top.round() as i32).to_le_bytes());
                    p.extend_from_slice(&0i32.to_le_bytes());
                    p.extend_from_slice(&0i32.to_le_bytes());
                    p.extend_from_slice(&(image.width as i32).to_le_bytes());
                    p.extend_from_slice(&(image.height as i32).to_le_bytes());
                    p.extend_from_slice(&off_bmi.to_le_bytes());
                    p.extend_from_slice(&cb_bmi.to_le_bytes());
                    p.extend_from_slice(&off_bits.to_le_bytes());
                    p.extend_from_slice(&cb_bits.to_le_bytes());
                    p.extend_from_slice(&0u32.to_le_bytes());
                    p.extend_from_slice(&0x00CC_0020u32.to_le_bytes());
                    p.extend_from_slice(&(dest.width().round() as i32).to_le_bytes());
                    p.extend_from_slice(&(dest.height().round() as i32).to_le_bytes());
                    p.extend_from_slice(bmi);
                    p.extend_from_slice(bits);
                    emit_rec(81, &p);
                }
            }
            _ => {}
        }
    }

    emit_rec(40, &1u32.to_le_bytes());
    emit_rec(40, &2u32.to_le_bytes());
    emit_rec(14, &[0u8; 12]);

    let hdr_size = 88u32;
    let total_bytes = hdr_size + (body.len() as u32);
    let mut out = Vec::with_capacity(total_bytes as usize);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&hdr_size.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&w_twip.to_le_bytes());
    out.extend_from_slice(&h_twip.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&w_mm100.to_le_bytes());
    out.extend_from_slice(&h_mm100.to_le_bytes());
    out.extend_from_slice(b" EMF");
    out.extend_from_slice(&0x0001_0000u32.to_le_bytes());
    out.extend_from_slice(&total_bytes.to_le_bytes());
    out.extend_from_slice(&rec_count.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&1440i32.to_le_bytes());
    out.extend_from_slice(&1440i32.to_le_bytes());
    out.extend_from_slice(&25i32.to_le_bytes());
    out.extend_from_slice(&25i32.to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn select_emf_pen_brush<F: FnMut(u32, &[u8])>(
    emit_rec: &mut F,
    pen: Option<&PenSpec>,
    brush: Option<&BrushSpec>,
) {
    let mut p_buf = Vec::with_capacity(20);
    p_buf.extend_from_slice(&1u32.to_le_bytes());
    match pen {
        Some(p) if p.style != LineDashStyle::Null => {
            let st: u32 = match p.style {
                LineDashStyle::Solid => 0,
                LineDashStyle::Dash => 1,
                LineDashStyle::Dot => 2,
                LineDashStyle::DashDot => 3,
                LineDashStyle::DashDotDot => 4,
                LineDashStyle::Null => 5,
            };
            p_buf.extend_from_slice(&st.to_le_bytes());
            p_buf.extend_from_slice(&(p.width_twip.round().max(1.0) as i32).to_le_bytes());
            p_buf.extend_from_slice(&0i32.to_le_bytes());
            p_buf.extend_from_slice(&p.color.to_colorref().to_le_bytes());
        }
        _ => {
            p_buf.extend_from_slice(&5u32.to_le_bytes());
            p_buf.extend_from_slice(&0i32.to_le_bytes());
            p_buf.extend_from_slice(&0i32.to_le_bytes());
            p_buf.extend_from_slice(&0u32.to_le_bytes());
        }
    }
    emit_rec(38, &p_buf);
    emit_rec(37, &1u32.to_le_bytes());

    let mut b_buf = Vec::with_capacity(16);
    b_buf.extend_from_slice(&2u32.to_le_bytes());
    match brush {
        Some(BrushSpec::Solid(c)) => {
            b_buf.extend_from_slice(&0u32.to_le_bytes());
            b_buf.extend_from_slice(&c.to_colorref().to_le_bytes());
            b_buf.extend_from_slice(&0u32.to_le_bytes());
        }
        Some(BrushSpec::LinearGradient { c0, .. }) => {
            b_buf.extend_from_slice(&0u32.to_le_bytes());
            b_buf.extend_from_slice(&c0.to_colorref().to_le_bytes());
            b_buf.extend_from_slice(&0u32.to_le_bytes());
        }
        Some(BrushSpec::Hatch { fg, .. }) => {
            b_buf.extend_from_slice(&2u32.to_le_bytes());
            b_buf.extend_from_slice(&fg.to_colorref().to_le_bytes());
            b_buf.extend_from_slice(&4u32.to_le_bytes());
        }
        _ => {
            b_buf.extend_from_slice(&1u32.to_le_bytes());
            b_buf.extend_from_slice(&0u32.to_le_bytes());
            b_buf.extend_from_slice(&0u32.to_le_bytes());
        }
    }
    emit_rec(39, &b_buf);
    emit_rec(37, &2u32.to_le_bytes());
}
