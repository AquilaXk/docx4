// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clean-room DrawingML (`wps:wsp`, `wpg:wgp`, `a:prstGeom`, `a:custGeom`, `wps:txbx`) vector
//! geometry parser, hierarchical Q16 2D affine group transformer, rotated connector/arrowhead
//! tessellator, rich textbox extractor, and 8x8 `u64` bitboard-accelerated 2D vector hit-tester.

#![forbid(unsafe_code)]

pub mod connector_routing;
pub mod formula_vm;
pub mod paint_effects;
pub mod preset_geometry;
pub mod smartart_layouts;

pub use connector_routing::{
    apply_line_ends_and_trim, build_single_arrowhead, route_orthogonal_avoiding_obstacles,
    tessellate_connector_topology, trim_polyline_end, trim_polyline_start, ConnectorPort,
    ConnectorTopology, PortSide,
};
pub use formula_vm::{
    append_ooxml_arc, apply_guide_op, eval_adjust_handles_from_xml, eval_connection_sites_from_xml,
    eval_text_rect_from_xml, evaluate_cust_geom_with_vm, parse_formula_paths_xml,
    parse_guide_formula, parse_guide_list_xml, parse_guide_operand, resolve_builtin_var,
    tessellate_formula_subpath, FormulaAdjustHandle, FormulaConnectionSite, FormulaEnv,
    FormulaPathCmd, FormulaSubPath, FormulaTextRect, GuideDef, GuideOp, GuideOperand,
    OOXML_CIRCLE_UNITS,
};
pub use paint_effects::{
    apply_color_transform, blend_rgba_over_white, hsl_to_rgb, parse_color_with_transforms,
    parse_effect_list_xml, parse_scene_3d_metadata, project_glow_contours,
    project_outer_shadow_contour, project_reflection_contour, rgb_to_hsl, BevelSpec,
    ColorTransform, EffectListSpec, GlowEffectSpec, GradientFill, GradientKind, GradientStop,
    InnerShadowSpec, OuterShadowSpec, PatternFill, PatternPreset, ReflectionSpec, RgbaColor,
    Scene3DMetadata,
};
pub use preset_geometry::{
    eval_regular_polygon, eval_star, tessellate_extended_preset, ExtendedPresetKind,
};
pub use smartart_layouts::{
    compile_smartart_diagram, detect_smartart_layout_kind, layout_basic_block_list,
    layout_chevron_process, layout_cycle, layout_funnel, layout_hierarchy_org_chart, layout_matrix,
    layout_pyramid, layout_timeline, layout_venn, parse_smartart_tree_from_data_model,
    SmartArtDiagramModel, SmartArtLayoutKind, SmartArtNode, SMARTART_PALETTE,
};

