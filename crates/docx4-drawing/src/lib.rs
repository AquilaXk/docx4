// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust DrawingML (`wps:wsp`, `wpg:wgp`, `a:prstGeom`, `a:custGeom`, `wps:txbx`) vector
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

pub mod scene_parser;
pub mod smartart;
pub mod tessellate;
pub use scene_parser::{compile_drawing_scene, parse_drawing_scene};
pub use smartart::{
    extract_smartart_plain_tokens, parse_smartart_dgm_data_model, parse_smartart_dsp_drawing,
};
pub use tessellate::{min_dist_to_polyline, point_in_polygon_nonzero, tessellate_shape_geometry};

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
