// SPDX-License-Identifier: MIT OR Apache-2.0
//! Floating drawing anchor positioning (`positionH`/`positionV`), z-order sorting,
//! non-overlapping collision solver, and scanline wrap-polygon exclusion zone algebra.

use docx4_model::{DrawingHAlign, DrawingSpec, DrawingWrapMode, SectPr};
use docx4_units::{AabbTwip, ScanlineIntervalSet, Twip};

use crate::drawing_anchor_flow::{
    available_horizontal_bands, resolve_non_overlapping_anchor_y, AnchorWrapKind,
    PlacedAnchorObstacle,
};
use crate::wrap_polygon::{
    available_text_segments_around_obstacle, polygon_band_horizontal_span, WrapPolygon21600,
    WrapSidePolicy,
};

/// Horizontal reference frame for OOXML `<wp:positionH relativeFrom="...">`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HRelativeFrom {
    Page,
    Margin,
    #[default]
    Column,
    Character,
    LeftMargin,
    RightMargin,
    InsideMargin,
    OutsideMargin,
}

impl HRelativeFrom {
    /// Parses OOXML `relativeFrom` string into `HRelativeFrom`.
    pub fn from_ooxml(s: &str) -> Self {
        match s {
            "page" => Self::Page,
            "margin" => Self::Margin,
            "character" => Self::Character,
            "leftMargin" => Self::LeftMargin,
            "rightMargin" => Self::RightMargin,
            "insideMargin" => Self::InsideMargin,
            "outsideMargin" => Self::OutsideMargin,
            _ => Self::Column,
        }
    }
}

/// Vertical reference frame for OOXML `<wp:positionV relativeFrom="...">`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VRelativeFrom {
    Page,
    Margin,
    #[default]
    Paragraph,
    Line,
    TopMargin,
    BottomMargin,
}

impl VRelativeFrom {
    /// Parses OOXML `relativeFrom` string into `VRelativeFrom`.
    pub fn from_ooxml(s: &str) -> Self {
        match s {
            "page" => Self::Page,
            "margin" => Self::Margin,
            "line" => Self::Line,
            "topMargin" => Self::TopMargin,
            "bottomMargin" => Self::BottomMargin,
            _ => Self::Paragraph,
        }
    }
}

/// Resolved floating anchor geometry stored on a page for line-wrapping exclusion and z-ordering.
#[derive(Debug, Clone)]
pub struct ResolvedFloatingAnchor {
    pub x: Twip,
    pub y: Twip,
    pub width: Twip,
    pub height: Twip,
    pub dist_top: Twip,
    pub dist_bottom: Twip,
    pub dist_left: Twip,
    pub dist_right: Twip,
    pub wrap_mode: DrawingWrapMode,
    pub wrap_side: WrapSidePolicy,
    pub behind_doc: bool,
    pub allow_overlap: bool,
    pub relative_height: u32,
    pub wrap_polygon: Option<WrapPolygon21600>,
}

impl ResolvedFloatingAnchor {
    /// Returns the outer bounding box including text-wrap distance margins.
    #[inline]
    pub(crate) fn padded_bounds(&self) -> AabbTwip {
        AabbTwip {
            min_x: Twip(self.x.0 - self.dist_left.0),
            min_y: Twip(self.y.0 - self.dist_top.0),
            max_x: Twip(self.x.0 + self.width.0 + self.dist_right.0),
            max_y: Twip(self.y.0 + self.height.0 + self.dist_bottom.0),
        }
    }

    /// Converts this anchor to a `PlacedAnchorObstacle` for `drawing_anchor_flow` queries.
    pub(crate) fn to_flow_obstacle(&self) -> PlacedAnchorObstacle {
        let wrap = match self.wrap_mode {
            DrawingWrapMode::WrapNone | DrawingWrapMode::Inline => AnchorWrapKind::None,
            DrawingWrapMode::WrapTopAndBottom => AnchorWrapKind::TopAndBottom,
            DrawingWrapMode::WrapSquare => AnchorWrapKind::Square,
            DrawingWrapMode::WrapTight => AnchorWrapKind::Tight,
        };
        PlacedAnchorObstacle {
            x0_twip: self.x.0,
            y0_twip: self.y.0,
            x1_twip: self.x.0 + self.width.0,
            y1_twip: self.y.0 + self.height.0,
            pad_x_twip: self.dist_left.0.max(self.dist_right.0),
            pad_y_twip: self.dist_top.0.max(self.dist_bottom.0),
            wrap,
            allow_overlap: self.allow_overlap,
        }
    }
}

