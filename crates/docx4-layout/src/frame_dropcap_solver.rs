// SPDX-License-Identifier: MIT OR Apache-2.0
//! OOXML `<w:framePr>` positioned text-frame coalescing, frame geometry solver (`hAnchor`/`vAnchor`,
//! `xAlign`/`yAlign`, `hRule`), drop-cap exclusion corridor management, and frame-wrap algebra.

use docx4_model::{FrameProps, Paragraph, SectPr};
use docx4_units::{AabbTwip, Twip};

/// Vertical sizing mode of a `<w:framePr>` text frame (`w:hRule`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrameHeightRule {
    #[default]
    Auto,
    AtLeast,
    Exact,
}

impl FrameHeightRule {
    /// Parses OOXML `<w:framePr w:hRule="..."/>`.
    pub fn from_ooxml(val: Option<&str>) -> Self {
        match val {
            Some("exact") => Self::Exact,
            Some("atLeast") => Self::AtLeast,
            _ => Self::Auto,
        }
    }
}

/// Wrapping mode of a positioned `<w:framePr>` frame (`w:wrap`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrameWrapKind {
    #[default]
    Auto,
    Around,
    NotBeside,
    None,
    Tight,
    Through,
}

impl FrameWrapKind {
    /// Parses OOXML `<w:framePr w:wrap="..."/>`.
    pub fn from_ooxml(val: Option<&str>) -> Self {
        match val {
            Some("around") => Self::Around,
            Some("notBeside") => Self::NotBeside,
            Some("none") => Self::None,
            Some("tight") => Self::Tight,
            Some("through") => Self::Through,
            _ => Self::Auto,
        }
    }
}

/// Resolved positioned frame rectangle ready for page placement and body-text exclusion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTextFrame {
    pub bounds: AabbTwip,
    pub padded_exclusion: AabbTwip,
    pub wrap: FrameWrapKind,
    pub paragraph_indices: Vec<usize>,
}

/// Determines whether two consecutive paragraphs belong to the same coalesced OOXML text frame.
/// Per ECMA-376 §17.3.1.11, adjacent paragraphs with identical `<w:framePr>` properties merge
/// into a single positioned frame box instead of overlapping separate frames.
pub fn frames_should_coalesce(a: &FrameProps, b: &FrameProps) -> bool {
    a.drop_cap.is_none()
        && b.drop_cap.is_none()
        && a.w == b.w
        && a.h == b.h
        && a.h_space == b.h_space
        && a.v_space == b.v_space
        && a.wrap == b.wrap
        && a.x == b.x
        && a.y == b.y
        && a.x_align == b.x_align
        && a.y_align == b.y_align
}

/// Groups contiguous paragraph indices that share coalescable `<w:framePr>` definitions.
pub fn group_coalesced_frame_paragraphs(
    paragraphs: &[(usize, Option<&FrameProps>)],
) -> Vec<(Vec<usize>, FrameProps)> {
    let mut groups: Vec<(Vec<usize>, FrameProps)> = Vec::new();
    for &(idx, fp_opt) in paragraphs {
        let fp = match fp_opt {
            Some(f) if f.drop_cap.is_none() => f,
            _ => continue,
        };
        let merge_with_last = groups
            .last()
            .map(|(indices, last_fp)| {
                indices.last().copied() == Some(idx.saturating_sub(1))
                    && frames_should_coalesce(last_fp, fp)
            })
            .unwrap_or(false);
        if merge_with_last {
            if let Some((indices, _)) = groups.last_mut() {
                indices.push(idx);
            }
        } else {
            groups.push((vec![idx], fp.clone()));
        }
    }
    groups
}

