#![allow(unused_imports)]
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Coalesced line emission, run decorations, border conflict arbitration, and merged table layout.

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
use crate::floating_stories::*;
use crate::paragraph_layout::*;
use crate::table_layout::ShapedTable;

#[allow(clippy::too_many_arguments)]
pub(crate) fn prebuild_coalesced_line_commands(
    line_x: Twip,
    line_h: Twip,
    baseline_off: Twip,
    has_revision: bool,
    clusters: &[PositionedCluster],
    inline_visuals: &[(Twip, InlineVisualPayload)],
    list_marker_cmd: Option<&DrawCmd>,
    inline_math_out: &mut Vec<(Twip, Twip, Arc<LaidOutMath>)>,
    inline_scenes_out: &mut Vec<(Twip, Twip, Arc<DrawingScene>, Vec<PlacedLineRef>)>,
    inline_charts_out: &mut Vec<(Twip, Twip, Arc<CompiledChart>)>,
) -> Vec<DrawCmd> {
    let mut cmds = Vec::new();
    if has_revision {
        cmds.push(DrawCmd::FillRect {
            x: Twip(-180),
            y: Twip::ZERO,
            w: Twip(24),
            h: line_h,
            rgba_hex: "C62828".to_string(),
        });
    }
    if let Some(mcmd) = list_marker_cmd {
        cmds.push(mcmd.clone());
    }
    for (vx, vis) in inline_visuals {
        match vis {
            InlineVisualPayload::Image { w, h, img } => {
                cmds.push(DrawCmd::DrawImage {
                    x: line_x + *vx,
                    y: (baseline_off - *h).max(Twip::ZERO),
                    w: *w,
                    h: *h,
                    image: Arc::clone(img),
                });
            }
            InlineVisualPayload::Shape {
                w,
                h,
                fill_hex,
                stroke_hex,
            } => {
                cmds.push(DrawCmd::FillRoundedRect {
                    x: line_x + *vx,
                    y: (baseline_off - *h).max(Twip::ZERO),
                    w: *w,
                    h: *h,
                    radius_twip: Twip(80),
                    fill_hex: fill_hex.clone(),
                    stroke_hex: stroke_hex.clone(),
                    stroke_twip: Twip(16),
                });
            }
            InlineVisualPayload::VectorScene {
                h,
                scene,
                local_cmds,
                local_textbox_lines,
            } => {
                let sx = line_x + *vx;
                let sy = (baseline_off - *h).max(Twip::ZERO);
                for c in local_cmds {
                    cmds.push(translate_draw_cmd(c, sx, sy, false));
                }
                inline_scenes_out.push((sx, sy, Arc::clone(scene), local_textbox_lines.clone()));
            }
            InlineVisualPayload::Chart {
                h,
                chart,
                local_cmds,
            } => {
                let cx = line_x + *vx;
                let cy = (baseline_off - *h).max(Twip::ZERO);
                for c in local_cmds {
                    cmds.push(translate_draw_cmd(c, cx, cy, false));
                }
                inline_charts_out.push((cx, cy, Arc::clone(chart)));
            }
            InlineVisualPayload::Math { math } => {
                let mx = line_x + *vx;
                emit_math_primitives_to_cmds(&mut cmds, mx, baseline_off, math);
                inline_math_out.push((mx, baseline_off, Arc::clone(math)));
            }
            InlineVisualPayload::InlineCommands { local_cmds } => {
                let rx = line_x + *vx;
                for c in local_cmds {
                    cmds.push(translate_draw_cmd(c, rx, baseline_off, false));
                }
            }
            InlineVisualPayload::None => {}
        }
    }

    for cl in clusters {
        if cl.is_trailing_space || cl.advance_twip.0 <= 0 {
            continue;
        }
        if let Some(bg_hex) = cl.highlight_hex.as_ref().or(cl.shading_fill_hex.as_ref()) {
            cmds.push(DrawCmd::FillRect {
                x: line_x + cl.x_twip,
                y: Twip::ZERO,
                w: cl.advance_twip,
                h: line_h,
                rgba_hex: bg_hex.clone(),
            });
        }
    }

    let mut idx = 0usize;
    while idx < clusters.len() {
        let cl = &clusters[idx];
        let gx = line_x + cl.x_twip;
        let base_y = baseline_off + cl.baseline_shift_twip;

        if !cl.text.trim().is_empty() {
            let mut merged_text = cl.text.clone();
            let mut expected_next_x = cl.x_twip + cl.advance_twip;
            let mut scan = idx + 1;
            while scan < clusters.len() {
                let nxt = &clusters[scan];
                if nxt.text.trim().is_empty()
                    || nxt.x_twip != expected_next_x
                    || nxt.size_hps != cl.size_hps
                    || nxt.bold != cl.bold
                    || nxt.italic != cl.italic
                    || nxt.baseline_shift_twip != cl.baseline_shift_twip
                    || nxt.font_family != cl.font_family
                    || nxt.color_hex != cl.color_hex
                {
                    break;
                }
                merged_text.push_str(&nxt.text);
                expected_next_x = nxt.x_twip + nxt.advance_twip;
                scan += 1;
            }
            cmds.push(DrawCmd::DrawGlyphCluster {
                font_family: cl.font_family.clone(),
                size_hps: cl.size_hps,
                bold: cl.bold,
                italic: cl.italic,
                color_hex: cl.color_hex.clone(),
                x: gx,
                baseline_y: base_y,
                text: merged_text,
            });
            for d_cl in &clusters[idx..scan] {
                emit_cluster_decoration(&mut cmds, line_x, baseline_off, d_cl);
            }
            idx = scan;
        } else {
            emit_cluster_decoration(&mut cmds, line_x, baseline_off, cl);
            idx += 1;
        }
    }
    cmds
}