/// Computes the exact `(x, y)` coordinates of a floating `DrawingSpec` respecting reference frame,
/// alignment, page margins, and non-overlapping anchor collision avoidance.
#[allow(clippy::too_many_arguments)]
pub fn resolve_floating_anchor_placement(
    spec: &DrawingSpec,
    sect: &SectPr,
    col_left: Twip,
    col_width: Twip,
    para_y: Twip,
    page_is_even: bool,
    existing: &[ResolvedFloatingAnchor],
) -> ResolvedFloatingAnchor {
    let clamped_x = compute_anchor_x(spec, sect, col_left, col_width, page_is_even);
    let base_y = compute_anchor_base_y(spec, sect, para_y);
    let obstacles: Vec<PlacedAnchorObstacle> =
        existing.iter().map(|a| a.to_flow_obstacle()).collect();
    let allow_overlap = spec.wrap_mode == DrawingWrapMode::WrapNone;
    let resolved_y = resolve_non_overlapping_anchor_y(
        base_y.0,
        spec.height_twip.0,
        clamped_x.0,
        clamped_x.0 + spec.width_twip.0,
        allow_overlap,
        &obstacles,
    );
    let wrap_polygon =
        (spec.wrap_mode == DrawingWrapMode::WrapTight).then(|| synthesize_tight_wrap_polygon(spec));
    ResolvedFloatingAnchor {
        x: clamped_x,
        y: Twip(resolved_y),
        width: spec.width_twip,
        height: spec.height_twip,
        dist_top: spec.dist_top,
        dist_bottom: spec.dist_bottom,
        dist_left: spec.dist_left,
        dist_right: spec.dist_right,
        wrap_mode: spec.wrap_mode,
        wrap_side: WrapSidePolicy::BothSides,
        behind_doc: spec.behind_doc,
        allow_overlap,
        relative_height: 0,
        wrap_polygon,
    }
}

fn compute_anchor_x(
    spec: &DrawingSpec,
    sect: &SectPr,
    col_left: Twip,
    col_width: Twip,
    page_is_even: bool,
) -> Twip {
    let h_rel = if spec.h_rel_page {
        HRelativeFrom::Page
    } else {
        HRelativeFrom::Column
    };
    let (ref_x, ref_w) = resolve_h_reference_span(h_rel, sect, col_left, col_width, page_is_even);
    let x_twip = match spec.h_align {
        DrawingHAlign::Left => ref_x,
        DrawingHAlign::Center => Twip(ref_x.0 + (ref_w.0 - spec.width_twip.0) / 2),
        DrawingHAlign::Right => Twip(ref_x.0 + ref_w.0 - spec.width_twip.0),
        DrawingHAlign::Offset(off) => Twip(ref_x.0 + off.0),
    };
    Twip(
        x_twip
            .0
            .clamp(0, (sect.page_width.0 - spec.width_twip.0).max(0)),
    )
}

fn compute_anchor_base_y(spec: &DrawingSpec, sect: &SectPr, para_y: Twip) -> Twip {
    let v_rel = if spec.v_rel_page {
        VRelativeFrom::Page
    } else {
        VRelativeFrom::Paragraph
    };
    match v_rel {
        VRelativeFrom::Page | VRelativeFrom::TopMargin => spec.v_offset_twip,
        VRelativeFrom::Margin => Twip(sect.margin_top.0 + spec.v_offset_twip.0),
        VRelativeFrom::BottomMargin => {
            Twip((sect.page_height.0 - sect.margin_bottom.0 + spec.v_offset_twip.0).max(0))
        }
        VRelativeFrom::Paragraph | VRelativeFrom::Line => Twip(para_y.0 + spec.v_offset_twip.0),
    }
}