/// Resolves the absolute page bounding box and padded text-exclusion rectangle for a
/// `<w:framePr>` positioned frame given its measured content dimensions.
#[allow(clippy::too_many_arguments)]
pub fn resolve_text_frame_geometry(
    fp: &FrameProps,
    sect: &SectPr,
    col_left: Twip,
    col_width: Twip,
    anchor_y: Twip,
    measured_content_w: Twip,
    measured_content_h: Twip,
    paragraph_indices: Vec<usize>,
) -> ResolvedTextFrame {
    let w =
        fp.w.filter(|v| v.0 > 0)
            .unwrap_or(measured_content_w.max(Twip(720)));
    let h = resolve_frame_height(fp, measured_content_h);
    let x = resolve_frame_axis_pos(fp.x_align.as_deref(), fp.x, col_left, col_width, w);
    let avail_h = Twip((sect.page_height.0 - sect.margin_bottom.0 - anchor_y.0).max(240));
    let y = resolve_frame_axis_pos(fp.y_align.as_deref(), fp.y, anchor_y, avail_h, h);
    let (h_pad, v_pad) = (
        fp.h_space.unwrap_or(Twip(180)),
        fp.v_space.unwrap_or(Twip::ZERO),
    );
    let bounds = AabbTwip::from_xywh(x, y, w, h);
    let padded_exclusion = AabbTwip {
        min_x: Twip(bounds.min_x.0 - h_pad.0),
        min_y: Twip(bounds.min_y.0 - v_pad.0),
        max_x: Twip(bounds.max_x.0 + h_pad.0),
        max_y: Twip(bounds.max_y.0 + v_pad.0),
    };
    ResolvedTextFrame {
        bounds,
        padded_exclusion,
        wrap: FrameWrapKind::from_ooxml(fp.wrap.as_deref()),
        paragraph_indices,
    }
}

fn resolve_frame_height(fp: &FrameProps, measured_h: Twip) -> Twip {
    match fp.h {
        Some(ah) if ah.0 > 0 => Twip(measured_h.0.max(ah.0)),
        _ => measured_h.max(Twip(240)),
    }
}

fn resolve_frame_axis_pos(
    align: Option<&str>,
    offset: Option<Twip>,
    ref_start: Twip,
    ref_span: Twip,
    size: Twip,
) -> Twip {
    match align {
        Some("left" | "inside" | "top" | "inline") => ref_start,
        Some("center") => Twip(ref_start.0 + (ref_span.0 - size.0) / 2),
        Some("right" | "outside" | "bottom") => Twip(ref_start.0 + ref_span.0 - size.0),
        _ => Twip(ref_start.0 + offset.unwrap_or(Twip::ZERO).0),
    }
}

/// Checks whether a paragraph carries a non-drop-cap positioned `<w:framePr>`.
pub fn is_positioned_text_frame(para: &Paragraph) -> bool {
    para.props
        .frame_pr
        .as_ref()
        .map(|f| {
            f.drop_cap.is_none()
                && (f.w.is_some() || f.x.is_some() || f.y.is_some() || f.x_align.is_some())
        })
        .unwrap_or(false)
}

/// Computes the horizontal body corridor remaining beside a resolved text frame for a given Y band.
pub fn compute_frame_side_corridor(
    col_left: Twip,
    col_width: Twip,
    line_y: Twip,
    line_h: Twip,
    frame: &ResolvedTextFrame,
) -> Option<(Twip, Twip)> {
    if frame.wrap == FrameWrapKind::None {
        return Some((col_left, col_width));
    }
    let y0 = line_y.0;
    let y1 = line_y.0 + line_h.0.max(1);
    let ex = frame.padded_exclusion;
    if y1 <= ex.min_y.0 || y0 >= ex.max_y.0 {
        return Some((col_left, col_width));
    }
    if frame.wrap == FrameWrapKind::NotBeside {
        return None;
    }
    let col_right = col_left.0 + col_width.0;
    let left_span = (ex.min_x.0 - col_left.0).max(0);
    let right_span = (col_right - ex.max_x.0).max(0);
    if left_span >= right_span && left_span >= 360 {
        Some((col_left, Twip(left_span)))
    } else if right_span >= 360 {
        Some((ex.max_x, Twip(right_span)))
    } else {
        None
    }
}
