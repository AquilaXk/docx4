#![allow(unused_imports)]
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Floating anchors, headers/footers, footnotes, margin comments, math/chart/drawing command builders.

#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::ops::ControlFlow;
use std::sync::Arc;

use crate::*;
use docx4_chart::{
    compile_chart_layout_with_theme, ChartPrimitive, ChartSpaceModel, ChartTextAlign, CompiledChart,
};
use docx4_drawing::{DrawingScene, TextboxVAnchor};
use docx4_fields::{FieldEvalContext, ParsedField, TocHeadingEntry};
use docx4_image::DecodedImage;
use docx4_model::{
    extract_child_runs_from_element, extract_drawing_spec, parse_block, Block, CellVAlign,
    CommentsStory, DrawingSpec, HeaderFooterSlot, HeaderFooterStory, InlineNode, Justification,
    LineRule, ModelBorderEdge, NotesStory, Paragraph, Run, RunItem, SectPr, SectionBreakKind,
    TabLeaderKind, TabStopKind, Table, VMergeState, VertAlignRun, WordDocument,
};
use docx4_numbering::{NumberingEvaluator, NumberingSheet, ResolvedListMarker};
use docx4_omml::{
    layout_math_expr, parse_omath_expr, parse_omath_para, LaidOutMath, MathAtomRole,
    MathJustification, MathMetricsOracle, MathPrimitive,
};
use docx4_style::{
    resolve_tc_border_conflict, BorderSpec, ResolvedParagraphStyle, ResolvedRunStyle, StyleSheet,
};
use docx4_ttf::TrueTypeFont;
use docx4_units::{
    AabbTwip, BlockSummaryMask, DashPatternBits, FenwickIndex, FieldDirtyMask, HalfPt, PointTwip,
    Twip,
};
use docx4_xml::{XmlElement, XmlNode};

use crate::engine_cache::*;
use crate::line_emit::*;
use crate::paragraph_layout::*;
use crate::table_layout::*;

pub(crate) fn compute_available_width_at_y(
    col_left: Twip,
    col_width: Twip,
    y_top: Twip,
    band_h: Twip,
    anchors: &[crate::floating_exclusion::ResolvedFloatingAnchor],
) -> Option<(Twip, Twip)> {
    if anchors.is_empty() {
        return Some((col_left, col_width));
    }
    crate::floating_exclusion::select_best_line_corridor(
        col_left,
        col_width,
        y_top,
        band_h.max(Twip(200)),
        anchors,
    )
    .filter(|(_, w)| w.0 >= 720)
}

pub(crate) struct LayoutFontMathOracle<'a> {
    pub(crate) fonts: &'a dyn FontMetricsProvider,
    pub(crate) has_loaded_ttf: bool,
}

impl<'a> LayoutFontMathOracle<'a> {
    pub(crate) fn new(fonts: &'a dyn FontMetricsProvider) -> Self {
        let has_loaded_ttf = fonts.resolve_ttf("Carlito", false, 'A').is_some();
        Self {
            fonts,
            has_loaded_ttf,
        }
    }
}

impl MathMetricsOracle for LayoutFontMathOracle<'_> {
    fn glyph_advance_twip(
        &self,
        font_family: &str,
        bold: bool,
        ch: char,
        size_hps: HalfPt,
    ) -> Twip {
        self.fonts
            .char_advance_twip(font_family, bold, ch, size_hps)
    }

    fn vertical_ascent_descent_twip(
        &self,
        font_family: &str,
        bold: bool,
        size_hps: HalfPt,
    ) -> (Twip, Twip) {
        let (asc, desc, _) = self
            .fonts
            .vertical_metrics(font_family, bold)
            .scaled_vertical_twips(size_hps);
        (asc, desc)
    }

    fn has_glyph(&self, font_family: &str, bold: bool, ch: char) -> bool {
        if let Some(ttf) = self.fonts.resolve_ttf(font_family, bold, ch) {
            ttf.glyph_id(ch) != 0
        } else if !self.has_loaded_ttf {
            ch.is_ascii()
        } else {
            false
        }
    }
}