/// Computes available horizontal text corridors for a line band `[line_y, line_y + line_h]`
/// inside `[col_left, col_left + col_width]` after subtracting all active floating anchors
/// (including `WrapPolygon21600` tight contours and `WrapTopAndBottom` full exclusions).
pub fn compute_line_text_corridors(
    col_left: Twip,
    col_width: Twip,
    line_y: Twip,
    line_h: Twip,
    anchors: &[ResolvedFloatingAnchor],
) -> Vec<(Twip, Twip)> {
    let col_right = Twip(col_left.0 + col_width.0);
    if anchors.is_empty() {
        return vec![(col_left, col_width)];
    }
    let mut interval_set = ScanlineIntervalSet::single(col_left, col_right);
    let (band_y0, band_y1) = (line_y.0, line_y.0 + line_h.0.max(1));
    for anc in anchors {
        if !subtract_anchor_from_band(
            &mut interval_set,
            anc,
            col_left,
            col_right,
            band_y0,
            band_y1,
        ) {
            return Vec::new();
        }
    }
    collect_surviving_corridors(
        &interval_set,
        col_left,
        col_right,
        band_y0,
        band_y1,
        anchors,
    )
}

fn subtract_anchor_from_band(
    interval_set: &mut ScanlineIntervalSet,
    anc: &ResolvedFloatingAnchor,
    col_left: Twip,
    col_right: Twip,
    band_y0: i32,
    band_y1: i32,
) -> bool {
    if anc.wrap_mode == DrawingWrapMode::WrapNone || anc.wrap_mode == DrawingWrapMode::Inline {
        return true;
    }
    let pb = anc.padded_bounds();
    if band_y1 <= pb.min_y.0 || band_y0 >= pb.max_y.0 {
        return true;
    }
    if anc.wrap_mode == DrawingWrapMode::WrapTopAndBottom {
        return false;
    }
    if let Some(poly) = &anc.wrap_polygon {
        let box_aabb = AabbTwip::from_xywh(anc.x, anc.y, anc.width, anc.height);
        let page_pts = poly.to_page_twips(box_aabb);
        if let Some((px0, px1)) = polygon_band_horizontal_span(
            &page_pts,
            Twip(band_y0),
            Twip(band_y1),
            anc.dist_left,
            anc.dist_right,
        ) {
            let segs = available_text_segments_around_obstacle(
                col_left,
                col_right,
                px0,
                px1,
                anc.wrap_side,
                Twip(180),
            );
            apply_allowed_segments(interval_set, col_left, col_right, &segs);
            return true;
        }
    }
    interval_set.subtract(pb.min_x, pb.max_x);
    true
}

fn collect_surviving_corridors(
    interval_set: &ScanlineIntervalSet,
    col_left: Twip,
    col_right: Twip,
    band_y0: i32,
    band_y1: i32,
    anchors: &[ResolvedFloatingAnchor],
) -> Vec<(Twip, Twip)> {
    let mut out: Vec<(Twip, Twip)> = interval_set
        .spans()
        .iter()
        .filter(|&&(s, e)| e.0 - s.0 >= 180)
        .map(|&(s, e)| (s, Twip(e.0 - s.0)))
        .collect();
    if out.is_empty() {
        let obs: Vec<PlacedAnchorObstacle> = anchors.iter().map(|a| a.to_flow_obstacle()).collect();
        for (s, e) in available_horizontal_bands(col_left.0, col_right.0, band_y0, band_y1, &obs) {
            if e - s >= 180 {
                out.push((Twip(s), Twip(e - s)));
            }
        }
    }
    out
}

/// Selects the widest available horizontal text segment for a line band, returning `None`
/// if the band is fully blocked (e.g., by a `WrapTopAndBottom` or full-width anchor).
pub fn select_best_line_corridor(
    col_left: Twip,
    col_width: Twip,
    line_y: Twip,
    line_h: Twip,
    anchors: &[ResolvedFloatingAnchor],
) -> Option<(Twip, Twip)> {
    let corridors = compute_line_text_corridors(col_left, col_width, line_y, line_h, anchors);
    corridors.into_iter().max_by_key(|(_, w)| w.0)
}