use docx4_units::{
    sin_cos_ooxml_60k_q16, AabbTwip, Affine2D, BlockSummaryMask, DashPatternBits, Emu, PointTwip,
    Twip,
};
use docx4_xml::{XmlElement, XmlNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetGeomKind {
    Rect,
    RoundRect,
    Ellipse,
    Diamond,
    Triangle,
    RightTriangle,
    Parallelogram,
    Hexagon,
    Chevron,
    RightArrow,
    LeftArrow,
    UpArrow,
    DownArrow,
    LeftRightArrow,
    UpDownArrow,
    BentArrow,
    NotchedRightArrow,
    FlowChartProcess,
    FlowChartDecision,
    FlowChartTerminator,
    FlowChartData,
    WedgeRectCallout,
    Line,
    StraightConnector1,
    BentConnector3,
    Connector(ConnectorTopology),
    Extended(ExtendedPresetKind),
}

impl PresetGeomKind {
    pub fn from_prst_str(s: &str) -> Self {
        match s {
            "roundRect" | "snipRoundRect" => Self::RoundRect,
            "ellipse" | "flowChartConnector" => Self::Ellipse,
            "diamond" => Self::Diamond,
            "triangle" => Self::Triangle,
            "rtTriangle" => Self::RightTriangle,
            "parallelogram" => Self::Parallelogram,
            "hexagon" => Self::Hexagon,
            "chevron" | "homePlate" => Self::Chevron,
            "rightArrow" => Self::RightArrow,
            "leftArrow" => Self::LeftArrow,
            "upArrow" => Self::UpArrow,
            "downArrow" => Self::DownArrow,
            "leftRightArrow" => Self::LeftRightArrow,
            "upDownArrow" => Self::UpDownArrow,
            "bentArrow" => Self::BentArrow,
            "notchedRightArrow" => Self::NotchedRightArrow,
            "flowChartProcess" => Self::FlowChartProcess,
            "flowChartDecision" => Self::FlowChartDecision,
            "flowChartTerminator" => Self::FlowChartTerminator,
            "flowChartData" => Self::FlowChartData,
            "wedgeRectCallout" | "callout1" | "borderCallout1" => Self::WedgeRectCallout,
            "line" => Self::Line,
            "straightConnector1" => Self::StraightConnector1,
            "bentConnector3" => Self::BentConnector3,
            other => {
                if let Some(topo) = ConnectorTopology::from_prst_name(other) {
                    Self::Connector(topo)
                } else if let Some(ext) = ExtendedPresetKind::from_prst_name(other) {
                    Self::Extended(ext)
                } else {
                    Self::Rect
                }
            }
        }
    }

    #[inline]
    pub const fn is_open_connector(self) -> bool {
        matches!(
            self,
            Self::Line | Self::StraightConnector1 | Self::BentConnector3 | Self::Connector(_)
        )
    }

    #[inline]
    pub const fn is_arrow_shape(self) -> bool {
        matches!(
            self,
            Self::RightArrow
                | Self::LeftArrow
                | Self::UpArrow
                | Self::DownArrow
                | Self::LeftRightArrow
                | Self::UpDownArrow
                | Self::BentArrow
                | Self::NotchedRightArrow
                | Self::Chevron
                | Self::Extended(
                    ExtendedPresetKind::CurvedRightArrow
                        | ExtendedPresetKind::CurvedLeftArrow
                        | ExtendedPresetKind::CurvedUpArrow
                        | ExtendedPresetKind::CurvedDownArrow
                        | ExtendedPresetKind::CircularArrow
                        | ExtendedPresetKind::UturnArrow
                        | ExtendedPresetKind::QuadArrow
                        | ExtendedPresetKind::StripedRightArrow
                )
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowHeadKind {
    None,
    Triangle,
    Stealth,
    Diamond,
    Oval,
    OpenArrow,
}

impl ArrowHeadKind {
    pub fn from_ooxml(val: &str) -> Self {
        match val {
            "triangle" => Self::Triangle,
            "stealth" => Self::Stealth,
            "diamond" => Self::Diamond,
            "oval" => Self::Oval,
            "arrow" => Self::OpenArrow,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowEndSize {
    Small,
    Medium,
    Large,
}

impl ArrowEndSize {
    pub fn from_ooxml(val: Option<&str>) -> Self {
        match val {
            Some("sm") => Self::Small,
            Some("lg") => Self::Large,
            _ => Self::Medium,
        }
    }

    pub const fn multiplier_q8(self) -> i32 {
        match self {
            Self::Small => 192,  // 0.75x
            Self::Medium => 256, // 1.00x
            Self::Large => 358,  // 1.40x
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrowEndSpec {
    pub kind: ArrowHeadKind,
    pub width_size: ArrowEndSize,
    pub len_size: ArrowEndSize,
}

impl Default for ArrowEndSpec {
    fn default() -> Self {
        Self {
            kind: ArrowHeadKind::None,
            width_size: ArrowEndSize::Medium,
            len_size: ArrowEndSize::Medium,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrokeStyleSpec {
    pub color_hex: String,
    pub width_twip: Twip,
    pub dash: DashPatternBits,
    pub head_end: ArrowEndSpec,
    pub tail_end: ArrowEndSpec,
}

impl Default for StrokeStyleSpec {
    fn default() -> Self {
        Self {
            color_hex: "1E293B".to_string(),
            width_twip: Twip(20),
            dash: DashPatternBits::SOLID,
            head_end: ArrowEndSpec::default(),
            tail_end: ArrowEndSpec::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextboxVAnchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextboxPayload {
    pub inset_left: Twip,
    pub inset_top: Twip,
    pub inset_right: Twip,
    pub inset_bottom: Twip,
    pub v_anchor: TextboxVAnchor,
    pub wrap_text: bool,
    pub paragraph_elements: Vec<XmlElement>,
}

impl Default for TextboxPayload {
    fn default() -> Self {
        Self {
            inset_left: Twip(144),
            inset_top: Twip(72),
            inset_right: Twip(144),
            inset_bottom: Twip(72),
            v_anchor: TextboxVAnchor::Top,
            wrap_text: true,
            paragraph_elements: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomPathCmd {
    MoveTo(i64, i64),
    LineTo(i64, i64),
    QuadBezTo {
        cx: i64,
        cy: i64,
        x: i64,
        y: i64,
    },
    CubicBezTo {
        c1x: i64,
        c1y: i64,
        c2x: i64,
        c2y: i64,
        x: i64,
        y: i64,
    },
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomSubPath {
    pub coord_w: i64,
    pub coord_h: i64,
    pub stroke: bool,
    pub fill: bool,
    pub cmds: Vec<CustomPathCmd>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeGeometry {
    Preset {
        kind: PresetGeomKind,
        adjustments: Vec<(String, i32)>, // in 1/100,000 units
    },
    Custom {
        paths: Vec<CustomSubPath>,
    },
}

/// Closed filled/stroked polygon contour or open polyline in scene-local Twip coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TessellatedContour {
    pub points: Vec<PointTwip>,
    pub closed: bool,
    pub fill_hex: Option<String>,
    pub stroke: Option<(String, Twip, DashPatternBits)>,
}

/// Flattened vector shape node in painter's z-order after resolving nested `wpg:wgp` group transforms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlattenedShape {
    pub shape_id: u16,
    pub doc_pr_name: String,
    pub group_depth: u8,
    pub bounds: AabbTwip,
    pub grid_mask64: u64,
    pub contours: Vec<TessellatedContour>,
    pub arrowhead_polygons: Vec<(Vec<PointTwip>, String)>,
    pub open_arrow_strokes: Vec<(Vec<PointTwip>, String, Twip)>,
    pub textbox_rect: Option<AabbTwip>,
    pub textbox: Option<TextboxPayload>,
}

/// Complete DrawingML vector scene extracted from a `<w:drawing>` element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingScene {
    pub extent_width: Twip,
    pub extent_height: Twip,
    pub domain_bounds: AabbTwip,
    pub summary_flags: u32,
    pub shapes: Vec<FlattenedShape>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeHitResult {
    pub shape_index: usize,
    pub shape_id: u16,
    pub shape_name: String,
    pub group_depth: u8,
    pub in_textbox_area: bool,
    pub distance_twip: i32,
}

impl DrawingScene {
    /// Bitboard-filtered (`grid_mask64`) topmost painter-order 2D vector hit-test in scene-local Twips.
    pub fn hit_test_local(&self, local_pt: PointTwip) -> Option<ShapeHitResult> {
        let pt_bit = AabbTwip::point_bit_8x8(local_pt, self.domain_bounds);
        for (idx, sh) in self.shapes.iter().enumerate().rev() {
            if pt_bit != 0 && (sh.grid_mask64 & pt_bit) == 0 {
                continue;
            }
            if !sh.bounds.inflate(Twip(90)).contains(local_pt) {
                continue;
            }
            let in_txbx = sh
                .textbox_rect
                .map(|r| r.contains(local_pt))
                .unwrap_or(false);

            for (poly, _) in &sh.arrowhead_polygons {
                if point_in_polygon_nonzero(local_pt, poly) {
                    return Some(ShapeHitResult {
                        shape_index: idx,
                        shape_id: sh.shape_id,
                        shape_name: sh.doc_pr_name.clone(),
                        group_depth: sh.group_depth,
                        in_textbox_area: in_txbx,
                        distance_twip: 0,
                    });
                }
            }

            for contour in &sh.contours {
                if contour.closed {
                    if contour.fill_hex.is_some()
                        && point_in_polygon_nonzero(local_pt, &contour.points)
                    {
                        return Some(ShapeHitResult {
                            shape_index: idx,
                            shape_id: sh.shape_id,
                            shape_name: sh.doc_pr_name.clone(),
                            group_depth: sh.group_depth,
                            in_textbox_area: in_txbx,
                            distance_twip: 0,
                        });
                    }
                    if let Some((_, sw, _)) = &contour.stroke {
                        let tol = (sw.0 / 2).max(48);
                        let d = min_dist_to_polyline(local_pt, &contour.points, true);
                        if d <= tol {
                            return Some(ShapeHitResult {
                                shape_index: idx,
                                shape_id: sh.shape_id,
                                shape_name: sh.doc_pr_name.clone(),
                                group_depth: sh.group_depth,
                                in_textbox_area: in_txbx,
                                distance_twip: d,
                            });
                        }
                    }
                } else {
                    let tol = contour
                        .stroke
                        .as_ref()
                        .map(|(_, sw, _)| (sw.0 / 2).max(60))
                        .unwrap_or(60);
                    let d = min_dist_to_polyline(local_pt, &contour.points, false);
                    if d <= tol {
                        return Some(ShapeHitResult {
                            shape_index: idx,
                            shape_id: sh.shape_id,
                            shape_name: sh.doc_pr_name.clone(),
                            group_depth: sh.group_depth,
                            in_textbox_area: in_txbx,
                            distance_twip: d,
                        });
                    }
                }
            }
        }
        None
    }
}

/// Compiles a `<w:drawing>` or `<mc:AlternateContent>` into a flattened `DrawingScene`.
pub fn compile_drawing_scene(el: &XmlElement) -> Option<DrawingScene> {
    parse_drawing_scene(el)
}

/// Parses a `<w:drawing>` or `<mc:AlternateContent>` into a `DrawingScene` when it contains
/// vector shapes (`wps:wsp`), hierarchical groups (`wpg:wgp`), custom paths (`a:custGeom`), or textboxes.
pub fn parse_drawing_scene(el: &XmlElement) -> Option<DrawingScene> {
    if el.qname == "mc:AlternateContent" {
        for c in el.child_elements() {
            if c.local_name() == "Choice" {
                for sub in c.child_elements() {
                    if let Some(sc) = parse_drawing_scene(sub) {
                        return Some(sc);
                    }
                }
            }
        }
        for c in el.child_elements() {
            if c.local_name() == "Fallback" {
                for sub in c.child_elements() {
                    if let Some(sc) = parse_drawing_scene(sub) {
                        return Some(sc);
                    }
                }
            }
        }
        return None;
    }
    if el.local_name() != "drawing" {
        return None;
    }
    let container = el
        .child_elements()
        .find(|c| c.local_name() == "inline" || c.local_name() == "anchor")?;

    let mut extent_w = Twip(2400);
    let mut extent_h = Twip(1440);
    for c in container.child_elements() {
        if c.local_name() == "extent" {
            if let Some(cx) = c.attr("cx").and_then(|v| v.parse::<i64>().ok()) {
                extent_w = Emu(cx).round_to_twip().max(Twip(20));
            }
            if let Some(cy) = c.attr("cy").and_then(|v| v.parse::<i64>().ok()) {
                extent_h = Emu(cy).round_to_twip().max(Twip(20));
            }
        }
    }

    let graphic = container
        .child_elements()
        .find(|c| c.local_name() == "graphic")?;
    let gdata = graphic
        .child_elements()
        .find(|c| c.local_name() == "graphicData")?;

    let mut shapes = Vec::new();
    let mut flags = BlockSummaryMask::HAS_DRAWING;
    let mut next_id: u16 = 1;

    for root_child in gdata.child_elements() {
        match root_child.local_name() {
            "wgp" | "grpSp" => {
                flags |= BlockSummaryMask::HAS_GROUP_SHAPE;
                collect_group_node(
                    root_child,
                    Affine2D::IDENTITY,
                    Some((extent_w, extent_h)),
                    1,
                    &mut next_id,
                    &mut flags,
                    &mut shapes,
                );
            }
            "wsp" | "sp" | "cxnSp" => {
                collect_single_shape(
                    root_child,
                    Affine2D::IDENTITY,
                    Some((extent_w, extent_h)),
                    0,
                    &mut next_id,
                    &mut flags,
                    &mut shapes,
                );
            }
            _ => {}
        }
    }

    if shapes.is_empty() {
        return None;
    }

    let mut domain = AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, extent_w, extent_h);
    for s in &shapes {
        domain.expand_point(PointTwip {
            x: s.bounds.min_x,
            y: s.bounds.min_y,
        });
        domain.expand_point(PointTwip {
            x: s.bounds.max_x,
            y: s.bounds.max_y,
        });
    }
    let padded_domain = domain.inflate(Twip(40));
    for s in &mut shapes {
        s.grid_mask64 = s.bounds.inflate(Twip(90)).occupancy_mask_8x8(padded_domain);
    }

    Some(DrawingScene {
        extent_width: extent_w,
        extent_height: extent_h,
        domain_bounds: padded_domain,
        summary_flags: flags,
        shapes,
    })
}

fn collect_group_node(
    grp_el: &XmlElement,
    parent_xfrm: Affine2D,
    root_extent_override: Option<(Twip, Twip)>,
    depth: u8,
    next_id: &mut u16,
    flags: &mut u32,
    out: &mut Vec<FlattenedShape>,
) {
    let mut off_x = Twip::ZERO;
    let mut off_y = Twip::ZERO;
    let mut ext_w = root_extent_override.map(|(w, _)| w).unwrap_or(Twip(2400));
    let mut ext_h = root_extent_override.map(|(_, h)| h).unwrap_or(Twip(1440));
    let mut ch_off_x = Twip::ZERO;
    let mut ch_off_y = Twip::ZERO;
    let mut ch_ext_w = ext_w;
    let mut ch_ext_h = ext_h;
    let mut rot_60k = 0i64;
    let mut flip_h = false;
    let mut flip_v = false;

    if let Some(gsp_pr) = grp_el
        .child_elements()
        .find(|c| c.local_name() == "grpSpPr")
    {
        if let Some(xf) = gsp_pr.child_elements().find(|c| c.local_name() == "xfrm") {
            rot_60k = xf
                .attr("rot")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0);
            flip_h = matches!(xf.attr("flipH"), Some("1" | "true"));
            flip_v = matches!(xf.attr("flipV"), Some("1" | "true"));
            for xc in xf.child_elements() {
                match xc.local_name() {
                    "off" if root_extent_override.is_none() => {
                        off_x = parse_emu_attr(xc, "x", off_x);
                        off_y = parse_emu_attr(xc, "y", off_y);
                    }
                    "ext" => {
                        let parsed_w = parse_emu_attr(xc, "cx", ext_w).max(Twip(20));
                        let parsed_h = parse_emu_attr(xc, "cy", ext_h).max(Twip(20));
                        if root_extent_override.is_none() {
                            ext_w = parsed_w;
                            ext_h = parsed_h;
                        }
                    }
                    "chOff" => {
                        ch_off_x = parse_emu_attr(xc, "x", Twip::ZERO);
                        ch_off_y = parse_emu_attr(xc, "y", Twip::ZERO);
                    }
                    "chExt" => {
                        ch_ext_w = parse_emu_attr(xc, "cx", ext_w).max(Twip(20));
                        ch_ext_h = parse_emu_attr(xc, "cy", ext_h).max(Twip(20));
                    }
                    _ => {}
                }
            }
        }
    }

    let local_grp_xfrm = Affine2D::from_group_box(
        off_x, off_y, ext_w, ext_h, ch_off_x, ch_off_y, ch_ext_w, ch_ext_h, rot_60k, flip_h, flip_v,
    );
    let combined_xfrm = parent_xfrm.compose(local_grp_xfrm);

    for child in grp_el.child_elements() {
        match child.local_name() {
            "wgp" | "grpSp" => {
                *flags |= BlockSummaryMask::HAS_GROUP_SHAPE;
                if depth < 32 {
                    collect_group_node(child, combined_xfrm, None, depth + 1, next_id, flags, out);
                }
            }
            "wsp" | "sp" | "cxnSp" => {
                collect_single_shape(child, combined_xfrm, None, depth, next_id, flags, out);
            }
            _ => {}
        }
    }
}

fn collect_single_shape(
    sp_el: &XmlElement,
    parent_xfrm: Affine2D,
    root_extent_override: Option<(Twip, Twip)>,
    group_depth: u8,
    next_id: &mut u16,
    flags: &mut u32,
    out: &mut Vec<FlattenedShape>,
) {
    let mut shape_id = *next_id;
    *next_id = next_id.saturating_add(1);

    let mut doc_pr_name = format!("Shape {}", shape_id);
    let mut apply_cnv_pr = |cnv: &XmlElement| {
        if let Some(parsed_id) = cnv.attr("id").and_then(|v| v.parse::<u16>().ok()) {
            if (1..=0x0FFF).contains(&parsed_id) {
                shape_id = parsed_id;
                if *next_id <= parsed_id {
                    *next_id = parsed_id.saturating_add(1);
                }
            }
        }
        if let Some(nm) = cnv.attr("name") {
            doc_pr_name = nm.to_string();
        }
    };
    for c in sp_el.child_elements() {
        if c.local_name() == "cNvPr" {
            apply_cnv_pr(c);
        } else if c.local_name() == "nvSpPr" || c.local_name() == "nvCxnSpPr" {
            for nc in c.child_elements() {
                if nc.local_name() == "cNvPr" {
                    apply_cnv_pr(nc);
                }
            }
        }
    }

    let mut off_x = Twip::ZERO;
    let mut off_y = Twip::ZERO;
    let mut ext_w = root_extent_override.map(|(w, _)| w).unwrap_or(Twip(1440));
    let mut ext_h = root_extent_override.map(|(_, h)| h).unwrap_or(Twip(720));
    let mut rot_60k = 0i64;
    let mut flip_h = false;
    let mut flip_v = false;

    let mut geom = ShapeGeometry::Preset {
        kind: if sp_el.local_name() == "cxnSp" {
            PresetGeomKind::StraightConnector1
        } else {
            PresetGeomKind::Rect
        },
        adjustments: Vec::new(),
    };
    let mut fill_hex: Option<String> = None;
    let mut explicit_no_fill = false;
    let mut stroke_opt: Option<StrokeStyleSpec> = None;
    let mut explicit_no_stroke = false;
    let mut cust_geom_el: Option<&XmlElement> = None;
    let mut effect_list: Option<EffectListSpec> = None;

    if let Some(sp_pr) = sp_el.child_elements().find(|c| c.local_name() == "spPr") {
        for sc in sp_pr.child_elements() {
            match sc.local_name() {
                "xfrm" => {
                    rot_60k = sc
                        .attr("rot")
                        .and_then(|v| v.parse::<i64>().ok())
                        .unwrap_or(0);
                    flip_h = matches!(sc.attr("flipH"), Some("1" | "true"));
                    flip_v = matches!(sc.attr("flipV"), Some("1" | "true"));
                    for xc in sc.child_elements() {
                        match xc.local_name() {
                            "off" if root_extent_override.is_none() => {
                                off_x = parse_emu_attr(xc, "x", off_x);
                                off_y = parse_emu_attr(xc, "y", off_y);
                            }
                            "ext" => {
                                let pw = parse_emu_attr(xc, "cx", ext_w).max(Twip(0));
                                let ph = parse_emu_attr(xc, "cy", ext_h).max(Twip(0));
                                if root_extent_override.is_none() {
                                    ext_w = pw;
                                    ext_h = ph;
                                } else {
                                    if pw == Twip(0) {
                                        ext_w = Twip(0);
                                    }
                                    if ph == Twip(0) {
                                        ext_h = Twip(0);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "prstGeom" => {
                    let kind = PresetGeomKind::from_prst_str(sc.attr("prst").unwrap_or("rect"));
                    let mut adjustments = Vec::new();
                    if let Some(av) = sc.child_elements().find(|a| a.local_name() == "avLst") {
                        for gd in av.child_elements() {
                            if gd.local_name() == "gd" {
                                if let (Some(nm), Some(fmla)) = (gd.attr("name"), gd.attr("fmla")) {
                                    let val = fmla
                                        .trim()
                                        .strip_prefix("val")
                                        .unwrap_or(fmla)
                                        .trim()
                                        .parse::<i32>()
                                        .unwrap_or(25_000);
                                    adjustments.push((nm.to_string(), val));
                                }
                            }
                        }
                    }
                    if kind.is_arrow_shape() {
                        *flags |= BlockSummaryMask::HAS_VECTOR_ARROW;
                    }
                    geom = ShapeGeometry::Preset { kind, adjustments };
                }
                "custGeom" => {
                    *flags |= BlockSummaryMask::HAS_CUSTOM_GEOM;
                    cust_geom_el = Some(sc);
                    geom = ShapeGeometry::Custom {
                        paths: parse_cust_geom_paths(sc, ext_w.max(Twip(1)), ext_h.max(Twip(1))),
                    };
                }
                "noFill" => explicit_no_fill = true,
                "solidFill" => {
                    if let Some(col) = extract_drawingml_color_hex(sc) {
                        fill_hex = Some(col);
                    }
                }
                "gradFill" if fill_hex.is_none() => {
                    if let Some(grad) = GradientFill::parse_xml(sc) {
                        fill_hex = Some(grad.representative_hex());
                    } else if let Some(col) = extract_first_gradient_stop_hex(sc) {
                        fill_hex = Some(col);
                    }
                }
                "pattFill" if fill_hex.is_none() => {
                    fill_hex = Some(PatternFill::parse_xml(sc).blended_average_color().to_hex());
                }
                "effectLst" => {
                    effect_list = Some(parse_effect_list_xml(sc));
                }
                "ln" => {
                    let (st, no_ln) = parse_ln_element(sc);
                    if no_ln {
                        explicit_no_stroke = true;
                    } else {
                        if st.head_end.kind != ArrowHeadKind::None
                            || st.tail_end.kind != ArrowHeadKind::None
                        {
                            *flags |= BlockSummaryMask::HAS_VECTOR_ARROW;
                        }
                        stroke_opt = Some(st);
                    }
                }
                _ => {}
            }
        }
    }

    let mut style_font_color_hex: Option<String> = None;
    if let Some(st_el) = sp_el.child_elements().find(|c| c.local_name() == "style") {
        for r in st_el.child_elements() {
            if r.local_name() == "fillRef" && fill_hex.is_none() && !explicit_no_fill {
                if r.attr("idx").unwrap_or("0") != "0" {
                    fill_hex =
                        extract_drawingml_color_hex(r).or_else(|| Some("DCE6F2".to_string()));
                }
            } else if r.local_name() == "lnRef" && stroke_opt.is_none() && !explicit_no_stroke {
                if r.attr("idx").unwrap_or("0") != "0" {
                    let col =
                        extract_drawingml_color_hex(r).unwrap_or_else(|| "2F5597".to_string());
                    stroke_opt = Some(StrokeStyleSpec {
                        color_hex: col,
                        ..StrokeStyleSpec::default()
                    });
                }
            } else if r.local_name() == "fontRef" {
                style_font_color_hex = extract_drawingml_color_hex(r);
            }
        }
    }

    let is_open_geom = matches!(
        &geom,
        ShapeGeometry::Preset { kind, .. } if kind.is_open_connector()
    );
    if is_open_geom {
        fill_hex = None;
        if stroke_opt.is_none() && !explicit_no_stroke {
            stroke_opt = Some(StrokeStyleSpec::default());
        }
    } else if fill_hex.is_none() && !explicit_no_fill && stroke_opt.is_none() && !explicit_no_stroke
    {
        fill_hex = Some("EEF2F6".to_string());
        stroke_opt = Some(StrokeStyleSpec::default());
    }

    let mut textbox: Option<TextboxPayload> = None;
    let mut body_insets = TextboxPayload::default();
    let apply_body_pr = |bpr: &XmlElement, dst: &mut TextboxPayload| {
        dst.inset_left = parse_emu_attr(bpr, "lIns", Twip(144));
        dst.inset_top = parse_emu_attr(bpr, "tIns", Twip(72));
        dst.inset_right = parse_emu_attr(bpr, "rIns", Twip(144));
        dst.inset_bottom = parse_emu_attr(bpr, "bIns", Twip(72));
        dst.wrap_text = bpr.attr("wrap") != Some("none");
        dst.v_anchor = match bpr.attr("anchor") {
            Some("ctr") => TextboxVAnchor::Middle,
            Some("b") => TextboxVAnchor::Bottom,
            _ => TextboxVAnchor::Top,
        };
    };
    if let Some(bpr) = sp_el.child_elements().find(|c| c.local_name() == "bodyPr") {
        apply_body_pr(bpr, &mut body_insets);
    }
    if let Some(txbx_el) = sp_el.child_elements().find(|c| c.local_name() == "txbx") {
        if let Some(content) = txbx_el
            .child_elements()
            .find(|c| c.local_name() == "txbxContent")
        {
            let paras: Vec<XmlElement> = content
                .child_elements()
                .filter(|c| c.local_name() == "p" || c.local_name() == "tbl")
                .cloned()
                .collect();
            if !paras.is_empty() {
                *flags |= BlockSummaryMask::HAS_TEXTBOX;
                body_insets.paragraph_elements = paras;
                textbox = Some(body_insets);
            }
        }
    } else if let Some(tx_body) = sp_el.child_elements().find(|c| c.local_name() == "txBody") {
        if let Some(bpr) = tx_body
            .child_elements()
            .find(|c| c.local_name() == "bodyPr")
        {
            apply_body_pr(bpr, &mut body_insets);
        }
        let max_hps_fit = ((ext_h.0 * 55) / 100).clamp(14, 48);
        let mut synth_paras = Vec::new();
        for ap in tx_body.child_elements() {
            if ap.local_name() == "p" {
                if let Some(wp) =
                    convert_drawingml_a_p_to_w_p(ap, style_font_color_hex.as_deref(), max_hps_fit)
                {
                    synth_paras.push(wp);
                }
            }
        }
        if !synth_paras.is_empty() {
            *flags |= BlockSummaryMask::HAS_TEXTBOX;
            body_insets.paragraph_elements = synth_paras;
            textbox = Some(body_insets);
        }
    }

    let local_translate = Affine2D::translate(off_x, off_y);
    let shape_xfrm = if rot_60k != 0 || flip_h || flip_v {
        let cx = Twip(off_x.0 + ext_w.0 / 2);
        let cy = Twip(off_y.0 + ext_h.0 / 2);
        parent_xfrm.compose(
            Affine2D::around_center(cx, cy, rot_60k, flip_h, flip_v).compose(local_translate),
        )
    } else {
        parent_xfrm.compose(local_translate)
    };

    let raw_contours = if let Some(cg_el) = cust_geom_el {
        if cust_geom_needs_formula_vm(cg_el) {
            evaluate_cust_geom_with_vm(
                cg_el,
                ext_w.max(Twip(1)),
                ext_h.max(Twip(1)),
                &fill_hex,
                &stroke_opt,
            )
        } else {
            tessellate_shape_geometry(&geom, ext_w, ext_h, &fill_hex, &stroke_opt)
        }
    } else {
        tessellate_shape_geometry(&geom, ext_w, ext_h, &fill_hex, &stroke_opt)
    };
    let mut contours = Vec::with_capacity(raw_contours.len() + 1);
    let mut arrowhead_polygons: Vec<(Vec<PointTwip>, String)> = Vec::new();
    let mut open_arrow_strokes: Vec<(Vec<PointTwip>, String, Twip)> = Vec::new();
    let mut bounds = AabbTwip::EMPTY;

    for mut rc in raw_contours {
        for pt in &mut rc.points {
            *pt = shape_xfrm.apply(*pt);
            bounds.expand_point(*pt);
        }
        if rc.closed {
            if let Some(sh) = effect_list.as_ref().and_then(|e| e.outer_shadow.as_ref()) {
                if let Some(shadow_c) = project_outer_shadow_contour(&rc.points, sh) {
                    for p in &shadow_c.points {
                        bounds.expand_point(*p);
                    }
                    contours.push(shadow_c);
                }
            }
        }
        if !rc.closed && rc.points.len() >= 2 {
            if let Some(st) = &stroke_opt {
                apply_line_ends_and_trim(
                    &mut rc.points,
                    st.width_twip,
                    &st.color_hex,
                    st.head_end,
                    st.tail_end,
                    &mut arrowhead_polygons,
                    &mut open_arrow_strokes,
                    &mut bounds,
                );
            }
        }
        contours.push(rc);
    }

    let textbox_rect = if textbox.is_some() {
        let tb = if let Some(tx_xf) = sp_el.child_elements().find(|c| c.local_name() == "txXfrm") {
            let mut tx_ox = off_x;
            let mut tx_oy = off_y;
            let mut tx_w = ext_w;
            let mut tx_h = ext_h;
            for xc in tx_xf.child_elements() {
                if xc.local_name() == "off" {
                    tx_ox = parse_emu_attr(xc, "x", tx_ox);
                    tx_oy = parse_emu_attr(xc, "y", tx_oy);
                } else if xc.local_name() == "ext" {
                    tx_w = parse_emu_attr(xc, "cx", tx_w).max(Twip(20));
                    tx_h = parse_emu_attr(xc, "cy", tx_h).max(Twip(20));
                }
            }
            let c0 = parent_xfrm.apply(PointTwip::new(tx_ox.0, tx_oy.0));
            let c1 = parent_xfrm.apply(PointTwip::new(tx_ox.0 + tx_w.0, tx_oy.0));
            let c2 = parent_xfrm.apply(PointTwip::new(tx_ox.0 + tx_w.0, tx_oy.0 + tx_h.0));
            let c3 = parent_xfrm.apply(PointTwip::new(tx_ox.0, tx_oy.0 + tx_h.0));
            AabbTwip::from_points(&[c0, c1, c2, c3])
        } else {
            let c0 = shape_xfrm.apply(PointTwip::new(0, 0));
            let c1 = shape_xfrm.apply(PointTwip::new(ext_w.0, 0));
            let c2 = shape_xfrm.apply(PointTwip::new(ext_w.0, ext_h.0));
            let c3 = shape_xfrm.apply(PointTwip::new(0, ext_h.0));
            AabbTwip::from_points(&[c0, c1, c2, c3])
        };
        bounds.expand_point(PointTwip {
            x: tb.min_x,
            y: tb.min_y,
        });
        bounds.expand_point(PointTwip {
            x: tb.max_x,
            y: tb.max_y,
        });
        Some(tb)
    } else {
        None
    };

    if bounds.min_x.0 > bounds.max_x.0 {
        let p0 = shape_xfrm.apply(PointTwip::new(0, 0));
        let p1 = shape_xfrm.apply(PointTwip::new(ext_w.0, ext_h.0));
        bounds = AabbTwip::from_points(&[p0, p1]);
    }

    out.push(FlattenedShape {
        shape_id,
        doc_pr_name,
        group_depth,
        bounds,
        grid_mask64: 0,
        contours,
        arrowhead_polygons,
        open_arrow_strokes,
        textbox_rect,
        textbox,
    });
}

fn cust_geom_needs_formula_vm(cust_el: &XmlElement) -> bool {
    for c in cust_el.child_elements() {
        if (c.local_name() == "gdLst" || c.local_name() == "avLst")
            && c.child_elements().next().is_some()
        {
            return true;
        }
        if c.local_name() == "pathLst" {
            for p in c.child_elements() {
                if p.child_elements().any(|cmd| cmd.local_name() == "arcTo") {
                    return true;
                }
            }
        }
    }
    false
}

/// Tessellates a `ShapeGeometry` (preset, extended preset, connector, or custom path) into local Twip contours.
pub fn tessellate_shape_geometry(
    geom: &ShapeGeometry,
    w_twip: Twip,
    h_twip: Twip,
    fill_hex: &Option<String>,
    stroke_opt: &Option<StrokeStyleSpec>,
) -> Vec<TessellatedContour> {
    let stroke_tuple = stroke_opt
        .as_ref()
        .map(|s| (s.color_hex.clone(), s.width_twip, s.dash));
    let w = w_twip.0.max(1);
    let h = h_twip.0.max(1);

    match geom {
        ShapeGeometry::Preset { kind, adjustments } => {
            let adj_lookup = |name: &str, def_val: i32| -> i32 {
                adjustments
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| *v)
                    .unwrap_or(def_val)
            };
            let pts = match kind {
                PresetGeomKind::Rect | PresetGeomKind::FlowChartProcess => vec![
                    PointTwip::new(0, 0),
                    PointTwip::new(w, 0),
                    PointTwip::new(w, h),
                    PointTwip::new(0, h),
                ],
                PresetGeomKind::RoundRect | PresetGeomKind::FlowChartTerminator => {
                    let def_adj = if *kind == PresetGeomKind::FlowChartTerminator {
                        50_000
                    } else {
                        16_667
                    };
                    let adj = adj_lookup("adj", def_adj).clamp(0, 50_000);
                    let r = (((w.min(h) as i64) * (adj as i64)) / 100_000) as i32;
                    tessellate_rounded_rect_points(w, h, r)
                }
                PresetGeomKind::Ellipse => tessellate_ellipse_points(w, h, 28),
                PresetGeomKind::Diamond | PresetGeomKind::FlowChartDecision => vec![
                    PointTwip::new(w / 2, 0),
                    PointTwip::new(w, h / 2),
                    PointTwip::new(w / 2, h),
                    PointTwip::new(0, h / 2),
                ],
                PresetGeomKind::Triangle => {
                    let adj = adj_lookup("adj", 50_000).clamp(0, 100_000);
                    let apex = (((w as i64) * (adj as i64)) / 100_000) as i32;
                    vec![
                        PointTwip::new(apex, 0),
                        PointTwip::new(w, h),
                        PointTwip::new(0, h),
                    ]
                }
                PresetGeomKind::RightTriangle => vec![
                    PointTwip::new(0, 0),
                    PointTwip::new(w, h),
                    PointTwip::new(0, h),
                ],
                PresetGeomKind::Parallelogram | PresetGeomKind::FlowChartData => {
                    let adj = adj_lookup("adj", 20_000).clamp(0, 45_000);
                    let dx =
                        (((w.min(h) as i64) * (adj as i64)) / 100_000).max(w as i64 / 7) as i32;
                    vec![
                        PointTwip::new(dx, 0),
                        PointTwip::new(w, 0),
                        PointTwip::new(w - dx, h),
                        PointTwip::new(0, h),
                    ]
                }
                PresetGeomKind::Hexagon => {
                    let dx = (w / 5).max(1);
                    vec![
                        PointTwip::new(dx, 0),
                        PointTwip::new(w - dx, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(w - dx, h),
                        PointTwip::new(dx, h),
                        PointTwip::new(0, h / 2),
                    ]
                }
                PresetGeomKind::Chevron => {
                    let adj = adj_lookup("adj", 25_000).clamp(5_000, 50_000);
                    let notch = (((w as i64) * (adj as i64)) / 100_000) as i32;
                    vec![
                        PointTwip::new(0, 0),
                        PointTwip::new(w - notch, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(w - notch, h),
                        PointTwip::new(0, h),
                        PointTwip::new(notch, h / 2),
                    ]
                }
                PresetGeomKind::RightArrow => {
                    let adj1 = adj_lookup("adj1", 50_000).clamp(10_000, 90_000);
                    let adj2 = adj_lookup("adj2", 50_000).clamp(10_000, 90_000);
                    let shaft_half = (((h as i64) * (adj1 as i64)) / 200_000) as i32;
                    let head_len = ((((h.min(w)) as i64) * (adj2 as i64)) / 100_000)
                        .clamp(1, (w - 1).max(1) as i64) as i32;
                    let y_top = (h / 2 - shaft_half).max(0);
                    let y_bot = (h / 2 + shaft_half).min(h);
                    let x_neck = (w - head_len).max(0);
                    vec![
                        PointTwip::new(0, y_top),
                        PointTwip::new(x_neck, y_top),
                        PointTwip::new(x_neck, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(x_neck, h),
                        PointTwip::new(x_neck, y_bot),
                        PointTwip::new(0, y_bot),
                    ]
                }
                PresetGeomKind::LeftArrow => {
                    let mut pts = tessellate_shape_geometry(
                        &ShapeGeometry::Preset {
                            kind: PresetGeomKind::RightArrow,
                            adjustments: adjustments.clone(),
                        },
                        w_twip,
                        h_twip,
                        fill_hex,
                        stroke_opt,
                    )
                    .remove(0)
                    .points;
                    for p in &mut pts {
                        p.x = Twip(w - p.x.0);
                    }
                    pts.reverse();
                    pts
                }
                PresetGeomKind::UpArrow => {
                    let shaft_half = (w * 26) / 100;
                    let head_len = (h * 38 / 100).min(w);
                    let x_l = w / 2 - shaft_half;
                    let x_r = w / 2 + shaft_half;
                    vec![
                        PointTwip::new(w / 2, 0),
                        PointTwip::new(w, head_len),
                        PointTwip::new(x_r, head_len),
                        PointTwip::new(x_r, h),
                        PointTwip::new(x_l, h),
                        PointTwip::new(x_l, head_len),
                        PointTwip::new(0, head_len),
                    ]
                }
                PresetGeomKind::DownArrow => {
                    let shaft_half = (w * 26) / 100;
                    let head_len = (h * 38 / 100).min(w);
                    let y_neck = (h - head_len).max(0);
                    let x_l = w / 2 - shaft_half;
                    let x_r = w / 2 + shaft_half;
                    vec![
                        PointTwip::new(x_l, 0),
                        PointTwip::new(x_r, 0),
                        PointTwip::new(x_r, y_neck),
                        PointTwip::new(w, y_neck),
                        PointTwip::new(w / 2, h),
                        PointTwip::new(0, y_neck),
                        PointTwip::new(x_l, y_neck),
                    ]
                }
                PresetGeomKind::LeftRightArrow => {
                    let shaft_half = (h * 25) / 100;
                    let head_len = (h * 55 / 100).min(w / 3).max(1);
                    let y_t = h / 2 - shaft_half;
                    let y_b = h / 2 + shaft_half;
                    vec![
                        PointTwip::new(0, h / 2),
                        PointTwip::new(head_len, 0),
                        PointTwip::new(head_len, y_t),
                        PointTwip::new(w - head_len, y_t),
                        PointTwip::new(w - head_len, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(w - head_len, h),
                        PointTwip::new(w - head_len, y_b),
                        PointTwip::new(head_len, y_b),
                        PointTwip::new(head_len, h),
                    ]
                }
                PresetGeomKind::UpDownArrow => {
                    let shaft_half = (w * 25) / 100;
                    let head_len = (w * 55 / 100).min(h / 3).max(1);
                    let x_l = w / 2 - shaft_half;
                    let x_r = w / 2 + shaft_half;
                    vec![
                        PointTwip::new(w / 2, 0),
                        PointTwip::new(w, head_len),
                        PointTwip::new(x_r, head_len),
                        PointTwip::new(x_r, h - head_len),
                        PointTwip::new(w, h - head_len),
                        PointTwip::new(w / 2, h),
                        PointTwip::new(0, h - head_len),
                        PointTwip::new(x_l, h - head_len),
                        PointTwip::new(x_l, head_len),
                        PointTwip::new(0, head_len),
                    ]
                }
                PresetGeomKind::NotchedRightArrow => {
                    let shaft_half = (h * 26) / 100;
                    let head_len = (h * 52 / 100).min(w / 2);
                    let notch = head_len / 2;
                    let y_t = h / 2 - shaft_half;
                    let y_b = h / 2 + shaft_half;
                    let x_n = (w - head_len).max(0);
                    vec![
                        PointTwip::new(0, y_t),
                        PointTwip::new(x_n, y_t),
                        PointTwip::new(x_n, 0),
                        PointTwip::new(w, h / 2),
                        PointTwip::new(x_n, h),
                        PointTwip::new(x_n, y_b),
                        PointTwip::new(0, y_b),
                        PointTwip::new(notch, h / 2),
                    ]
                }
                PresetGeomKind::BentArrow => {
                    let th = (w.min(h) * 24 / 100).max(20);
                    let head_len = (th * 16 / 10).min(w / 2);
                    let head_half = (th * 9 / 10).max(th / 2 + 10);
                    let cy = (head_half).min(h / 2);
                    let x_neck = (w - head_len).max(th);
                    vec![
                        PointTwip::new(0, h),
                        PointTwip::new(0, (cy - th / 2).max(0)),
                        PointTwip::new(x_neck, (cy - th / 2).max(0)),
                        PointTwip::new(x_neck, (cy - head_half).max(0)),
                        PointTwip::new(w, cy),
                        PointTwip::new(x_neck, (cy + head_half).min(h)),
                        PointTwip::new(x_neck, (cy + th / 2).min(h)),
                        PointTwip::new(th, (cy + th / 2).min(h)),
                        PointTwip::new(th, h),
                    ]
                }
                PresetGeomKind::WedgeRectCallout => {
                    let body_h = (h * 78 / 100).max(20);
                    vec![
                        PointTwip::new(0, 0),
                        PointTwip::new(w, 0),
                        PointTwip::new(w, body_h),
                        PointTwip::new((w * 42) / 100, body_h),
                        PointTwip::new((w * 20) / 100, h),
                        PointTwip::new((w * 26) / 100, body_h),
                        PointTwip::new(0, body_h),
                    ]
                }
                PresetGeomKind::Line | PresetGeomKind::StraightConnector1 => {
                    return vec![TessellatedContour {
                        points: tessellate_connector_topology(
                            ConnectorTopology::Straight,
                            w_twip.0,
                            h_twip.0,
                            adjustments,
                        ),
                        closed: false,
                        fill_hex: None,
                        stroke: stroke_tuple,
                    }];
                }
                PresetGeomKind::BentConnector3 => {
                    return vec![TessellatedContour {
                        points: tessellate_connector_topology(
                            ConnectorTopology::Bent3,
                            w_twip.0,
                            h_twip.0,
                            adjustments,
                        ),
                        closed: false,
                        fill_hex: None,
                        stroke: stroke_tuple,
                    }];
                }
                PresetGeomKind::Connector(topo) => {
                    return vec![TessellatedContour {
                        points: tessellate_connector_topology(
                            *topo,
                            w_twip.0,
                            h_twip.0,
                            adjustments,
                        ),
                        closed: false,
                        fill_hex: None,
                        stroke: stroke_tuple,
                    }];
                }
                PresetGeomKind::Extended(ext) => {
                    return tessellate_extended_preset(
                        *ext,
                        adjustments,
                        w_twip,
                        h_twip,
                        fill_hex,
                        stroke_opt,
                    );
                }
            };
            vec![TessellatedContour {
                points: pts,
                closed: true,
                fill_hex: fill_hex.clone(),
                stroke: stroke_tuple,
            }]
        }
        ShapeGeometry::Custom { paths } => {
            let mut out = Vec::new();
            for sp in paths {
                let cw = sp.coord_w.max(1);
                let ch = sp.coord_h.max(1);
                let map_pt = |px: i64, py: i64| -> PointTwip {
                    PointTwip::new(
                        (((px * (w as i64)) + cw / 2) / cw) as i32,
                        (((py * (h as i64)) + ch / 2) / ch) as i32,
                    )
                };
                let mut cur_pts: Vec<PointTwip> = Vec::new();
                let mut closed = false;
                for cmd in &sp.cmds {
                    match *cmd {
                        CustomPathCmd::MoveTo(x, y) => {
                            if cur_pts.len() >= 2 {
                                out.push(TessellatedContour {
                                    points: std::mem::take(&mut cur_pts),
                                    closed,
                                    fill_hex: if closed && sp.fill {
                                        fill_hex.clone()
                                    } else {
                                        None
                                    },
                                    stroke: if sp.stroke {
                                        stroke_tuple.clone()
                                    } else {
                                        None
                                    },
                                });
                                closed = false;
                            }
                            cur_pts.clear();
                            cur_pts.push(map_pt(x, y));
                        }
                        CustomPathCmd::LineTo(x, y) => {
                            cur_pts.push(map_pt(x, y));
                        }
                        CustomPathCmd::QuadBezTo { cx, cy, x, y } => {
                            let p0 = cur_pts.last().copied().unwrap_or(PointTwip::new(0, 0));
                            let pc = map_pt(cx, cy);
                            let p1 = map_pt(x, y);
                            for step in 1..=8 {
                                let t = (step as f64) / 8.0;
                                let inv = 1.0 - t;
                                let qx = inv * inv * (p0.x.0 as f64)
                                    + 2.0 * inv * t * (pc.x.0 as f64)
                                    + t * t * (p1.x.0 as f64);
                                let qy = inv * inv * (p0.y.0 as f64)
                                    + 2.0 * inv * t * (pc.y.0 as f64)
                                    + t * t * (p1.y.0 as f64);
                                cur_pts.push(PointTwip::new(qx.round() as i32, qy.round() as i32));
                            }
                        }
                        CustomPathCmd::CubicBezTo {
                            c1x,
                            c1y,
                            c2x,
                            c2y,
                            x,
                            y,
                        } => {
                            let p0 = cur_pts.last().copied().unwrap_or(PointTwip::new(0, 0));
                            let p1 = map_pt(c1x, c1y);
                            let p2 = map_pt(c2x, c2y);
                            let p3 = map_pt(x, y);
                            for step in 1..=10 {
                                let t = (step as f64) / 10.0;
                                let inv = 1.0 - t;
                                let bx = inv * inv * inv * (p0.x.0 as f64)
                                    + 3.0 * inv * inv * t * (p1.x.0 as f64)
                                    + 3.0 * inv * t * t * (p2.x.0 as f64)
                                    + t * t * t * (p3.x.0 as f64);
                                let by = inv * inv * inv * (p0.y.0 as f64)
                                    + 3.0 * inv * inv * t * (p1.y.0 as f64)
                                    + 3.0 * inv * t * t * (p2.y.0 as f64)
                                    + t * t * t * (p3.y.0 as f64);
                                cur_pts.push(PointTwip::new(bx.round() as i32, by.round() as i32));
                            }
                        }
                        CustomPathCmd::Close => {
                            closed = true;
                        }
                    }
                }
                if cur_pts.len() >= 2 {
                    out.push(TessellatedContour {
                        points: cur_pts,
                        closed,
                        fill_hex: if closed && sp.fill {
                            fill_hex.clone()
                        } else {
                            None
                        },
                        stroke: if sp.stroke {
                            stroke_tuple.clone()
                        } else {
                            None
                        },
                    });
                }
            }
            out
        }
    }
}

fn tessellate_rounded_rect_points(w: i32, h: i32, radius: i32) -> Vec<PointTwip> {
    let r = radius.clamp(0, w.min(h) / 2);
    if r <= 8 {
        return vec![
            PointTwip::new(0, 0),
            PointTwip::new(w, 0),
            PointTwip::new(w, h),
            PointTwip::new(0, h),
        ];
    }
    let mut pts = Vec::with_capacity(20);
    let corners = [
        (w - r, r, 270i64, 360i64),
        (w - r, h - r, 0, 90),
        (r, h - r, 90, 180),
        (r, r, 180, 270),
    ];
    for &(cx, cy, a0, a1) in &corners {
        for s in 0..=4 {
            let deg = a0 + ((a1 - a0) * s) / 4;
            let (sin_q16, cos_q16) = sin_cos_ooxml_60k_q16(deg * 60_000);
            let px = cx + (((r as i64) * cos_q16 + 32_768) >> 16) as i32;
            let py = cy + (((r as i64) * sin_q16 + 32_768) >> 16) as i32;
            pts.push(PointTwip::new(px, py));
        }
    }
    pts
}

fn tessellate_ellipse_points(w: i32, h: i32, steps: usize) -> Vec<PointTwip> {
    let cx = w / 2;
    let cy = h / 2;
    let rx = (w - cx).max(1) as i64;
    let ry = (h - cy).max(1) as i64;
    let mut pts = Vec::with_capacity(steps);
    for i in 0..steps {
        let angle_60k = ((i as i64) * 360 * 60_000) / (steps as i64);
        let (sin_q16, cos_q16) = sin_cos_ooxml_60k_q16(angle_60k);
        let px = cx + (((rx * cos_q16) + 32_768) >> 16) as i32;
        let py = cy + (((ry * sin_q16) + 32_768) >> 16) as i32;
        pts.push(PointTwip::new(px, py));
    }
    pts
}

fn parse_cust_geom_paths(cust_el: &XmlElement, def_w: Twip, def_h: Twip) -> Vec<CustomSubPath> {
    let mut out = Vec::new();
    let path_lst = match cust_el
        .child_elements()
        .find(|c| c.local_name() == "pathLst")
    {
        Some(v) => v,
        None => {
            return out;
        }
    };

    for p_el in path_lst.child_elements() {
        if p_el.local_name() != "path" {
            continue;
        }
        let coord_w = p_el
            .attr("w")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or_else(|| def_w.to_emu().0.max(1));
        let coord_h = p_el
            .attr("h")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or_else(|| def_h.to_emu().0.max(1));
        let stroke = p_el.attr("stroke") != Some("0") && p_el.attr("stroke") != Some("false");
        let fill = p_el.attr("fill") != Some("none");

        let mut cmds = Vec::new();
        for cmd_el in p_el.child_elements() {
            match cmd_el.local_name() {
                "moveTo" => {
                    if let Some((x, y)) = parse_first_pt(cmd_el) {
                        cmds.push(CustomPathCmd::MoveTo(x, y));
                    }
                }
                "lnTo" => {
                    if let Some((x, y)) = parse_first_pt(cmd_el) {
                        cmds.push(CustomPathCmd::LineTo(x, y));
                    }
                }
                "quadBezTo" => {
                    let pts = parse_all_pts(cmd_el);
                    if pts.len() >= 2 {
                        cmds.push(CustomPathCmd::QuadBezTo {
                            cx: pts[0].0,
                            cy: pts[0].1,
                            x: pts[1].0,
                            y: pts[1].1,
                        });
                    }
                }
                "cubicBezTo" => {
                    let pts = parse_all_pts(cmd_el);
                    if pts.len() >= 3 {
                        cmds.push(CustomPathCmd::CubicBezTo {
                            c1x: pts[0].0,
                            c1y: pts[0].1,
                            c2x: pts[1].0,
                            c2y: pts[1].1,
                            x: pts[2].0,
                            y: pts[2].1,
                        });
                    }
                }
                "close" => cmds.push(CustomPathCmd::Close),
                _ => {}
            }
        }
        if !cmds.is_empty() {
            out.push(CustomSubPath {
                coord_w,
                coord_h,
                stroke,
                fill,
                cmds,
            });
        }
    }
    out
}

fn parse_first_pt(el: &XmlElement) -> Option<(i64, i64)> {
    parse_all_pts(el).into_iter().next()
}

fn parse_all_pts(el: &XmlElement) -> Vec<(i64, i64)> {
    let mut pts = Vec::new();
    for c in el.child_elements() {
        if c.local_name() == "pt" {
            let x = c.attr("x").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            let y = c.attr("y").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            pts.push((x, y));
        }
    }
    pts
}

fn parse_ln_element(ln_el: &XmlElement) -> (StrokeStyleSpec, bool) {
    let mut spec = StrokeStyleSpec::default();
    if let Some(w_emu) = ln_el.attr("w").and_then(|v| v.parse::<i64>().ok()) {
        spec.width_twip = Emu(w_emu).round_to_twip().max(Twip(10));
    }
    let mut no_fill = false;
    for lc in ln_el.child_elements() {
        match lc.local_name() {
            "noFill" => no_fill = true,
            "solidFill" => {
                if let Some(col) = extract_drawingml_color_hex(lc) {
                    spec.color_hex = col;
                }
            }
            "prstDash" => {
                if let Some(v) = lc.attr("val") {
                    spec.dash = DashPatternBits::from_ooxml_prst(v);
                }
            }
            "headEnd" => {
                spec.head_end = ArrowEndSpec {
                    kind: ArrowHeadKind::from_ooxml(lc.attr("type").unwrap_or("none")),
                    width_size: ArrowEndSize::from_ooxml(lc.attr("w")),
                    len_size: ArrowEndSize::from_ooxml(lc.attr("len")),
                };
            }
            "tailEnd" => {
                spec.tail_end = ArrowEndSpec {
                    kind: ArrowHeadKind::from_ooxml(lc.attr("type").unwrap_or("none")),
                    width_size: ArrowEndSize::from_ooxml(lc.attr("w")),
                    len_size: ArrowEndSize::from_ooxml(lc.attr("len")),
                };
            }
            _ => {}
        }
    }
    (spec, no_fill)
}

fn extract_drawingml_color_hex(fill_el: &XmlElement) -> Option<String> {
    parse_color_with_transforms(fill_el).map(RgbaColor::to_hex)
}

fn extract_first_gradient_stop_hex(grad_el: &XmlElement) -> Option<String> {
    for c in grad_el.child_elements() {
        if c.local_name() == "gsLst" {
            for gs in c.child_elements() {
                if gs.local_name() == "gs" {
                    if let Some(col) = extract_drawingml_color_hex(gs) {
                        return Some(col);
                    }
                }
            }
        }
    }
    None
}

fn parse_emu_attr(el: &XmlElement, attr: &str, default_val: Twip) -> Twip {
    el.attr(attr)
        .and_then(|v| v.parse::<i64>().ok())
        .map(|e| Emu(e).round_to_twip())
        .unwrap_or(default_val)
}

/// Exact integer non-zero winding number test in 2D Twip coordinates (`i64` cross-product, zero overflow).
pub fn point_in_polygon_nonzero(pt: PointTwip, poly: &[PointTwip]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let px = pt.x.0 as i64;
    let py = pt.y.0 as i64;
    let mut winding = 0i32;

    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let ax = a.x.0 as i64;
        let ay = a.y.0 as i64;
        let bx = b.x.0 as i64;
        let by = b.y.0 as i64;

        if ay <= py {
            if by > py {
                let is_left = (bx - ax) * (py - ay) - (px - ax) * (by - ay);
                if is_left > 0 {
                    winding += 1;
                }
            }
        } else if by <= py {
            let is_left = (bx - ax) * (py - ay) - (px - ax) * (by - ay);
            if is_left < 0 {
                winding -= 1;
            }
        }
    }
    winding != 0
}

pub fn min_dist_to_polyline(pt: PointTwip, pts: &[PointTwip], closed: bool) -> i32 {
    if pts.is_empty() {
        return i32::MAX;
    }
    if pts.len() == 1 {
        let dx = (pt.x.0 - pts[0].x.0) as f64;
        let dy = (pt.y.0 - pts[0].y.0) as f64;
        return (dx * dx + dy * dy).sqrt().round() as i32;
    }
    let mut best_sq = f64::MAX;
    let seg_count = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let vx = (b.x.0 - a.x.0) as f64;
        let vy = (b.y.0 - a.y.0) as f64;
        let wx = (pt.x.0 - a.x.0) as f64;
        let wy = (pt.y.0 - a.y.0) as f64;
        let len_sq = vx * vx + vy * vy;
        let t = if len_sq <= 1e-6 {
            0.0
        } else {
            ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
        };
        let dx = wx - t * vx;
        let dy = wy - t * vy;
        let d_sq = dx * dx + dy * dy;
        if d_sq < best_sq {
            best_sq = d_sq;
        }
    }
    best_sq.sqrt().round() as i32
}

pub fn parse_smartart_dsp_drawing(
    root: &XmlElement,
    extent_w: Twip,
    extent_h: Twip,
) -> Option<DrawingScene> {
    let tree = if root.local_name() == "spTree" {
        root
    } else {
        root.child_elements()
            .find(|c| c.local_name() == "spTree")
            .unwrap_or(root)
    };

    let mut shapes = Vec::new();
    let mut flags = BlockSummaryMask::HAS_DRAWING | BlockSummaryMask::HAS_SMARTART;
    let mut next_id: u16 = 1;
    collect_group_node(
        tree,
        Affine2D::IDENTITY,
        None,
        0,
        &mut next_id,
        &mut flags,
        &mut shapes,
    );
    if shapes.is_empty() {
        return None;
    }

    let mut raw_dom = AabbTwip::EMPTY;
    for s in &shapes {
        raw_dom.expand_point(PointTwip {
            x: s.bounds.min_x,
            y: s.bounds.min_y,
        });
        raw_dom.expand_point(PointTwip {
            x: s.bounds.max_x,
            y: s.bounds.max_y,
        });
    }

    let target_w = extent_w.0.max(200);
    let target_h = extent_h.0.max(200);
    let raw_max_x = raw_dom.max_x.0.max(1);
    let raw_max_y = raw_dom.max_y.0.max(1);
    if raw_max_x > (target_w * 115) / 100 || raw_max_y > (target_h * 115) / 100 {
        let sx = (target_w as f64) / (raw_max_x as f64);
        let sy = (target_h as f64) / (raw_max_y as f64);
        let scale = sx.min(sy).clamp(0.05, 1.0);
        let scale_pt = |pt: PointTwip| -> PointTwip {
            PointTwip::new(
                ((pt.x.0 as f64) * scale).round() as i32,
                ((pt.y.0 as f64) * scale).round() as i32,
            )
        };
        for sh in &mut shapes {
            let mut nb = AabbTwip::EMPTY;
            for c in &mut sh.contours {
                for p in &mut c.points {
                    *p = scale_pt(*p);
                    nb.expand_point(*p);
                }
            }
            for (poly, _) in &mut sh.arrowhead_polygons {
                for p in poly {
                    *p = scale_pt(*p);
                    nb.expand_point(*p);
                }
            }
            for (pts, _, _) in &mut sh.open_arrow_strokes {
                for p in pts {
                    *p = scale_pt(*p);
                    nb.expand_point(*p);
                }
            }
            if let Some(tb) = &mut sh.textbox_rect {
                let p0 = scale_pt(PointTwip {
                    x: tb.min_x,
                    y: tb.min_y,
                });
                let p1 = scale_pt(PointTwip {
                    x: tb.max_x,
                    y: tb.max_y,
                });
                *tb = AabbTwip::from_points(&[p0, p1]);
                nb.expand_point(p0);
                nb.expand_point(p1);
            }
            if nb.min_x.0 <= nb.max_x.0 {
                sh.bounds = nb;
            }
        }
    }

    let mut domain = AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, extent_w, extent_h);
    for s in &shapes {
        domain.expand_point(PointTwip {
            x: s.bounds.min_x,
            y: s.bounds.min_y,
        });
        domain.expand_point(PointTwip {
            x: s.bounds.max_x,
            y: s.bounds.max_y,
        });
    }
    let padded_domain = domain.inflate(Twip(40));
    for s in &mut shapes {
        s.grid_mask64 = s.bounds.inflate(Twip(90)).occupancy_mask_8x8(padded_domain);
    }

    Some(DrawingScene {
        extent_width: extent_w,
        extent_height: extent_h,
        domain_bounds: padded_domain,
        summary_flags: flags,
        shapes,
    })
}

pub fn parse_smartart_dgm_data_model(
    root: &XmlElement,
    extent_w: Twip,
    extent_h: Twip,
) -> (Option<String>, Option<DrawingScene>) {
    let mut dsp_rel_id: Option<String> = None;
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "dataModelExt" {
            if let Some(rid) = el.attr("relId").or_else(|| el.attr("r:id")) {
                if !rid.is_empty() {
                    dsp_rel_id = Some(rid.to_string());
                }
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }

    let tree_roots = parse_smartart_tree_from_data_model(root);
    if !tree_roots.is_empty() {
        let layout_kind = detect_smartart_layout_kind(root, &tree_roots);
        if layout_kind != SmartArtLayoutKind::ChevronProcess
            || tree_roots.iter().any(|r| !r.children.is_empty())
        {
            let model = SmartArtDiagramModel {
                layout: layout_kind,
                roots: tree_roots,
            };
            return (
                dsp_rel_id,
                compile_smartart_diagram(&model, extent_w, extent_h),
            );
        }
    }

    let mut node_labels: Vec<String> = Vec::new();
    if let Some(pt_lst) = root.child_elements().find(|c| c.local_name() == "ptLst") {
        for pt in pt_lst.child_elements() {
            if pt.local_name() != "pt" {
                continue;
            }
            let pt_type = pt.attr("type").unwrap_or("node");
            if matches!(pt_type, "doc" | "parTrans" | "sibTrans" | "pres") {
                continue;
            }
            if let Some(t_el) = pt.child_elements().find(|c| c.local_name() == "t") {
                let txt = extract_smartart_plain_tokens(t_el);
                if !txt.trim().is_empty() {
                    node_labels.push(txt.trim().to_string());
                }
            }
        }
    }

    if node_labels.is_empty() {
        return (dsp_rel_id, None);
    }

    let n = node_labels.len();
    let w = extent_w.0.max(1800);
    let h = extent_h.0.max(720);
    let arrow_slots = n.saturating_sub(1) as i32;
    let arrow_w = if arrow_slots > 0 {
        (w / ((n as i32) * 4)).clamp(140, 420)
    } else {
        0
    };
    let gap = if arrow_slots > 0 { 70 } else { 0 };
    let total_arrows_w = arrow_slots * (arrow_w + gap * 2);
    let box_w = ((w - total_arrows_w - 80) / (n as i32)).max(360);
    let box_h = ((h * 68) / 100).clamp(360, h - 80);
    let box_y = (h - box_h) / 2;

    let mut shapes = Vec::with_capacity(n * 2);
    let mut flags = BlockSummaryMask::HAS_DRAWING
        | BlockSummaryMask::HAS_SMARTART
        | BlockSummaryMask::HAS_TEXTBOX;
    if arrow_slots > 0 {
        flags |= BlockSummaryMask::HAS_VECTOR_ARROW;
    }

    let palette = ["2F5597", "2E75B6", "548235", "C55A11", "BF9000", "70AD47"];
    let mut cur_x = 40i32;

    for (i, label) in node_labels.iter().enumerate() {
        let col = palette[i % palette.len()];
        let pts = tessellate_rounded_rect_points(box_w, box_h, (box_h / 6).min(140))
            .into_iter()
            .map(|p| PointTwip::new(p.x.0 + cur_x, p.y.0 + box_y))
            .collect::<Vec<_>>();
        let bounds = AabbTwip::from_xywh(Twip(cur_x), Twip(box_y), Twip(box_w), Twip(box_h));

        let mut wp = XmlElement::new("w:p");
        let mut ppr = XmlElement::new("w:pPr");
        let mut jc = XmlElement::new("w:jc");
        jc.set_attr("w:val", "center");
        ppr.children.push(XmlNode::Element(jc));
        wp.children.push(XmlNode::Element(ppr));

        let mut wr = XmlElement::new("w:r");
        let mut rpr = XmlElement::new("w:rPr");
        rpr.children.push(XmlNode::Element(XmlElement::new("w:b")));
        let mut col_el = XmlElement::new("w:color");
        col_el.set_attr("w:val", "FFFFFF");
        rpr.children.push(XmlNode::Element(col_el));
        let mut sz_el = XmlElement::new("w:sz");
        let hps = ((box_h / 30).clamp(16, 24)).to_string();
        sz_el.set_attr("w:val", hps);
        rpr.children.push(XmlNode::Element(sz_el));
        wr.children.push(XmlNode::Element(rpr));

        let mut wt = XmlElement::new("w:t");
        wt.children.push(XmlNode::Text(label.clone()));
        wr.children.push(XmlNode::Element(wt));
        wp.children.push(XmlNode::Element(wr));

        shapes.push(FlattenedShape {
            shape_id: (i as u16) * 2 + 1,
            doc_pr_name: format!("SmartArtNode{}", i + 1),
            group_depth: 0,
            bounds,
            grid_mask64: 0,
            contours: vec![TessellatedContour {
                points: pts,
                closed: true,
                fill_hex: Some(col.to_string()),
                stroke: None,
            }],
            arrowhead_polygons: Vec::new(),
            open_arrow_strokes: Vec::new(),
            textbox_rect: Some(bounds),
            textbox: Some(TextboxPayload {
                inset_left: Twip(80),
                inset_top: Twip(48),
                inset_right: Twip(80),
                inset_bottom: Twip(48),
                v_anchor: TextboxVAnchor::Middle,
                wrap_text: true,
                paragraph_elements: vec![wp],
            }),
        });

        cur_x += box_w;
        if i + 1 < n {
            cur_x += gap;
            let ah = (box_h * 38 / 100).max(160);
            let ay = box_y + (box_h - ah) / 2;
            let mut arrow_contours = tessellate_shape_geometry(
                &ShapeGeometry::Preset {
                    kind: PresetGeomKind::RightArrow,
                    adjustments: Vec::new(),
                },
                Twip(arrow_w),
                Twip(ah),
                &Some("9DC3E6".to_string()),
                &None,
            );
            for c in &mut arrow_contours {
                for p in &mut c.points {
                    p.x.0 += cur_x;
                    p.y.0 += ay;
                }
            }
            let ab = AabbTwip::from_xywh(Twip(cur_x), Twip(ay), Twip(arrow_w), Twip(ah));
            shapes.push(FlattenedShape {
                shape_id: (i as u16) * 2 + 2,
                doc_pr_name: format!("SmartArtArrow{}", i + 1),
                group_depth: 0,
                bounds: ab,
                grid_mask64: 0,
                contours: arrow_contours,
                arrowhead_polygons: Vec::new(),
                open_arrow_strokes: Vec::new(),
                textbox_rect: None,
                textbox: None,
            });
            cur_x += arrow_w + gap;
        }
    }

    let domain = AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, Twip(w), Twip(h)).inflate(Twip(40));
    for s in &mut shapes {
        s.grid_mask64 = s.bounds.inflate(Twip(90)).occupancy_mask_8x8(domain);
    }

    (
        dsp_rel_id,
        Some(DrawingScene {
            extent_width: Twip(w),
            extent_height: Twip(h),
            domain_bounds: domain,
            summary_flags: flags,
            shapes,
        }),
    )
}

pub fn extract_smartart_plain_tokens(el: &XmlElement) -> String {
    let mut parts: Vec<String> = Vec::new();
    collect_drawingml_t_nodes(el, &mut parts);
    parts.join(" ")
}

fn collect_drawingml_t_nodes(el: &XmlElement, out: &mut Vec<String>) {
    if el.local_name() == "t" && el.child_elements().next().is_none() {
        let s = el.text_concat();
        if !s.trim().is_empty() {
            out.push(s.trim().to_string());
        }
        return;
    }
    for c in el.child_elements() {
        collect_drawingml_t_nodes(c, out);
    }
}

fn convert_drawingml_a_p_to_w_p(
    ap: &XmlElement,
    default_color_hex: Option<&str>,
    max_hps_fit: i32,
) -> Option<XmlElement> {
    let mut wp = XmlElement::new("w:p");
    let mut ppr = XmlElement::new("w:pPr");
    let mut jc_val = "left";
    if let Some(appr) = ap.child_elements().find(|c| c.local_name() == "pPr") {
        jc_val = match appr.attr("algn") {
            Some("ctr") => "center",
            Some("r") => "right",
            Some("just") => "both",
            _ => "left",
        };
    }
    let mut jc = XmlElement::new("w:jc");
    jc.set_attr("w:val", jc_val);
    ppr.children.push(XmlNode::Element(jc));
    let mut sp = XmlElement::new("w:spacing");
    sp.set_attr("w:after", "0");
    ppr.children.push(XmlNode::Element(sp));
    wp.children.push(XmlNode::Element(ppr));

    let mut emitted_any = false;
    for child in ap.child_elements() {
        match child.local_name() {
            "r" | "fld" => {
                let txt = child
                    .child_elements()
                    .find(|x| x.local_name() == "t")
                    .map(|x| x.text_concat())
                    .unwrap_or_default();
                if txt.is_empty() {
                    continue;
                }
                let mut wr = XmlElement::new("w:r");
                let mut rpr = XmlElement::new("w:rPr");
                let mut run_col = default_color_hex.map(str::to_string);
                let mut hps = 20i32.min(max_hps_fit);
                if let Some(arpr) = child.child_elements().find(|x| x.local_name() == "rPr") {
                    if matches!(arpr.attr("b"), Some("1" | "true")) {
                        rpr.children.push(XmlNode::Element(XmlElement::new("w:b")));
                    }
                    if matches!(arpr.attr("i"), Some("1" | "true")) {
                        rpr.children.push(XmlNode::Element(XmlElement::new("w:i")));
                    }
                    if let Some(sz_100) = arpr.attr("sz").and_then(|v| v.parse::<i32>().ok()) {
                        hps = ((sz_100 + 25) / 50).clamp(12, max_hps_fit);
                    }
                    if let Some(sf) = arpr
                        .child_elements()
                        .find(|x| x.local_name() == "solidFill")
                    {
                        if let Some(c) = extract_drawingml_color_hex(sf) {
                            run_col = Some(c);
                        }
                    }
                }
                let mut sz_el = XmlElement::new("w:sz");
                sz_el.set_attr("w:val", hps.to_string());
                rpr.children.push(XmlNode::Element(sz_el));
                if let Some(chx) = run_col {
                    let mut col_el = XmlElement::new("w:color");
                    col_el.set_attr("w:val", chx);
                    rpr.children.push(XmlNode::Element(col_el));
                }
                wr.children.push(XmlNode::Element(rpr));
                let mut wt = XmlElement::new("w:t");
                wt.children.push(XmlNode::Text(txt));
                wr.children.push(XmlNode::Element(wt));
                wp.children.push(XmlNode::Element(wr));
                emitted_any = true;
            }
            "br" => {
                let mut wr = XmlElement::new("w:r");
                wr.children.push(XmlNode::Element(XmlElement::new("w:br")));
                wp.children.push(XmlNode::Element(wr));
                emitted_any = true;
            }
            _ => {}
        }
    }

    if emitted_any {
        Some(wp)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use docx4_xml::{parse_xml_str, XmlLimits};

    #[test]
    fn parses_nested_wpg_group_arrows_and_textbox_with_exact_vector_hit_testing() {
        let xml = r#"<w:drawing xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
          <wp:inline>
            <wp:extent cx="5080000" cy="1905000"/>
            <a:graphic>
              <a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup">
                <wpg:wgp>
                  <wpg:grpSpPr>
                    <a:xfrm>
                      <a:off x="0" y="0"/><a:ext cx="5080000" cy="1905000"/>
                      <a:chOff x="0" y="0"/><a:chExt cx="2540000" cy="952500"/>
                    </a:xfrm>
                  </wpg:grpSpPr>
                  <wps:wsp>
                    <wps:cNvPr id="10" name="ParserBox"/>
                    <wps:spPr>
                      <a:xfrm><a:off x="0" y="127000"/><a:ext cx="889000" cy="635000"/></a:xfrm>
                      <a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>
                      <a:solidFill><a:srgbClr val="DCE6F2"/></a:solidFill>
                      <a:ln w="12700"><a:solidFill><a:srgbClr val="1F4E79"/></a:solidFill></a:ln>
                    </wps:spPr>
                    <wps:txbx>
                      <w:txbxContent>
                        <w:p><w:r><w:t>DrawingML Box</w:t></w:r></w:p>
                      </w:txbxContent>
                    </wps:txbx>
                    <wps:bodyPr lIns="45720" tIns="45720" rIns="45720" bIns="45720" anchor="ctr"/>
                  </wps:wsp>
                  <wps:wsp>
                    <wps:cNvPr id="11" name="FlowArrow"/>
                    <wps:spPr>
                      <a:xfrm><a:off x="952500" y="317500"/><a:ext cx="635000" cy="254000"/></a:xfrm>
                      <a:prstGeom prst="rightArrow"><a:avLst/></a:prstGeom>
                      <a:solidFill><a:srgbClr val="2F5597"/></a:solidFill>
                    </wps:spPr>
                  </wps:wsp>
                  <wps:wsp>
                    <wps:cNvPr id="12" name="FeedbackConnector"/>
                    <wps:spPr>
                      <a:xfrm><a:off x="952500" y="762000"/><a:ext cx="635000" cy="0"/></a:xfrm>
                      <a:prstGeom prst="line"><a:avLst/></a:prstGeom>
                      <a:ln w="19050">
                        <a:solidFill><a:srgbClr val="C55A11"/></a:solidFill>
                        <a:prstDash val="dash"/>
                        <a:tailEnd type="stealth" w="lg" len="lg"/>
                      </a:ln>
                    </wps:spPr>
                  </wps:wsp>
                </wpg:wgp>
              </a:graphicData>
            </a:graphic>
          </wp:inline>
        </w:drawing>"#;

        let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let scene = parse_drawing_scene(&doc.root).expect("expected DrawingScene");
        assert_eq!(scene.extent_width, Twip(8000));
        assert_eq!(scene.extent_height, Twip(3000));
        assert_eq!(scene.shapes.len(), 3);
        assert_ne!(scene.summary_flags & BlockSummaryMask::HAS_GROUP_SHAPE, 0);
        assert_ne!(scene.summary_flags & BlockSummaryMask::HAS_TEXTBOX, 0);
        assert_ne!(scene.summary_flags & BlockSummaryMask::HAS_VECTOR_ARROW, 0);

        let hit_box = scene
            .hit_test_local(PointTwip::new(1400, 1200))
            .expect("hit ParserBox");
        assert_eq!(hit_box.shape_name, "ParserBox");
        assert!(hit_box.in_textbox_area);

        let hit_arrow = scene
            .hit_test_local(PointTwip::new(3800, 1400))
            .expect("hit FlowArrow");
        assert_eq!(hit_arrow.shape_name, "FlowArrow");

        assert_eq!(scene.shapes[2].arrowhead_polygons.len(), 1);
        let hit_conn = scene
            .hit_test_local(PointTwip::new(4200, 2400))
            .expect("hit FeedbackConnector");
        assert_eq!(hit_conn.shape_name, "FeedbackConnector");
    }

    #[test]
    fn phase5_showcase_feedback_bent_connector3_flipv_stealth_and_oval_trim_cleanly() {
        let xml = r#"<w:drawing xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
          <wp:inline><wp:extent cx="6450000" cy="420000"/>
            <a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
              <wps:wsp><wps:cNvPr id="406" name="FeedbackDashedConnector"/>
                <wps:spPr>
                  <a:xfrm flipV="1"><a:off x="0" y="0"/><a:ext cx="6450000" cy="420000"/></a:xfrm>
                  <a:prstGeom prst="bentConnector3"><a:avLst><a:gd name="adj1" fmla="val 50000"/></a:avLst></a:prstGeom>
                  <a:ln w="22225">
                    <a:solidFill><a:srgbClr val="DC2626"/></a:solidFill>
                    <a:prstDash val="dash"/>
                    <a:headEnd type="stealth" w="med" len="med"/>
                    <a:tailEnd type="oval" w="sm" len="sm"/>
                  </a:ln>
                </wps:spPr>
              </wps:wsp>
            </a:graphicData></a:graphic>
          </wp:inline>
        </w:drawing>"#;
        let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let scene = compile_drawing_scene(&doc.root).unwrap();
        let conn = &scene.shapes[0];
        assert_eq!(conn.arrowhead_polygons.len(), 2);
        let pts = &conn.contours[0].points;
        assert!(pts[0].y.0 > pts[pts.len() - 1].y.0);
        let stealth_poly = &conn.arrowhead_polygons[0].0;
        let stealth_tip = stealth_poly[0];
        let stealth_notch = stealth_poly[2];
        assert!(stealth_tip.x.0 < stealth_notch.x.0);
        assert!(pts[0].x.0 >= stealth_notch.x.0 - 2);
        let oval_poly = &conn.arrowhead_polygons[1].0;
        let oval_max_x = oval_poly.iter().map(|p| p.x.0).max().unwrap();
        assert!(pts[pts.len() - 1].x.0 < oval_max_x - 30);
    }

    #[test]
    fn connector_fliph_flips_tangents_and_trims_triangle_diamond_and_open_arrow() {
        let mut pts = vec![PointTwip::new(0, 0), PointTwip::new(1000, 0)];
        let mut filled = Vec::new();
        let mut open = Vec::new();
        let mut b = AabbTwip::from_points(&pts);
        apply_line_ends_and_trim(
            &mut pts,
            Twip(30),
            "1D4ED8",
            ArrowEndSpec {
                kind: ArrowHeadKind::Diamond,
                width_size: ArrowEndSize::Medium,
                len_size: ArrowEndSize::Medium,
            },
            ArrowEndSpec {
                kind: ArrowHeadKind::Triangle,
                width_size: ArrowEndSize::Large,
                len_size: ArrowEndSize::Large,
            },
            &mut filled,
            &mut open,
            &mut b,
        );
        assert_eq!(filled.len(), 2);
        assert!(pts[0].x.0 > 150);
        assert!(pts[1].x.0 < 800);

        let mut pts_open = vec![PointTwip::new(1000, 0), PointTwip::new(0, 0)];
        apply_line_ends_and_trim(
            &mut pts_open,
            Twip(32),
            "000000",
            ArrowEndSpec::default(),
            ArrowEndSpec {
                kind: ArrowHeadKind::OpenArrow,
                width_size: ArrowEndSize::Medium,
                len_size: ArrowEndSize::Medium,
            },
            &mut filled,
            &mut open,
            &mut b,
        );
        assert_eq!(open.len(), 1);
        assert!(pts_open[1].x.0 > 15);
    }

    #[test]
    fn formula_vm_evaluates_all_17_ooxml_operators_and_builtin_variables() {
        let mut env = FormulaEnv::new(1000.0, 500.0);
        assert_eq!(env.get_var("hc"), Some(500.0));
        assert_eq!(env.get_var("vc"), Some(250.0));
        assert_eq!(env.get_var("ss"), Some(500.0));
        assert_eq!(env.get_var("ls"), Some(1000.0));
        assert_eq!(env.get_var("wd4"), Some(250.0));
        assert_eq!(env.get_var("hd5"), Some(100.0));
        assert_eq!(env.get_var("cd4"), Some(5_400_000.0));
        assert_eq!(env.get_var("3cd4"), Some(16_200_000.0));

        assert!((apply_guide_op(GuideOp::MulDiv, 100.0, 3.0, 4.0) - 75.0).abs() < 1e-9);
        assert!((apply_guide_op(GuideOp::AddSub, 10.0, 5.0, 3.0) - 12.0).abs() < 1e-9);
        assert!((apply_guide_op(GuideOp::AddDiv, 10.0, 14.0, 6.0) - 4.0).abs() < 1e-9);
        assert_eq!(apply_guide_op(GuideOp::IfElse, 1.0, 42.0, 99.0), 42.0);
        assert_eq!(apply_guide_op(GuideOp::IfElse, -1.0, 42.0, 99.0), 99.0);
        assert_eq!(apply_guide_op(GuideOp::Abs, -17.5, 0.0, 0.0), 17.5);
        assert!((apply_guide_op(GuideOp::ArcTan2, 1.0, 1.0, 0.0) - 2_700_000.0).abs() < 1e-3);
        assert!((apply_guide_op(GuideOp::Cos, 100.0, 5_400_000.0, 0.0)).abs() < 1e-6);
        assert!((apply_guide_op(GuideOp::Sin, 100.0, 5_400_000.0, 0.0) - 100.0).abs() < 1e-6);
        assert!((apply_guide_op(GuideOp::Tan, 100.0, 2_700_000.0, 0.0) - 100.0).abs() < 1e-5);
        assert!((apply_guide_op(GuideOp::CosArcTan2, 10.0, 4.0, 3.0) - 8.0).abs() < 1e-6);
        assert!((apply_guide_op(GuideOp::SinArcTan2, 10.0, 4.0, 3.0) - 6.0).abs() < 1e-6);
        assert_eq!(apply_guide_op(GuideOp::Max, 4.0, 9.0, 0.0), 9.0);
        assert_eq!(apply_guide_op(GuideOp::Min, 4.0, 9.0, 0.0), 4.0);
        assert!((apply_guide_op(GuideOp::Mod, 3.0, 4.0, 12.0) - 13.0).abs() < 1e-9);
        assert_eq!(apply_guide_op(GuideOp::Pin, 10.0, 25.0, 20.0), 20.0);
        assert!((apply_guide_op(GuideOp::Sqrt, 81.0, 0.0, 0.0) - 9.0).abs() < 1e-9);
        assert_eq!(apply_guide_op(GuideOp::Val, 77.0, 0.0, 0.0), 77.0);
        env.set_var("adj", 25_000.0);
        let (op, args, cnt) = parse_guide_formula("*/ w adj 100000").unwrap();
        let res = env.eval_guide(&GuideDef {
            name: "dx".into(),
            op,
            args,
            arg_count: cnt,
        });
        assert!((res - 250.0).abs() < 1e-9);
    }

    #[test]
    fn cust_geom_with_guides_arc_to_text_rect_and_connection_sites_compiles() {
        let xml = r#"<w:drawing xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
          <wp:inline><wp:extent cx="1270000" cy="635000"/>
            <a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
              <wps:wsp><wps:cNvPr id="77" name="FormulaPill"/>
                <wps:spPr>
                  <a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm>
                  <a:custGeom>
                    <a:avLst><a:gd name="adj" fmla="val 50000"/></a:avLst>
                    <a:gdLst>
                      <a:gd name="r" fmla="*/ ss adj 100000"/>
                      <a:gd name="x1" fmla="+- w 0 r"/>
                    </a:gdLst>
                    <a:ahLst><a:ahXY gdRefX="adj" minX="0" maxX="50000"><a:pos x="r" y="0"/></a:ahXY></a:ahLst>
                    <a:cxnLst><a:cxn ang="0"><a:pos x="w" y="vc"/></a:cxn></a:cxnLst>
                    <a:rect l="r" t="t" r="x1" b="b"/>
                    <a:pathLst><a:path>
                      <a:moveTo><a:pt x="r" y="0"/></a:moveTo>
                      <a:lnTo><a:pt x="x1" y="0"/></a:lnTo>
                      <a:arcTo wR="r" hR="r" stAng="16200000" swAng="10800000"/>
                      <a:lnTo><a:pt x="r" y="h"/></a:lnTo>
                      <a:arcTo wR="r" hR="r" stAng="5400000" swAng="10800000"/>
                      <a:close/>
                    </a:path></a:pathLst>
                  </a:custGeom>
                  <a:solidFill><a:srgbClr val="2F5597"/></a:solidFill>
                </wps:spPr>
              </wps:wsp>
            </a:graphicData></a:graphic>
          </wp:inline>
        </w:drawing>"#;
        let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let scene = compile_drawing_scene(&doc.root).unwrap();
        assert_eq!(scene.shapes.len(), 1);
        assert!(scene.shapes[0].contours[0].points.len() >= 12);
        assert!(scene.shapes[0].contours[0].closed);
    }

    #[test]
    fn preset_stars_4_to_32_and_regular_polygons_generate_exact_vertex_counts() {
        for &(name, pts_expected) in &[
            ("star4", 8),
            ("star5", 10),
            ("star8", 16),
            ("star16", 32),
            ("star32", 64),
        ] {
            let kind = PresetGeomKind::from_prst_str(name);
            let cs = tessellate_shape_geometry(
                &ShapeGeometry::Preset {
                    kind,
                    adjustments: Vec::new(),
                },
                Twip(1000),
                Twip(1000),
                &Some("FFC000".into()),
                &None,
            );
            assert_eq!(cs[0].points.len(), pts_expected);
        }
        for &(name, sides) in &[
            ("pentagon", 5),
            ("heptagon", 7),
            ("octagon", 8),
            ("decagon", 10),
            ("dodecagon", 12),
        ] {
            let kind = PresetGeomKind::from_prst_str(name);
            let cs = tessellate_shape_geometry(
                &ShapeGeometry::Preset {
                    kind,
                    adjustments: Vec::new(),
                },
                Twip(1000),
                Twip(1000),
                &Some("4472C4".into()),
                &None,
            );
            assert_eq!(cs[0].points.len(), sides);
        }
    }

    #[test]
    fn preset_callouts_block_arrows_ribbons_braces_flowcharts_and_3d_shapes() {
        for &(name, min_contours) in &[
            ("wedgeRoundRectCallout", 1),
            ("wedgeEllipseCallout", 1),
            ("cloudCallout", 4),
            ("accentBorderCallout1", 3),
            ("accentBorderCallout3", 3),
            ("curvedRightArrow", 1),
            ("circularArrow", 1),
            ("uturnArrow", 1),
            ("quadArrow", 1),
            ("stripedRightArrow", 3),
            ("ribbon", 1),
            ("doubleWave", 1),
            ("bracePair", 2),
            ("bracketPair", 2),
            ("flowChartDocument", 1),
            ("flowChartPredefinedProcess", 3),
            ("flowChartMagneticDisk", 2),
            ("flowChartOr", 3),
            ("blockArc", 1),
            ("cube", 3),
            ("can", 2),
            ("bevel", 5),
            ("foldedCorner", 2),
        ] {
            let kind = PresetGeomKind::from_prst_str(name);
            let cs = tessellate_shape_geometry(
                &ShapeGeometry::Preset {
                    kind,
                    adjustments: Vec::new(),
                },
                Twip(1600),
                Twip(1200),
                &Some("5B9BD5".into()),
                &Some(StrokeStyleSpec::default()),
            );
            assert!(
                cs.len() >= min_contours,
                "preset {} contours {}",
                name,
                cs.len()
            );
        }
    }

    #[test]
    fn connector_topologies_bent_and_curved_2_to_5_tessellate_endpoints_accurately() {
        for topo in [
            ConnectorTopology::Bent2,
            ConnectorTopology::Bent3,
            ConnectorTopology::Bent4,
            ConnectorTopology::Bent5,
            ConnectorTopology::Curved2,
            ConnectorTopology::Curved3,
            ConnectorTopology::Curved4,
            ConnectorTopology::Curved5,
        ] {
            let pts = tessellate_connector_topology(topo, 2000, 1000, &[("adj1".into(), 40_000)]);
            assert_eq!(pts.first().copied(), Some(PointTwip::new(0, 0)));
            assert_eq!(pts.last().copied(), Some(PointTwip::new(2000, 1000)));
            assert!(pts.len() >= 3);
        }
    }

    #[test]
    fn astar_orthogonal_router_avoids_central_obstacle_box() {
        let start = ConnectorPort {
            point: PointTwip::new(0, 500),
            side: PortSide::Right,
        };
        let end = ConnectorPort {
            point: PointTwip::new(2000, 500),
            side: PortSide::Left,
        };
        let obs = AabbTwip::from_xywh(Twip(600), Twip(200), Twip(800), Twip(600));
        let path = route_orthogonal_avoiding_obstacles(start, end, &[obs], 100);
        assert_eq!(path.first().copied(), Some(start.point));
        assert_eq!(path.last().copied(), Some(end.point));
        assert!(path.len() >= 4);
        for seg in path.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            assert!(a.x == b.x || a.y == b.y);
            let mid = PointTwip::new((a.x.0 + b.x.0) / 2, (a.y.0 + b.y.0) / 2);
            assert!(
                !obs.contains(mid),
                "segment {:?}->{:?} crossed obstacle",
                a,
                b
            );
        }
    }

    #[test]
    fn paint_hsl_color_transforms_gradient_interpolation_and_pattern_fill() {
        let base = RgbaColor::from_hex("4472C4").unwrap();
        let (h, s, l) = rgb_to_hsl(base);
        let rt = hsl_to_rgb(h, s, l, 255);
        assert!((rt.r as i32 - base.r as i32).abs() <= 1);
        assert!((rt.g as i32 - base.g as i32).abs() <= 1);
        assert!((rt.b as i32 - base.b as i32).abs() <= 1);

        let tinted = apply_color_transform(base, ColorTransform::Tint(0.5));
        assert!(tinted.r > base.r && tinted.g > base.g);
        let shaded = apply_color_transform(base, ColorTransform::Shade(0.5));
        assert!(shaded.b < base.b);
        let lum_shifted = apply_color_transform(
            apply_color_transform(base, ColorTransform::LumMod(0.6)),
            ColorTransform::LumOff(0.4),
        );
        assert!(lum_shifted.r > base.r);

        let grad = GradientFill {
            kind: GradientKind::Linear { angle_deg: 0.0 },
            stops: vec![
                GradientStop {
                    pos: 0.0,
                    color: RgbaColor::rgb(0, 0, 0),
                },
                GradientStop {
                    pos: 1.0,
                    color: RgbaColor::rgb(200, 100, 50),
                },
            ],
        };
        let mid = grad.sample_at(0.5, 0.5);
        assert!((mid.r as i32 - 100).abs() <= 1 && (mid.g as i32 - 50).abs() <= 1);
        let bands = grad.tessellate_linear_bands(
            AabbTwip::from_xywh(Twip(0), Twip(0), Twip(1000), Twip(400)),
            8,
        );
        assert_eq!(bands.len(), 8);

        let patt = PatternFill {
            preset: PatternPreset::Pct50,
            fg: RgbaColor::rgb(0, 0, 0),
            bg: RgbaColor::rgb(255, 255, 255),
        };
        let avg = patt.blended_average_color();
        assert!((avg.r as i32 - 128).abs() <= 1);
    }

    #[test]
    fn effect_list_and_3d_scene_metadata_parse_and_project_shadow_glow_reflection() {
        let xml = r#"<a:spPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
          <a:effectLst>
            <a:outerShdw blurRad="50800" dist="38100" dir="2700000"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw>
            <a:innerShdw blurRad="38100" dist="25400" dir="5400000"><a:srgbClr val="112233"/></a:innerShdw>
            <a:glow rad="63500"><a:srgbClr val="FFC000"><a:alpha val="60000"/></a:srgbClr></a:glow>
            <a:softEdge rad="25400"/>
            <a:reflection blurRad="12700" stA="50000" endA="0" dist="12700" dir="5400000" fadeDir="5400000"/>
          </a:effectLst>
          <a:scene3d><a:camera prst="orthographicFront"><a:rot lat="600000" lon="1200000" rev="0"/></a:camera><a:lightRig rig="threePt"/></a:scene3d>
          <a:sp3d extrusionH="76200" contourW="12700"><a:bevelT w="63500" h="63500" prst="circle"/><a:extrusionClr><a:srgbClr val="2F5597"/></a:extrusionClr></a:sp3d>
        </a:spPr>"#;
        let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let eff_el = doc
            .root
            .child_elements()
            .find(|c| c.local_name() == "effectLst")
            .unwrap();
        let eff = parse_effect_list_xml(eff_el);
        assert!(
            eff.outer_shadow.is_some()
                && eff.inner_shadow.is_some()
                && eff.glow.is_some()
                && eff.soft_edge_twip.is_some()
                && eff.reflection.is_some()
        );
        let meta3d = parse_scene_3d_metadata(&doc.root).unwrap();
        assert_eq!(meta3d.camera_preset.as_deref(), Some("orthographicFront"));
        assert_eq!(meta3d.light_rig.as_deref(), Some("threePt"));
        assert!(meta3d.extrusion_twip.0 > 0 && meta3d.bevel_top.is_some());

        let rect = vec![
            PointTwip::new(0, 0),
            PointTwip::new(400, 0),
            PointTwip::new(400, 200),
            PointTwip::new(0, 200),
        ];
        let sh = project_outer_shadow_contour(&rect, eff.outer_shadow.as_ref().unwrap()).unwrap();
        assert!(sh.points[0].x.0 > 0 && sh.points[0].y.0 > 0);
        assert_eq!(
            project_glow_contours(&rect, eff.glow.as_ref().unwrap(), 3).len(),
            3
        );
        let refl = project_reflection_contour(
            &rect,
            eff.reflection.as_ref().unwrap(),
            RgbaColor::rgb(47, 85, 151),
        )
        .unwrap();
        assert!(refl.points[0].y.0 >= 200);
    }

    #[test]
    fn smartart_reingold_tilford_org_chart_and_all_diagram_layouts_compile_cleanly() {
        let root = SmartArtNode {
            id: "ceo".into(),
            label: "CEO".into(),
            children: vec![
                SmartArtNode {
                    id: "eng".into(),
                    label: "VP Eng".into(),
                    children: vec![
                        SmartArtNode::leaf("fe", "Frontend"),
                        SmartArtNode::leaf("be", "Backend"),
                    ],
                },
                SmartArtNode {
                    id: "ops".into(),
                    label: "VP Ops".into(),
                    children: vec![SmartArtNode::leaf("sre", "SRE")],
                },
            ],
        };
        let org_scene = compile_smartart_diagram(
            &SmartArtDiagramModel {
                layout: SmartArtLayoutKind::HierarchyOrgChart,
                roots: vec![root],
            },
            Twip(8600),
            Twip(4200),
        )
        .unwrap();
        let node_boxes: Vec<AabbTwip> = org_scene
            .shapes
            .iter()
            .filter_map(|s| s.textbox_rect)
            .collect();
        assert_eq!(node_boxes.len(), 6);
        for i in 0..node_boxes.len() {
            for j in (i + 1)..node_boxes.len() {
                let overlap = node_boxes[i].min_x.0 < node_boxes[j].max_x.0
                    && node_boxes[i].max_x.0 > node_boxes[j].min_x.0
                    && node_boxes[i].min_y.0 < node_boxes[j].max_y.0
                    && node_boxes[i].max_y.0 > node_boxes[j].min_y.0;
                assert!(!overlap, "org-chart boxes {} and {} overlapped", i, j);
            }
        }

        let leaves: Vec<SmartArtNode> = ["Plan", "Build", "Test", "Ship", "Core"]
            .iter()
            .enumerate()
            .map(|(i, s)| SmartArtNode::leaf(format!("n{}", i), *s))
            .collect();
        for layout in [
            SmartArtLayoutKind::ChevronProcess,
            SmartArtLayoutKind::BasicBlockList,
            SmartArtLayoutKind::Cycle,
            SmartArtLayoutKind::Matrix,
            SmartArtLayoutKind::Pyramid,
            SmartArtLayoutKind::Funnel,
            SmartArtLayoutKind::Timeline,
            SmartArtLayoutKind::Venn,
        ] {
            let sc = compile_smartart_diagram(
                &SmartArtDiagramModel {
                    layout,
                    roots: leaves.clone(),
                },
                Twip(8000),
                Twip(4000),
            )
            .unwrap();
            assert!(!sc.shapes.is_empty());
            assert!(sc.shapes.iter().any(|s| s.textbox.is_some()));
        }
    }

    #[test]
    fn smartart_dgm_data_model_parses_parent_child_hierarchy_connections() {
        let xml = r#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
          <dgm:ptLst>
            <dgm:pt modelId="doc" type="doc"/>
            <dgm:pt modelId="p1" type="node"><dgm:t><a:p><a:r><a:t>Director</a:t></a:r></a:p></dgm:t></dgm:pt>
            <dgm:pt modelId="p2" type="node"><dgm:t><a:p><a:r><a:t>Team A</a:t></a:r></a:p></dgm:t></dgm:pt>
            <dgm:pt modelId="p3" type="node"><dgm:t><a:p><a:r><a:t>Team B</a:t></a:r></a:p></dgm:t></dgm:pt>
          </dgm:ptLst>
          <dgm:cxnLst>
            <dgm:cxn type="parOf" srcId="p1" destId="p2" srcOrd="0"/>
            <dgm:cxn type="parOf" srcId="p1" destId="p3" srcOrd="1"/>
          </dgm:cxnLst>
        </dgm:dataModel>"#;
        let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let (_, scene_opt) = parse_smartart_dgm_data_model(&doc.root, Twip(7200), Twip(3600));
        let scene = scene_opt.unwrap();
        assert_eq!(
            scene.shapes.iter().filter(|s| s.textbox.is_some()).count(),
            3
        );
        assert!(scene
            .shapes
            .iter()
            .any(|s| s.doc_pr_name.starts_with("SmartArtConn")));
    }

    #[test]
    fn color_transform_xml_in_solid_fill_and_pattern_fill_wire_into_scene() {
        let xml = r#"<w:drawing xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
          <wp:inline><wp:extent cx="1270000" cy="635000"/>
            <a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
              <wps:wsp><wps:cNvPr id="91" name="TransformedFillBox"/>
                <wps:spPr>
                  <a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm>
                  <a:prstGeom prst="star5"><a:avLst/></a:prstGeom>
                  <a:solidFill><a:srgbClr val="0000FF"><a:tint val="50000"/></a:srgbClr></a:solidFill>
                </wps:spPr>
              </wps:wsp>
            </a:graphicData></a:graphic>
          </wp:inline>
        </w:drawing>"#;
        let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let scene = compile_drawing_scene(&doc.root).unwrap();
        assert_eq!(
            scene.shapes[0].contours[0].fill_hex.as_deref(),
            Some("8080FF")
        );
        assert_eq!(scene.shapes[0].contours[0].points.len(), 10);
    }

    #[test]
    fn multi_segment_polyline_trim_collapses_short_leading_segment_cleanly() {
        let mut pts = vec![
            PointTwip::new(0, 0),
            PointTwip::new(40, 0),
            PointTwip::new(40, 400),
            PointTwip::new(440, 400),
        ];
        trim_polyline_start(&mut pts, 100.0);
        assert_eq!(pts.len(), 3);
        assert_eq!(pts[0], PointTwip::new(40, 60));
        trim_polyline_end(&mut pts, 100.0);
        assert_eq!(pts.last().copied(), Some(PointTwip::new(340, 400)));
    }

    #[test]
    fn formula_vm_text_rect_connection_sites_and_adjust_handles_evaluate() {
        let xml = r#"<a:custGeom xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
          <a:avLst><a:gd name="adj" fmla="val 20000"/></a:avLst>
          <a:gdLst><a:gd name="dx" fmla="*/ w adj 100000"/><a:gd name="rx" fmla="+- w 0 dx"/></a:gdLst>
          <a:ahLst><a:ahPolar gdRefR="adj" minR="0" maxR="50000"><a:pos x="dx" y="vc"/></a:ahPolar></a:ahLst>
          <a:cxnLst><a:cxn ang="5400000"><a:pos x="hc" y="b"/></a:cxn></a:cxnLst>
          <a:rect l="dx" t="t" r="rx" b="b"/>
          <a:pathLst/>
        </a:custGeom>"#;
        let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let mut env = FormulaEnv::new(1000.0, 400.0);
        env.eval_guide_list(&parse_guide_list_xml(
            doc.root
                .child_elements()
                .find(|c| c.local_name() == "avLst")
                .unwrap(),
        ));
        env.eval_guide_list(&parse_guide_list_xml(
            doc.root
                .child_elements()
                .find(|c| c.local_name() == "gdLst")
                .unwrap(),
        ));
        let rect = eval_text_rect_from_xml(&doc.root, &env, Twip(1000), Twip(400)).unwrap();
        assert_eq!((rect.left.0, rect.right.0), (200, 800));
        let cxns = eval_connection_sites_from_xml(&doc.root, &env, Twip(1000), Twip(400));
        assert_eq!(cxns.len(), 1);
        assert_eq!(cxns[0].point, PointTwip::new(500, 400));
        assert!((cxns[0].angle_deg - 90.0).abs() < 1e-6);
        let ahs = eval_adjust_handles_from_xml(&doc.root, &env, Twip(1000), Twip(400));
        assert_eq!(ahs.len(), 1);
        assert!(ahs[0].is_polar);
    }

    #[test]
    fn gradient_radial_and_rectangular_sampling_and_pattern_tiles() {
        let rad = GradientFill {
            kind: GradientKind::Radial {
                center_u: 0.5,
                center_v: 0.5,
            },
            stops: vec![
                GradientStop {
                    pos: 0.0,
                    color: RgbaColor::rgb(255, 255, 255),
                },
                GradientStop {
                    pos: 1.0,
                    color: RgbaColor::rgb(0, 0, 0),
                },
            ],
        };
        assert_eq!(rad.sample_at(0.5, 0.5), RgbaColor::rgb(255, 255, 255));
        assert_eq!(rad.sample_at(0.0, 0.0), RgbaColor::rgb(0, 0, 0));
        let rect_g = GradientFill {
            kind: GradientKind::Rectangular {
                center_u: 0.5,
                center_v: 0.5,
            },
            stops: rad.stops.clone(),
        };
        assert_eq!(rect_g.sample_at(0.5, 0.5), RgbaColor::rgb(255, 255, 255));
        assert_eq!(rect_g.sample_at(1.0, 0.5), RgbaColor::rgb(0, 0, 0));
        let brick = PatternFill {
            preset: PatternPreset::Brick,
            fg: RgbaColor::rgb(200, 40, 40),
            bg: RgbaColor::rgb(255, 255, 255),
        };
        assert!(brick.sample_bit(0, 0) && !brick.sample_bit(2, 2));
    }

    #[test]
    fn preset_extended_scrolls_gear_sun_no_smoking_and_math_symbols() {
        for name in [
            "horizontalScroll",
            "verticalScroll",
            "gear6",
            "sun",
            "noSmoking",
            "teardrop",
            "pieWedge",
            "mathMinus",
            "mathMultiply",
            "mathEqual",
            "snip2SameRect",
            "round2SameRect",
            "flowChartMultidocument",
            "flowChartInternalStorage",
            "flowChartManualOperation",
        ] {
            let kind = PresetGeomKind::from_prst_str(name);
            let cs = tessellate_shape_geometry(
                &ShapeGeometry::Preset {
                    kind,
                    adjustments: Vec::new(),
                },
                Twip(1200),
                Twip(800),
                &Some("2F5597".into()),
                &None,
            );
            assert!(!cs.is_empty() && cs[0].points.len() >= 3, "preset {}", name);
        }
    }

    #[test]
    fn horizontal_zero_height_connector_remains_dead_level_under_fliph() {
        let xml = r#"<w:drawing xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
          <wp:inline><wp:extent cx="1270000" cy="63500"/>
            <a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
              <wps:wsp><wps:cNvPr id="99" name="LevelConn"/>
                <wps:spPr>
                  <a:xfrm flipH="1"><a:off x="0" y="0"/><a:ext cx="1270000" cy="0"/></a:xfrm>
                  <a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom>
                  <a:ln w="19050"><a:solidFill><a:srgbClr val="0F766E"/></a:solidFill><a:tailEnd type="stealth" w="med" len="med"/></a:ln>
                </wps:spPr>
              </wps:wsp>
            </a:graphicData></a:graphic>
          </wp:inline>
        </w:drawing>"#;
        let doc = parse_xml_str(xml, &XmlLimits::default()).unwrap();
        let scene = compile_drawing_scene(&doc.root).unwrap();
        let pts = &scene.shapes[0].contours[0].points;
        assert_eq!(pts[0].y, pts[1].y);
        assert!(pts[0].x.0 > pts[1].x.0);
        let tip = scene.shapes[0].arrowhead_polygons[0].0[0];
        assert!(tip.x.0 < pts[1].x.0);
    }
}