pub(crate) fn translate_draw_cmd(cmd: &DrawCmd, dx: Twip, dy: Twip, clamp_min_x: bool) -> DrawCmd {
    match cmd {
        DrawCmd::FillRect {
            x,
            y,
            w,
            h,
            rgba_hex,
        } => DrawCmd::FillRect {
            x: if clamp_min_x {
                Twip((dx.0 + x.0).max(60))
            } else {
                dx + *x
            },
            y: dy + *y,
            w: *w,
            h: *h,
            rgba_hex: rgba_hex.clone(),
        },
        DrawCmd::StrokeRect {
            x,
            y,
            w,
            h,
            stroke_twip,
            rgba_hex,
        } => DrawCmd::StrokeRect {
            x: dx + *x,
            y: dy + *y,
            w: *w,
            h: *h,
            stroke_twip: *stroke_twip,
            rgba_hex: rgba_hex.clone(),
        },
        DrawCmd::FillRoundedRect {
            x,
            y,
            w,
            h,
            radius_twip,
            fill_hex,
            stroke_hex,
            stroke_twip,
        } => DrawCmd::FillRoundedRect {
            x: dx + *x,
            y: dy + *y,
            w: *w,
            h: *h,
            radius_twip: *radius_twip,
            fill_hex: fill_hex.clone(),
            stroke_hex: stroke_hex.clone(),
            stroke_twip: *stroke_twip,
        },
        DrawCmd::DrawImage { x, y, w, h, image } => DrawCmd::DrawImage {
            x: dx + *x,
            y: dy + *y,
            w: *w,
            h: *h,
            image: Arc::clone(image),
        },
        DrawCmd::DrawLine {
            x0,
            y0,
            x1,
            y1,
            stroke_twip,
            rgba_hex,
        } => DrawCmd::DrawLine {
            x0: dx + *x0,
            y0: dy + *y0,
            x1: dx + *x1,
            y1: dy + *y1,
            stroke_twip: *stroke_twip,
            rgba_hex: rgba_hex.clone(),
        },
        DrawCmd::DrawGlyphCluster {
            font_family,
            size_hps,
            bold,
            italic,
            color_hex,
            x,
            baseline_y,
            text,
        } => DrawCmd::DrawGlyphCluster {
            font_family: font_family.clone(),
            size_hps: *size_hps,
            bold: *bold,
            italic: *italic,
            color_hex: color_hex.clone(),
            x: dx + *x,
            baseline_y: dy + *baseline_y,
            text: text.clone(),
        },
        DrawCmd::FillPolygon { points, fill_hex } => DrawCmd::FillPolygon {
            points: points.iter().map(|pt| pt.translate(dx, dy)).collect(),
            fill_hex: fill_hex.clone(),
        },
        DrawCmd::StrokePolyline {
            points,
            closed,
            stroke_twip,
            dash,
            rgba_hex,
        } => DrawCmd::StrokePolyline {
            points: points.iter().map(|pt| pt.translate(dx, dy)).collect(),
            closed: *closed,
            stroke_twip: *stroke_twip,
            dash: *dash,
            rgba_hex: rgba_hex.clone(),
        },
    }
}

pub(crate) fn emit_math_primitives_to_cmds(
    cmds: &mut Vec<DrawCmd>,
    origin_x: Twip,
    baseline_y: Twip,
    math: &LaidOutMath,
) {
    for prim in &math.primitives {
        match prim {
            MathPrimitive::Glyph {
                ch,
                font_family,
                size_hps,
                bold,
                italic,
                color_hex,
                x,
                baseline_y: by,
                ..
            } => {
                cmds.push(DrawCmd::DrawGlyphCluster {
                    font_family: font_family.clone(),
                    size_hps: *size_hps,
                    bold: *bold,
                    italic: *italic,
                    color_hex: color_hex.clone(),
                    x: origin_x + *x,
                    baseline_y: baseline_y + *by,
                    text: ch.to_string(),
                });
            }
            MathPrimitive::RuleRect {
                x,
                y,
                w,
                h,
                color_hex,
            } => {
                cmds.push(DrawCmd::FillRect {
                    x: origin_x + *x,
                    y: baseline_y + *y,
                    w: *w,
                    h: *h,
                    rgba_hex: color_hex.clone(),
                });
            }
            MathPrimitive::Polygon { points, fill_hex } => {
                cmds.push(DrawCmd::FillPolygon {
                    points: points
                        .iter()
                        .map(|pt| pt.translate(origin_x, baseline_y))
                        .collect(),
                    fill_hex: fill_hex.clone(),
                });
            }
            MathPrimitive::Polyline {
                points,
                stroke_twip,
                color_hex,
            } => {
                cmds.push(DrawCmd::StrokePolyline {
                    points: points
                        .iter()
                        .map(|pt| pt.translate(origin_x, baseline_y))
                        .collect(),
                    closed: false,
                    stroke_twip: *stroke_twip,
                    dash: DashPatternBits::SOLID,
                    rgba_hex: color_hex.clone(),
                });
            }
        }
    }
}