/// Finds the earliest vertical position `>= start_y` where a line of height `line_h` has
/// at least `min_width_twip` of unblocked horizontal corridor, stopping at `limit_y`.
pub fn advance_past_blocking_anchors(
    col_left: Twip,
    col_width: Twip,
    start_y: Twip,
    line_h: Twip,
    limit_y: Twip,
    min_width_twip: Twip,
    anchors: &[ResolvedFloatingAnchor],
) -> Twip {
    let mut y = start_y;
    for _ in 0..64 {
        if y.0 >= limit_y.0 {
            return y;
        }
        if let Some((_, w)) = select_best_line_corridor(col_left, col_width, y, line_h, anchors) {
            if w.0 >= min_width_twip.0 {
                return y;
            }
        }
        let next_y = next_anchor_bottom_after(y, line_h, anchors).unwrap_or(Twip(y.0 + 120));
        y = Twip(next_y.0.max(y.0 + 40));
    }
    y
}

fn next_anchor_bottom_after(
    line_y: Twip,
    line_h: Twip,
    anchors: &[ResolvedFloatingAnchor],
) -> Option<Twip> {
    let band_y1 = line_y.0 + line_h.0.max(1);
    anchors
        .iter()
        .filter(|a| {
            a.wrap_mode != DrawingWrapMode::WrapNone && a.wrap_mode != DrawingWrapMode::Inline
        })
        .filter_map(|a| {
            let pb = a.padded_bounds();
            if pb.min_y.0 < band_y1 && pb.max_y.0 > line_y.0 {
                Some(pb.max_y)
            } else {
                None
            }
        })
        .min_by_key(|t| t.0)
}

fn resolve_h_reference_span(
    h_rel: HRelativeFrom,
    sect: &SectPr,
    col_left: Twip,
    col_width: Twip,
    page_is_even: bool,
) -> (Twip, Twip) {
    match h_rel {
        HRelativeFrom::Page => (Twip::ZERO, sect.page_width),
        HRelativeFrom::Margin => (
            sect.margin_left,
            Twip((sect.page_width.0 - sect.margin_left.0 - sect.margin_right.0).max(720)),
        ),
        HRelativeFrom::LeftMargin => (Twip::ZERO, sect.margin_left.max(Twip(120))),
        HRelativeFrom::RightMargin => (
            Twip((sect.page_width.0 - sect.margin_right.0).max(0)),
            sect.margin_right.max(Twip(120)),
        ),
        HRelativeFrom::InsideMargin => {
            if page_is_even {
                (
                    Twip((sect.page_width.0 - sect.margin_right.0).max(0)),
                    sect.margin_right.max(Twip(120)),
                )
            } else {
                (Twip::ZERO, sect.margin_left.max(Twip(120)))
            }
        }
        HRelativeFrom::OutsideMargin => {
            if page_is_even {
                (Twip::ZERO, sect.margin_left.max(Twip(120)))
            } else {
                (
                    Twip((sect.page_width.0 - sect.margin_right.0).max(0)),
                    sect.margin_right.max(Twip(120)),
                )
            }
        }
        HRelativeFrom::Column | HRelativeFrom::Character => (col_left, col_width),
    }
}

fn synthesize_tight_wrap_polygon(spec: &DrawingSpec) -> WrapPolygon21600 {
    if spec.shape_fill_hex.is_some() && spec.embed_rel_id.is_none() {
        WrapPolygon21600 {
            vertices: vec![
                (10_800, 0),
                (21_600, 5_400),
                (21_600, 16_200),
                (10_800, 21_600),
                (0, 16_200),
                (0, 5_400),
            ],
        }
    } else {
        WrapPolygon21600::unit_square()
    }
}

fn apply_allowed_segments(
    set: &mut ScanlineIntervalSet,
    col_left: Twip,
    col_right: Twip,
    allowed: &[(Twip, Twip)],
) {
    if allowed.is_empty() {
        set.subtract(col_left, col_right);
        return;
    }
    let mut cursor = col_left.0;
    for &(seg_l, seg_r) in allowed {
        if seg_l.0 > cursor {
            set.subtract(Twip(cursor), seg_l);
        }
        cursor = cursor.max(seg_r.0);
    }
    if cursor < col_right.0 {
        set.subtract(Twip(cursor), col_right);
    }
}