pub(crate) fn emit_cluster_decoration(
    cmds: &mut Vec<DrawCmd>,
    line_x: Twip,
    baseline_off: Twip,
    cl: &PositionedCluster,
) {
    let gx = line_x + cl.x_twip;
    let base_y = baseline_off + cl.baseline_shift_twip;

    if let Some((leader, span_w)) = cl.tab_leader {
        if leader != TabLeaderKind::None && span_w.0 > 40 {
            let x0 = gx + Twip(20);
            let x1 = gx + span_w - Twip(20);
            match leader {
                TabLeaderKind::Dot | TabLeaderKind::MiddleDot => {
                    let y = if leader == TabLeaderKind::MiddleDot {
                        base_y - Twip((cl.size_hps.to_twip().0 * 25) / 100)
                    } else {
                        base_y - Twip(10)
                    };
                    cmds.push(DrawCmd::StrokePolyline {
                        points: vec![PointTwip { x: x0, y }, PointTwip { x: x1, y }],
                        closed: false,
                        stroke_twip: Twip(14),
                        dash: DashPatternBits::DOT,
                        rgba_hex: cl.color_hex.clone(),
                    });
                }
                TabLeaderKind::Hyphen => {
                    let y = base_y - Twip((cl.size_hps.to_twip().0 * 25) / 100);
                    cmds.push(DrawCmd::StrokePolyline {
                        points: vec![PointTwip { x: x0, y }, PointTwip { x: x1, y }],
                        closed: false,
                        stroke_twip: Twip(12),
                        dash: DashPatternBits::DASH,
                        rgba_hex: cl.color_hex.clone(),
                    });
                }
                TabLeaderKind::Underscore | TabLeaderKind::Heavy => {
                    let st = if leader == TabLeaderKind::Heavy {
                        Twip(24)
                    } else {
                        Twip(12)
                    };
                    cmds.push(DrawCmd::DrawLine {
                        x0,
                        y0: base_y + Twip(16),
                        x1,
                        y1: base_y + Twip(16),
                        stroke_twip: st,
                        rgba_hex: cl.color_hex.clone(),
                    });
                }
                TabLeaderKind::None => {}
            }
        }
    }

    if cl.is_trailing_space {
        return;
    }

    match cl.rev_decoration {
        RevisionDecoration::InsertedUnderline | RevisionDecoration::HyperlinkUnderline => {
            cmds.push(DrawCmd::DrawLine {
                x0: gx,
                y0: base_y + Twip(24),
                x1: gx + cl.advance_twip,
                y1: base_y + Twip(24),
                stroke_twip: Twip(14),
                rgba_hex: cl.color_hex.clone(),
            });
        }
        RevisionDecoration::DeletedStrikethrough => {
            let strike_y = base_y - Twip((cl.size_hps.to_twip().0 * 30) / 100);
            cmds.push(DrawCmd::DrawLine {
                x0: gx,
                y0: strike_y,
                x1: gx + cl.advance_twip,
                y1: strike_y,
                stroke_twip: Twip(14),
                rgba_hex: cl.color_hex.clone(),
            });
        }
        RevisionDecoration::None => {
            if cl.dstrike {
                let sy = base_y - Twip((cl.size_hps.to_twip().0 * 30) / 100);
                cmds.push(DrawCmd::DrawLine {
                    x0: gx,
                    y0: sy - Twip(14),
                    x1: gx + cl.advance_twip,
                    y1: sy - Twip(14),
                    stroke_twip: Twip(10),
                    rgba_hex: cl.color_hex.clone(),
                });
                cmds.push(DrawCmd::DrawLine {
                    x0: gx,
                    y0: sy + Twip(14),
                    x1: gx + cl.advance_twip,
                    y1: sy + Twip(14),
                    stroke_twip: Twip(10),
                    rgba_hex: cl.color_hex.clone(),
                });
            } else if cl.strike {
                let strike_y = base_y - Twip((cl.size_hps.to_twip().0 * 30) / 100);
                cmds.push(DrawCmd::DrawLine {
                    x0: gx,
                    y0: strike_y,
                    x1: gx + cl.advance_twip,
                    y1: strike_y,
                    stroke_twip: Twip(12),
                    rgba_hex: cl.color_hex.clone(),
                });
            }
            if let Some(ustyle) = &cl.underline_style {
                if !(ustyle == "words" && cl.text.trim().is_empty()) && cl.advance_twip.0 > 0 {
                    let ucol = cl
                        .underline_color_hex
                        .clone()
                        .unwrap_or_else(|| cl.color_hex.clone());
                    let uy = base_y + Twip(24);
                    match ustyle.as_str() {
                        "double" => {
                            cmds.push(DrawCmd::DrawLine {
                                x0: gx,
                                y0: uy,
                                x1: gx + cl.advance_twip,
                                y1: uy,
                                stroke_twip: Twip(10),
                                rgba_hex: ucol.clone(),
                            });
                            cmds.push(DrawCmd::DrawLine {
                                x0: gx,
                                y0: uy + Twip(24),
                                x1: gx + cl.advance_twip,
                                y1: uy + Twip(24),
                                stroke_twip: Twip(10),
                                rgba_hex: ucol,
                            });
                        }
                        "thick" => {
                            cmds.push(DrawCmd::DrawLine {
                                x0: gx,
                                y0: uy,
                                x1: gx + cl.advance_twip,
                                y1: uy,
                                stroke_twip: Twip(24),
                                rgba_hex: ucol,
                            });
                        }
                        "dotted" => {
                            cmds.push(DrawCmd::StrokePolyline {
                                points: vec![
                                    PointTwip { x: gx, y: uy },
                                    PointTwip {
                                        x: gx + cl.advance_twip,
                                        y: uy,
                                    },
                                ],
                                closed: false,
                                stroke_twip: Twip(12),
                                dash: DashPatternBits::DOT,
                                rgba_hex: ucol,
                            });
                        }
                        "dash" | "dashed" | "dotDash" | "dotDotDash" => {
                            cmds.push(DrawCmd::StrokePolyline {
                                points: vec![
                                    PointTwip { x: gx, y: uy },
                                    PointTwip {
                                        x: gx + cl.advance_twip,
                                        y: uy,
                                    },
                                ],
                                closed: false,
                                stroke_twip: Twip(12),
                                dash: DashPatternBits::DASH,
                                rgba_hex: ucol,
                            });
                        }
                        "wave" => {
                            let mut pts = Vec::new();
                            let step = 40i32;
                            let mut x = gx.0;
                            let end_x = gx.0 + cl.advance_twip.0;
                            let mut up = true;
                            while x < end_x {
                                let dy = if up { -12 } else { 12 };
                                pts.push(PointTwip {
                                    x: Twip(x),
                                    y: Twip(uy.0 + dy),
                                });
                                x += step;
                                up = !up;
                            }
                            pts.push(PointTwip {
                                x: Twip(end_x),
                                y: uy,
                            });
                            cmds.push(DrawCmd::StrokePolyline {
                                points: pts,
                                closed: false,
                                stroke_twip: Twip(10),
                                dash: DashPatternBits::SOLID,
                                rgba_hex: ucol,
                            });
                        }
                        _ => {
                            cmds.push(DrawCmd::DrawLine {
                                x0: gx,
                                y0: uy,
                                x1: gx + cl.advance_twip,
                                y1: uy,
                                stroke_twip: Twip(12),
                                rgba_hex: ucol,
                            });
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn emit_line_commands_only(
    page: &mut PageDisplayList,
    origin_x: Twip,
    y_top: Twip,
    line: &LaidOutLine,
) {
    page.commands.reserve(line.prebuilt_cmds.len());
    for cmd in &line.prebuilt_cmds {
        page.commands
            .push(translate_draw_cmd(cmd, origin_x, y_top, true));
    }
}

pub(crate) fn emit_line_to_page(
    page: &mut PageDisplayList,
    block_index: usize,
    line_index: usize,
    origin_x: Twip,
    y_top: Twip,
    line: &Arc<LaidOutLine>,
) {
    emit_line_to_page_tagged(
        page,
        block_index,
        line_index,
        HitContainerTag::BODY,
        origin_x,
        y_top,
        line,
    );
}

pub(crate) fn emit_line_to_page_tagged(
    page: &mut PageDisplayList,
    block_index: usize,
    line_index: usize,
    container: HitContainerTag,
    origin_x: Twip,
    y_top: Twip,
    line: &Arc<LaidOutLine>,
) {
    emit_line_commands_only(page, origin_x, y_top, line);
    page.placed_lines.push(PlacedLineRef {
        block_index,
        line_index,
        container,
        origin_x,
        y_top,
        line: Arc::clone(line),
    });
    for (rx, by, math) in &line.inline_math_boxes {
        let mx = origin_x + *rx;
        let mbase = y_top + *by;
        let mtop = mbase - math.ascent;
        let expr_idx = page.placed_math_boxes.len() as u16;
        page.placed_math_boxes.push(PlacedMathBoxRef {
            block_index,
            math_expr_index: expr_idx,
            origin_x: mx,
            baseline_y: mbase,
            page_bounds: AabbTwip {
                min_x: mx + math.domain_bounds.min_x,
                min_y: mtop + math.domain_bounds.min_y,
                max_x: mx + math.domain_bounds.max_x,
                max_y: mtop + math.domain_bounds.max_y,
            },
            math: Arc::clone(math),
        });
    }
    for (rx, ry, scene, local_tb_lines) in &line.inline_vector_scenes {
        let sx = origin_x + *rx;
        let sy = y_top + *ry;
        page.placed_shapes.push(PlacedVectorShapeRef {
            block_index,
            origin_x: sx,
            origin_y: sy,
            page_bounds: AabbTwip {
                min_x: sx + scene.domain_bounds.min_x,
                min_y: sy + scene.domain_bounds.min_y,
                max_x: sx + scene.domain_bounds.max_x,
                max_y: sy + scene.domain_bounds.max_y,
            },
            scene: Arc::clone(scene),
        });
        for ltl in local_tb_lines {
            page.placed_lines.push(PlacedLineRef {
                block_index,
                line_index: ltl.line_index,
                container: ltl.container,
                origin_x: sx + ltl.origin_x,
                y_top: sy + ltl.y_top,
                line: Arc::clone(&ltl.line),
            });
        }
    }
    for (rx, ry, chart) in &line.inline_charts {
        let cx = origin_x + *rx;
        let cy = y_top + *ry;
        page.placed_charts.push(PlacedChartRef {
            block_index,
            origin_x: cx,
            origin_y: cy,
            page_bounds: AabbTwip::from_xywh(cx, cy, chart.width_twip, chart.height_twip),
            chart: Arc::clone(chart),
        });
    }
}

pub(crate) enum CellBlockItem {
    Line(u16, Arc<LaidOutLine>),
    NestedTable(ShapedTable),
}