pub(crate) fn build_chart_draw_cmds(
    compiled: &CompiledChart,
    origin_x: Twip,
    origin_y: Twip,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
) -> Vec<DrawCmd> {
    let mut out = Vec::with_capacity(compiled.primitives.len() + 16);
    let def_rs = styles.resolve_run(
        &docx4_model::ParagraphProps::default(),
        &docx4_model::RunProps::default(),
        None,
    );
    for prim in &compiled.primitives {
        match prim {
            ChartPrimitive::FillRect {
                x,
                y,
                w,
                h,
                fill_hex,
            } => {
                out.push(DrawCmd::FillRect {
                    x: origin_x + *x,
                    y: origin_y + *y,
                    w: *w,
                    h: *h,
                    rgba_hex: fill_hex.clone(),
                });
            }
            ChartPrimitive::StrokeRect {
                x,
                y,
                w,
                h,
                stroke_twip,
                stroke_hex,
            } => {
                out.push(DrawCmd::StrokeRect {
                    x: origin_x + *x,
                    y: origin_y + *y,
                    w: *w,
                    h: *h,
                    stroke_twip: *stroke_twip,
                    rgba_hex: stroke_hex.clone(),
                });
            }
            ChartPrimitive::FillPolygon { points, fill_hex } => {
                out.push(DrawCmd::FillPolygon {
                    points: points
                        .iter()
                        .map(|p| p.translate(origin_x, origin_y))
                        .collect(),
                    fill_hex: fill_hex.clone(),
                });
            }
            ChartPrimitive::StrokePolyline {
                points,
                closed,
                stroke_twip,
                dash,
                stroke_hex,
            } => {
                out.push(DrawCmd::StrokePolyline {
                    points: points
                        .iter()
                        .map(|p| p.translate(origin_x, origin_y))
                        .collect(),
                    closed: *closed,
                    stroke_twip: *stroke_twip,
                    dash: *dash,
                    rgba_hex: stroke_hex.clone(),
                });
            }
            ChartPrimitive::Text {
                x,
                baseline_y,
                align,
                size_hps,
                bold,
                color_hex,
                text,
            } => {
                if text.is_empty() {
                    continue;
                }
                let mut runs: Vec<(String, String, i32)> = Vec::new();
                let mut total_w = 0i32;
                for ch in text.chars() {
                    let ff = styles.font_for_char(&def_rs, ch);
                    let adv = fonts.char_advance_twip(&ff, *bold, ch, *size_hps).0;
                    total_w += adv;
                    if let Some(last) = runs.last_mut() {
                        if last.0 == ff {
                            last.1.push(ch);
                            last.2 += adv;
                            continue;
                        }
                    }
                    runs.push((ff, ch.to_string(), adv));
                }
                let start_x = match align {
                    ChartTextAlign::Left => origin_x.0 + x.0,
                    ChartTextAlign::Center => origin_x.0 + x.0 - total_w / 2,
                    ChartTextAlign::Right => origin_x.0 + x.0 - total_w,
                };
                let mut pen_x = start_x;
                for (ff, seg_txt, seg_w) in runs {
                    out.push(DrawCmd::DrawGlyphCluster {
                        font_family: ff,
                        size_hps: *size_hps,
                        bold: *bold,
                        italic: false,
                        color_hex: color_hex.clone(),
                        x: Twip(pen_x),
                        baseline_y: origin_y + *baseline_y,
                        text: seg_txt,
                    });
                    pen_x += seg_w;
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_drawing_scene_cmds_and_textboxes(
    block_index: usize,
    scene: &DrawingScene,
    origin_x: Twip,
    origin_y: Twip,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    visual_assets: VisualAssets<'_>,
    out_cmds: &mut Vec<DrawCmd>,
    out_textbox_lines: &mut Vec<PlacedLineRef>,
) {
    let mut dummy_fctx = FieldEvalContext::new();
    for shape in &scene.shapes {
        for contour in &shape.contours {
            if contour.points.len() < 2 {
                continue;
            }
            let pts: Vec<PointTwip> = contour
                .points
                .iter()
                .map(|p| p.translate(origin_x, origin_y))
                .collect();
            if contour.closed {
                if let Some(fill_hex) = &contour.fill_hex {
                    out_cmds.push(DrawCmd::FillPolygon {
                        points: pts.clone(),
                        fill_hex: fill_hex.clone(),
                    });
                }
            }
            if let Some((stroke_hex, stroke_w, dash)) = &contour.stroke {
                out_cmds.push(DrawCmd::StrokePolyline {
                    points: pts,
                    closed: contour.closed,
                    stroke_twip: *stroke_w,
                    dash: *dash,
                    rgba_hex: stroke_hex.clone(),
                });
            }
        }
        for (poly, fill_hex) in &shape.arrowhead_polygons {
            if poly.len() >= 3 {
                out_cmds.push(DrawCmd::FillPolygon {
                    points: poly
                        .iter()
                        .map(|p| p.translate(origin_x, origin_y))
                        .collect(),
                    fill_hex: fill_hex.clone(),
                });
            }
        }
        for (pts, stroke_hex, stroke_w) in &shape.open_arrow_strokes {
            if pts.len() >= 2 {
                out_cmds.push(DrawCmd::StrokePolyline {
                    points: pts
                        .iter()
                        .map(|p| p.translate(origin_x, origin_y))
                        .collect(),
                    closed: false,
                    stroke_twip: *stroke_w,
                    dash: DashPatternBits::SOLID,
                    rgba_hex: stroke_hex.clone(),
                });
            }
        }

        if let (Some(tb_rect), Some(tb)) = (shape.textbox_rect, &shape.textbox) {
            let inner_x = origin_x + tb_rect.min_x + tb.inset_left;
            let inner_top = origin_y + tb_rect.min_y + tb.inset_top;
            let inner_w = Twip((tb_rect.width().0 - tb.inset_left.0 - tb.inset_right.0).max(160));
            let avail_h = (tb_rect.height().0 - tb.inset_top.0 - tb.inset_bottom.0).max(0);

            if shape.doc_pr_name.to_ascii_lowercase().contains("wordart") {
                if let Some(first_el) = tb.paragraph_elements.first() {
                    if let Block::Paragraph(wp) = parse_block(first_el) {
                        let txt = wp.plain_text();
                        let rs =
                            styles.resolve_run(&wp.props, &docx4_model::RunProps::default(), None);
                        if crate::paragraph_layout_passes::emit_warped_wordart_text(
                            &txt,
                            "textArchUp",
                            inner_x,
                            inner_top,
                            inner_w,
                            Twip(avail_h.max(240)),
                            &rs,
                            styles,
                            fonts,
                            out_cmds,
                        ) {
                            continue;
                        }
                    }
                }
            }

            let mut shaped_paras: Vec<(u16, CachedParagraphLayout)> = Vec::new();
            let mut total_h = 0i32;
            let mut line_heights_for_chain = Vec::new();
            for (p_idx, p_el) in tb.paragraph_elements.iter().enumerate() {
                if let Block::Paragraph(inner_p) = parse_block(p_el) {
                    let pl = layout_paragraph_full(
                        &inner_p,
                        styles,
                        fonts,
                        if tb.wrap_text { inner_w } else { Twip(20_000) },
                        None,
                        compat_mode,
                        markup_mode,
                        None,
                        visual_assets,
                        &mut dummy_fctx,
                    );
                    if !shaped_paras.is_empty() {
                        total_h += pl.space_before.0.max(0);
                    }
                    for l in &pl.lines {
                        total_h += l.height_twip.0;
                        line_heights_for_chain.push(l.height_twip);
                    }
                    total_h += pl.space_after.0.clamp(0, 120);
                    shaped_paras.push((p_idx as u16, pl));
                }
            }
            let max_frame_lines = if total_h > avail_h
                && avail_h > 0
                && !line_heights_for_chain.is_empty()
            {
                let frame = crate::textbox_chain::LinkedTextboxFrame {
                    chain_id: shape.shape_id as u32,
                    seq: 0,
                    page_index: 0,
                    content_box: AabbTwip::from_xywh(inner_x, inner_top, inner_w, Twip(avail_h)),
                };
                let alloc = crate::paragraph_layout_passes::allocate_linked_textbox_story(
                    shape.shape_id as u32,
                    &[frame],
                    &line_heights_for_chain,
                );
                alloc
                    .first()
                    .map(|a| a.2)
                    .unwrap_or(line_heights_for_chain.len())
            } else {
                line_heights_for_chain.len()
            };

            let extra_y = match tb.v_anchor {
                TextboxVAnchor::Top => 0,
                TextboxVAnchor::Middle => ((avail_h - total_h).max(0)) / 2,
                TextboxVAnchor::Bottom => (avail_h - total_h).max(0),
            };
            let mut cy = inner_top + Twip(extra_y);
            let mut emitted_tb_lines = 0usize;
            for (i, (p_idx, pl)) in shaped_paras.iter().enumerate() {
                if emitted_tb_lines >= max_frame_lines && max_frame_lines > 0 {
                    break;
                }
                if i > 0 {
                    cy += Twip(pl.space_before.0.max(0));
                }
                let tag = HitContainerTag::textbox(shape.shape_id, *p_idx, shape.group_depth);
                for (l_idx, line) in pl.lines.iter().enumerate() {
                    if emitted_tb_lines >= max_frame_lines && max_frame_lines > 0 {
                        break;
                    }
                    for cmd in &line.prebuilt_cmds {
                        out_cmds.push(translate_draw_cmd(cmd, inner_x, cy, false));
                    }
                    out_textbox_lines.push(PlacedLineRef {
                        block_index,
                        line_index: l_idx,
                        container: tag,
                        origin_x: inner_x,
                        y_top: cy,
                        line: Arc::clone(line),
                    });
                    cy += line.height_twip;
                    emitted_tb_lines += 1;
                }
                cy += Twip(pl.space_after.0.clamp(0, 120));
            }
        }
    }
}

pub(crate) type PaginationResumeSlice<'a> = (
    usize,
    &'a PageBoundaryCheckpoint,
    &'a [Arc<PageDisplayList>],
    &'a [Option<Arc<PageBoundaryCheckpoint>>],
    usize,
    isize,
);

pub(crate) type PaginationCoreResult = (
    Vec<Arc<PageDisplayList>>,
    Vec<Option<Arc<PageBoundaryCheckpoint>>>,
    FieldDirtyMask,
    FieldEvalContext,
    Option<(usize, usize, usize)>,
);

#[allow(clippy::too_many_arguments)]
pub(crate) fn place_floating_anchor_on_page(
    block_index: usize,
    ds: &DrawingSpec,
    sect: &SectPr,
    col_left: Twip,
    col_width: Twip,
    cur_y: Twip,
    visual_assets: VisualAssets<'_>,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    cur_page: &mut PageDisplayList,
    foreground_cmds: &mut Vec<DrawCmd>,
    active_anchors: &mut Vec<crate::floating_exclusion::ResolvedFloatingAnchor>,
) {
    let resolved_anchor = crate::floating_exclusion::resolve_floating_anchor_placement(
        ds,
        sect,
        col_left,
        col_width,
        cur_y,
        cur_page.page_index % 2 == 1,
        active_anchors,
    );
    let ax = resolved_anchor.x;
    let ay = resolved_anchor.y;

    let target_cmds = if ds.behind_doc {
        &mut cur_page.commands
    } else {
        foreground_cmds
    };

    let resolved_scene: Option<Arc<DrawingScene>> = ds
        .diagram_data_rel_id
        .as_deref()
        .and_then(|drid| visual_assets.get_smartart(drid).cloned())
        .or_else(|| ds.vector_scene.as_ref().map(|s| Arc::new(s.clone())));

    if let Some(rid) = &ds.embed_rel_id {
        if let Some(img) = visual_assets.get_image(rid) {
            target_cmds.push(DrawCmd::DrawImage {
                x: ax,
                y: ay,
                w: ds.width_twip,
                h: ds.height_twip,
                image: Arc::clone(img),
            });
        } else {
            target_cmds.push(DrawCmd::FillRoundedRect {
                x: ax,
                y: ay,
                w: ds.width_twip,
                h: ds.height_twip,
                radius_twip: Twip(80),
                fill_hex: Some("EEF2F6".to_string()),
                stroke_hex: Some("94A3B8".to_string()),
                stroke_twip: Twip(16),
            });
        }
    } else if let Some(crid) = &ds.chart_rel_id {
        if let Some(cmodel) = visual_assets.get_chart(crid) {
            let compiled = Arc::new(compile_chart_layout_with_theme(
                cmodel,
                ds.width_twip,
                ds.height_twip,
                |sc| {
                    styles
                        .theme_palette
                        .colors
                        .get(sc)
                        .map(|rgb| format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
                },
            ));
            let cmds = build_chart_draw_cmds(&compiled, ax, ay, styles, fonts);
            target_cmds.extend(cmds);
            cur_page.placed_charts.push(PlacedChartRef {
                block_index,
                origin_x: ax,
                origin_y: ay,
                page_bounds: AabbTwip::from_xywh(ax, ay, compiled.width_twip, compiled.height_twip),
                chart: compiled,
            });
        }
    } else if let Some(scene_arc) = resolved_scene.clone() {
        let mut tb_lines = Vec::new();
        build_drawing_scene_cmds_and_textboxes(
            block_index,
            &scene_arc,
            ax,
            ay,
            styles,
            fonts,
            compat_mode,
            markup_mode,
            visual_assets,
            target_cmds,
            &mut tb_lines,
        );
        cur_page.placed_lines.extend(tb_lines);
        cur_page.placed_shapes.push(PlacedVectorShapeRef {
            block_index,
            origin_x: ax,
            origin_y: ay,
            page_bounds: AabbTwip {
                min_x: ax + scene_arc.domain_bounds.min_x,
                min_y: ay + scene_arc.domain_bounds.min_y,
                max_x: ax + scene_arc.domain_bounds.max_x,
                max_y: ay + scene_arc.domain_bounds.max_y,
            },
            scene: scene_arc,
        });
    } else if ds.diagram_data_rel_id.is_some() {
        crate::paragraph_layout_passes::emit_algorithmic_smartart_fallback(
            crate::smartart_algorithms::SmartArtLayoutFamily::LinearProcess,
            &[],
            ax,
            ay,
            ds.width_twip,
            ds.height_twip,
            styles,
            fonts,
            target_cmds,
        );
    } else if (ds.shape_fill_hex.is_some() || ds.shape_stroke_hex.is_some())
        && !crate::paragraph_layout_passes::emit_parametric_preset_shape(
            "roundRect",
            ax,
            ay,
            ds.width_twip,
            ds.height_twip,
            &[16_667],
            ds.shape_fill_hex.as_deref(),
            ds.shape_stroke_hex.as_deref(),
            Twip(20),
            target_cmds,
        )
    {
        target_cmds.push(DrawCmd::FillRoundedRect {
            x: ax,
            y: ay,
            w: ds.width_twip,
            h: ds.height_twip,
            radius_twip: Twip(120),
            fill_hex: ds.shape_fill_hex.clone(),
            stroke_hex: ds.shape_stroke_hex.clone(),
            stroke_twip: Twip(20),
        });
    }

    if resolved_scene.is_none() && ds.chart_rel_id.is_none() {
        if let Some(cap) = &ds.caption_text {
            let mut fake_p = Paragraph::default();
            fake_p.inlines.push(InlineNode::Run(Run {
                attrs: Vec::new(),
                props: Default::default(),
                items: vec![RunItem::Text(cap.clone())],
            }));
            let mut dummy_fctx = FieldEvalContext::new();
            let cap_layout = layout_paragraph_full(
                &fake_p,
                styles,
                fonts,
                Twip((ds.width_twip.0 - 240).max(360)),
                None,
                compat_mode,
                MarkupViewMode::FinalAccepted,
                None,
                visual_assets,
                &mut dummy_fctx,
            );
            let mut cy = ay + Twip(120);
            for line in &cap_layout.lines {
                for cmd in &line.prebuilt_cmds {
                    target_cmds.push(translate_draw_cmd(cmd, ax + Twip(120), cy, false));
                }
                cy += line.height_twip;
            }
        }
    }

    active_anchors.push(resolved_anchor);
}

pub(crate) fn detect_heading_outline_level(p: &Paragraph) -> Option<u8> {
    if let Some(ol) = p.props.outline_lvl {
        if ol < 9 {
            return Some(ol + 1);
        }
    }
    if let Some(sid) = &p.props.style_id {
        let low = sid.to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("heading") {
            if let Ok(n) = rest.trim().parse::<u8>() {
                if (1..=9).contains(&n) {
                    return Some(n);
                }
            }
        }
    }
    None
}

pub(crate) fn select_header_or_footer<'a>(
    sect: &SectPr,
    page_idx: usize,
    want_footer: bool,
    even_and_odd: bool,
    map: &'a HashMap<String, HeaderFooterStory>,
) -> Option<&'a HeaderFooterStory> {
    let target_slot = if page_idx == 0 && sect.title_pg {
        HeaderFooterSlot::First
    } else if even_and_odd && (page_idx % 2 == 1) {
        HeaderFooterSlot::Even
    } else {
        HeaderFooterSlot::Default
    };

    let find_slot = |slot: HeaderFooterSlot| -> Option<&'a HeaderFooterStory> {
        for r in &sect.header_footer_refs {
            if r.is_footer == want_footer && r.slot == slot {
                if let Some(story) = map.get(&r.rel_id) {
                    return Some(story);
                }
            }
        }
        None
    };

    find_slot(target_slot).or_else(|| find_slot(HeaderFooterSlot::Default))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn measure_new_footnotes_height(
    line_fn_ids: &[i32],
    already_on_page: &[i32],
    footnotes: Option<&NotesStory>,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    body_width: Twip,
    compat_mode: CompatibilityMode,
) -> i32 {
    if line_fn_ids.is_empty() {
        return 0;
    }
    let notes_story = match footnotes {
        Some(ns) => ns,
        None => return 0,
    };
    let mut added = if already_on_page.is_empty() { 180 } else { 0 };
    let mut fctx = FieldEvalContext::new();
    for &id in line_fn_ids {
        if already_on_page.contains(&id) {
            continue;
        }
        if let Some(entry) = notes_story.notes.get(&id) {
            for b in &entry.blocks {
                if let Block::Paragraph(p) = b {
                    let pl = layout_paragraph_full(
                        p,
                        styles,
                        fonts,
                        body_width,
                        None,
                        compat_mode,
                        MarkupViewMode::FinalAccepted,
                        None,
                        VisualAssets::default(),
                        &mut fctx,
                    );
                    added += pl.lines.iter().map(|l| l.height_twip.0).sum::<i32>();
                }
            }
        }
    }
    added
}

pub(crate) fn emit_optional_border_edge(
    cmds: &mut Vec<DrawCmd>,
    styles: &StyleSheet,
    edge_opt: Option<&ModelBorderEdge>,
    x0: Twip,
    y0: Twip,
    x1: Twip,
    y1: Twip,
) {
    let edge = match edge_opt {
        Some(e) if !e.is_none_or_nil() => e,
        _ => return,
    };
    let spec = styles.model_border_to_spec(edge, false);
    if spec.style_rank == 0 {
        return;
    }
    emit_resolved_border_segment(cmds, &spec, &edge.val, x0, y0, x1, y1);
}

pub(crate) fn emit_resolved_border_segment(
    cmds: &mut Vec<DrawCmd>,
    spec: &BorderSpec,
    val_name: &str,
    x0: Twip,
    y0: Twip,
    x1: Twip,
    y1: Twip,
) {
    if spec.style_rank == 0 {
        return;
    }
    let hex = format!(
        "{:02X}{:02X}{:02X}",
        spec.color_rgb[0], spec.color_rgb[1], spec.color_rgb[2]
    );
    let stroke = Twip(((spec.size_eighth_pt.0 * 20) / 8).max(10));
    if val_name == "double" || spec.style_rank == 5 {
        let thin = Twip((stroke.0 / 2).max(10));
        let off = Twip((thin.0 + 16).max(20));
        if y0 == y1 {
            cmds.push(DrawCmd::DrawLine {
                x0,
                y0: y0 - Twip(off.0 / 2),
                x1,
                y1: y1 - Twip(off.0 / 2),
                stroke_twip: thin,
                rgba_hex: hex.clone(),
            });
            cmds.push(DrawCmd::DrawLine {
                x0,
                y0: y0 + Twip(off.0 / 2),
                x1,
                y1: y1 + Twip(off.0 / 2),
                stroke_twip: thin,
                rgba_hex: hex,
            });
        } else {
            cmds.push(DrawCmd::DrawLine {
                x0: x0 - Twip(off.0 / 2),
                y0,
                x1: x1 - Twip(off.0 / 2),
                y1,
                stroke_twip: thin,
                rgba_hex: hex.clone(),
            });
            cmds.push(DrawCmd::DrawLine {
                x0: x0 + Twip(off.0 / 2),
                y0,
                x1: x1 + Twip(off.0 / 2),
                y1,
                stroke_twip: thin,
                rgba_hex: hex,
            });
        }
    } else if matches!(
        val_name,
        "dotted" | "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash"
    ) {
        let dash = if val_name == "dotted" {
            DashPatternBits::DOT
        } else {
            DashPatternBits::DASH
        };
        cmds.push(DrawCmd::StrokePolyline {
            points: vec![PointTwip { x: x0, y: y0 }, PointTwip { x: x1, y: y1 }],
            closed: false,
            stroke_twip: stroke,
            dash,
            rgba_hex: hex,
        });
    } else {
        cmds.push(DrawCmd::DrawLine {
            x0,
            y0,
            x1,
            y1,
            stroke_twip: stroke,
            rgba_hex: hex,
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_paragraph_line_box_decorations(
    cmds: &mut Vec<DrawCmd>,
    styles: &StyleSheet,
    p_style: &ResolvedParagraphStyle,
    origin_x: Twip,
    y_top: Twip,
    avail_w: Twip,
    line_h: Twip,
    is_first_line: bool,
    is_last_line: bool,
) {
    let box_x = origin_x + p_style.indent_left;
    let box_w = Twip((avail_w.0 - p_style.indent_left.0 - p_style.indent_right.0).max(120));
    if let Some(shd) = &p_style.shading_fill_hex {
        cmds.push(DrawCmd::FillRect {
            x: box_x,
            y: y_top,
            w: box_w,
            h: line_h,
            rgba_hex: shd.clone(),
        });
    }
    if let Some(pb) = &p_style.borders {
        if is_first_line {
            emit_optional_border_edge(
                cmds,
                styles,
                pb.top.as_ref(),
                box_x,
                y_top,
                box_x + box_w,
                y_top,
            );
        }
        if is_last_line {
            let yb = y_top + line_h;
            emit_optional_border_edge(
                cmds,
                styles,
                pb.bottom.as_ref(),
                box_x,
                yb,
                box_x + box_w,
                yb,
            );
        } else if pb.between.is_some() {
            let yb = y_top + line_h;
            emit_optional_border_edge(
                cmds,
                styles,
                pb.between.as_ref(),
                box_x,
                yb,
                box_x + box_w,
                yb,
            );
        }
        emit_optional_border_edge(
            cmds,
            styles,
            pb.left.as_ref(),
            box_x,
            y_top,
            box_x,
            y_top + line_h,
        );
        emit_optional_border_edge(
            cmds,
            styles,
            pb.right.as_ref(),
            box_x + box_w,
            y_top,
            box_x + box_w,
            y_top + line_h,
        );
        if pb.bar.is_some() {
            let bx = Twip((box_x.0 - 120).max(40));
            emit_optional_border_edge(cmds, styles, pb.bar.as_ref(), bx, y_top, bx, y_top + line_h);
        }
    }
}

pub(crate) fn collect_note_lines(
    id: i32,
    notes_story: &NotesStory,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    body_width: Twip,
    compat_mode: CompatibilityMode,
) -> Vec<Arc<LaidOutLine>> {
    let mut out = Vec::new();
    let mut fctx = FieldEvalContext::new();
    if let Some(entry) = notes_story.notes.get(&id) {
        for b in &entry.blocks {
            if let Block::Paragraph(p) = b {
                let pl = layout_paragraph_full(
                    p,
                    styles,
                    fonts,
                    body_width,
                    None,
                    compat_mode,
                    MarkupViewMode::FinalAccepted,
                    None,
                    VisualAssets::default(),
                    &mut fctx,
                );
                out.extend(pl.lines);
            }
        }
    }
    out
}

pub(crate) fn measure_carry_footnotes_height(
    carry: &[(i32, usize)],
    footnotes: Option<&NotesStory>,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    body_width: Twip,
    compat_mode: CompatibilityMode,
    max_cap: i32,
) -> i32 {
    if carry.is_empty() {
        return 0;
    }
    let ns = match footnotes {
        Some(n) => n,
        None => return 0,
    };
    let mut h = 180i32;
    for &(id, start_line) in carry {
        let lines = collect_note_lines(id, ns, styles, fonts, body_width, compat_mode);
        for l in lines.iter().skip(start_line) {
            h += l.height_twip.0;
        }
    }
    h.min(max_cap.max(360))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_footnotes_on_page_with_split(
    page: &mut PageDisplayList,
    fn_ids: &[i32],
    carry_in: &[(i32, usize)],
    footnotes: Option<&NotesStory>,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    body_left: Twip,
    body_width: Twip,
    body_bottom: Twip,
    reserved_h: i32,
    compat_mode: CompatibilityMode,
) -> Vec<(i32, usize)> {
    let notes_story = match footnotes {
        Some(ns) => ns,
        None => return Vec::new(),
    };
    let is_continuation = !carry_in.is_empty();
    let sep_kind = if is_continuation {
        crate::footnote_flow::FootnoteSeparatorKind::ContinuationSeparator
    } else {
        crate::footnote_flow::FootnoteSeparatorKind::NormalSeparator
    };
    let mut fy = Twip((body_bottom.0 - reserved_h).max(720));
    let sep_w = match sep_kind {
        crate::footnote_flow::FootnoteSeparatorKind::ContinuationSeparator => body_width,
        crate::footnote_flow::FootnoteSeparatorKind::NormalSeparator => {
            Twip(2880.min(body_width.0))
        }
    };
    page.commands.push(DrawCmd::DrawLine {
        x0: body_left,
        y0: fy + Twip(60),
        x1: body_left + sep_w,
        y1: fy + Twip(60),
        stroke_twip: Twip(10),
        rgba_hex: "555555".to_string(),
    });
    fy += Twip(140);

    let mut queue: Vec<(i32, usize)> = carry_in.to_vec();
    for &id in fn_ids {
        if !queue.iter().any(|(qid, _)| *qid == id) {
            queue.push((id, 0));
        }
    }

    let mut carry_out = Vec::new();
    for (q_idx, &(id, start_l)) in queue.iter().enumerate() {
        let lines = collect_note_lines(id, notes_story, styles, fonts, body_width, compat_mode);
        let mut l_i = start_l;
        while l_i < lines.len() {
            let line = &lines[l_i];
            if fy.0 + line.height_twip.0 > body_bottom.0 && (l_i > start_l || q_idx > 0) {
                carry_out.push((id, l_i));
                for &(rem_id, rem_start) in &queue[(q_idx + 1)..] {
                    carry_out.push((rem_id, rem_start));
                }
                return carry_out;
            }
            emit_line_commands_only(page, body_left, fy, line);
            fy += line.height_twip;
            l_i += 1;
        }
    }
    carry_out
}

pub(crate) fn emit_margin_comments_on_page(
    page: &mut PageDisplayList,
    page_comments: &[(String, Twip)],
    comments_opt: Option<&CommentsStory>,
    sect: &SectPr,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
) {
    let comments = match comments_opt {
        Some(c) => c,
        None => return,
    };
    let card_w = Twip((sect.margin_right.0 - 160).clamp(1080, 2600));
    let card_x = Twip((sect.page_width.0 - card_w.0 - 80).max(720));
    let mut min_next_y = sect.margin_top;
    let mut fctx = FieldEvalContext::new();

    for (cid, anchor_y) in page_comments {
        let entry = match comments.comments.get(cid) {
            Some(e) => e,
            None => continue,
        };
        let mut comment_text = String::new();
        for b in &entry.blocks {
            if let Block::Paragraph(cp) = b {
                let t = cp.plain_text();
                if !t.is_empty() {
                    if !comment_text.is_empty() {
                        comment_text.push(' ');
                    }
                    comment_text.push_str(&t);
                }
            }
        }
        let header_author = if entry.author.is_empty() {
            format!("#{}", cid)
        } else {
            entry.author.clone()
        };
        let mut card_p = Paragraph::default();
        let mut r_auth = Run::default();
        r_auth.props.bold = Some(true);
        r_auth.props.size_hps = Some(HalfPt(16));
        r_auth.props.color_hex = Some("92400E".to_string());
        r_auth
            .items
            .push(RunItem::Text(format!("{}: ", header_author)));
        let mut r_body = Run::default();
        r_body.props.size_hps = Some(HalfPt(16));
        r_body.props.color_hex = Some("334155".to_string());
        r_body.items.push(RunItem::Text(comment_text));
        card_p.inlines.push(InlineNode::Run(r_auth));
        card_p.inlines.push(InlineNode::Run(r_body));

        let inner_w = Twip((card_w.0 - 160).max(360));
        let pl = layout_paragraph_full(
            &card_p,
            styles,
            fonts,
            inner_w,
            None,
            CompatibilityMode::Word2013PlusMode15,
            MarkupViewMode::FinalAccepted,
            None,
            VisualAssets::default(),
            &mut fctx,
        );
        let text_h: i32 = pl.lines.iter().map(|l| l.height_twip.0).sum();
        let card_h = Twip(text_h + 120);
        let cy = (*anchor_y).max(min_next_y);
        page.commands.push(DrawCmd::FillRoundedRect {
            x: card_x,
            y: cy,
            w: card_w,
            h: card_h,
            radius_twip: Twip(60),
            fill_hex: Some("FFFBEB".to_string()),
            stroke_hex: Some("F59E0B".to_string()),
            stroke_twip: Twip(12),
        });
        let mut ly = cy + Twip(60);
        for line in &pl.lines {
            emit_line_commands_only(page, card_x + Twip(80), ly, line);
            ly += line.height_twip;
        }
        min_next_y = cy + card_h + Twip(80);
    }
}

pub(crate) fn new_blank_page(page_index: usize, sect: &SectPr) -> PageDisplayList {
    PageDisplayList {
        page_index,
        width_twip: sect.page_width,
        height_twip: sect.page_height,
        commands: vec![DrawCmd::FillRect {
            x: Twip::ZERO,
            y: Twip::ZERO,
            w: sect.page_width,
            h: sect.page_height,
            rgba_hex: "FFFFFF".to_string(),
        }],
        placed_lines: Vec::new(),
        placed_shapes: Vec::new(),
        placed_charts: Vec::new(),
        placed_math_boxes: Vec::new(),
    }
}

#[derive(Clone)]
pub(crate) enum InlineVisualPayload {
    None,
    Image {
        w: Twip,
        h: Twip,
        img: Arc<DecodedImage>,
    },
    Shape {
        w: Twip,
        h: Twip,
        fill_hex: Option<String>,
        stroke_hex: Option<String>,
    },
    VectorScene {
        h: Twip,
        scene: Arc<DrawingScene>,
        local_cmds: Vec<DrawCmd>,
        local_textbox_lines: Vec<PlacedLineRef>,
    },
    Chart {
        h: Twip,
        chart: Arc<CompiledChart>,
        local_cmds: Vec<DrawCmd>,
    },
    Math {
        math: Arc<LaidOutMath>,
    },
    InlineCommands {
        local_cmds: Vec<DrawCmd>,
    },
}
