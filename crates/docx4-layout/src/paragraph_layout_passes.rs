// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integrated typography and drawing layout passes wiring `ruby`, `knuth_plass_optimal`,
//! `vertical_tbrl`, `wordart_warp`, `smartart_algorithms`, `textbox_chain`,
//! `preset_shapes_parametric`, and consecutive paragraph border/shading merging directly into
//! `layout_document` and `layout_document_incremental`.

use docx4_model::ModelBorderEdge;
use docx4_style::{ResolvedParagraphStyle, ResolvedRunStyle, StyleSheet};
use docx4_units::{AabbTwip, DashPatternBits, HalfPt, PointTwip, Twip};
use docx4_xml::XmlElement;

use crate::knuth_plass_optimal::{solve_knuth_plass_breaks, KpItem, KP_FORCED_BREAK};
use crate::preset_shapes_parametric::evaluate_preset_shape_geometry;
use crate::ruby::{layout_ruby_annotation, RubyAlignKind, RubyAnnotationSpec};
use crate::smartart_algorithms::{solve_smartart_diagram, SmartArtLayoutFamily, SmartArtNodeInput};
use crate::textbox_chain::{flow_story_lines_across_linked_frames, LinkedTextboxFrame};
use crate::vertical_tbrl::{layout_vertical_text_columns, VerticalFlowMode};
use crate::wordart_warp::{evaluate_wordart_warp, WordArtWarpPreset};
use crate::{DrawCmd, FontMetricsProvider};

/// Measured horizontal token fed to the Knuth-Plass optimal paragraph line breaker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParagraphWordSpan {
    pub atom_start: usize,
    pub atom_end: usize,
    pub width_twip: i32,
    pub trailing_space_twip: i32,
    pub ends_with_hyphen_penalty: Option<i64>,
}

/// Runs Knuth-Plass optimal line breaking over pre-segmented word spans, returning exact
/// atom end indices for each line if an optimal lower-badness break sequence exists.
pub fn compute_knuth_plass_atom_breaks(
    spans: &[ParagraphWordSpan],
    first_line_width: Twip,
    subsequent_line_width: Twip,
    max_badness: i64,
) -> Option<Vec<usize>> {
    if spans.len() < 4 {
        return None;
    }
    let (items, item_to_atom_end) = build_kp_item_stream(spans);
    let line_widths = [first_line_width, subsequent_line_width];
    let plan = solve_knuth_plass_breaks(&items, &line_widths, max_badness);
    if plan.break_item_indices.is_empty() {
        return None;
    }
    map_kp_breaks_to_atoms(
        &plan.break_item_indices,
        &item_to_atom_end,
        spans[spans.len() - 1].atom_end,
    )
}

fn build_kp_item_stream(spans: &[ParagraphWordSpan]) -> (Vec<KpItem>, Vec<usize>) {
    let mut items = Vec::with_capacity(spans.len() * 2 + 2);
    let mut map = Vec::with_capacity(spans.len() * 2 + 2);
    for (idx, sp) in spans.iter().enumerate() {
        items.push(KpItem::Box {
            width: Twip(sp.width_twip.max(1)),
            token_index: idx,
        });
        map.push(sp.atom_end);
        if idx + 1 < spans.len() {
            if let Some(pen) = sp.ends_with_hyphen_penalty {
                items.push(KpItem::Penalty {
                    width: Twip(60),
                    penalty: pen,
                    flagged_hyphen: true,
                });
            } else {
                let sw = sp.trailing_space_twip.max(40);
                items.push(KpItem::Glue {
                    width: Twip(sw),
                    stretch: Twip(sw * 5),
                    shrink: Twip(sw / 3),
                });
            }
            map.push(sp.atom_end);
        }
    }
    let tail = spans[spans.len() - 1].atom_end;
    items.push(KpItem::Glue {
        width: Twip::ZERO,
        stretch: Twip(100_000),
        shrink: Twip::ZERO,
    });
    map.push(tail);
    items.push(KpItem::Penalty {
        width: Twip::ZERO,
        penalty: KP_FORCED_BREAK,
        flagged_hyphen: false,
    });
    map.push(tail);
    (items, map)
}

fn map_kp_breaks_to_atoms(breaks: &[usize], map: &[usize], final_end: usize) -> Option<Vec<usize>> {
    let mut atom_breaks = Vec::with_capacity(breaks.len() + 1);
    let mut prev_end = 0usize;
    for &b_idx in breaks {
        let mapped = map.get(b_idx).copied().unwrap_or(prev_end);
        if mapped > prev_end {
            atom_breaks.push(mapped);
            prev_end = mapped;
        }
    }
    if atom_breaks.last().copied() != Some(final_end) {
        atom_breaks.push(final_end);
    }
    (atom_breaks.len() >= 2).then_some(atom_breaks)
}

/// Parsed and laid-out East Asian `<w:ruby>` run ready to embed into a paragraph line.
#[derive(Debug, Clone)]
pub struct LaidOutRubyInline {
    pub total_width: Twip,
    pub total_ascent: Twip,
    pub total_descent: Twip,
    pub base_text: String,
    pub ruby_text: String,
    pub local_cmds: Vec<DrawCmd>,
}

/// Extracts `<w:rubyPr>`, `<w:rt>`, and `<w:rubyBase>` from an OOXML `<w:ruby>` element
/// and lays out the ruby annotation via `crate::ruby::layout_ruby_annotation`.
pub(crate) fn layout_ooxml_ruby_element(
    ruby_el: &XmlElement,
    base_style: &ResolvedRunStyle,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
) -> Option<LaidOutRubyInline> {
    let spec = parse_ruby_annotation_spec(ruby_el, base_style)?;
    let sample_ch = spec.base_text.chars().next().unwrap_or('漢');
    let ff = styles.font_for_char(base_style, sample_ch);
    let solved = layout_ruby_annotation(&spec, |ch, hps| {
        fonts.char_advance_styled_twip(&ff, base_style.bold, base_style.italic, ch, hps)
    });
    let (base_asc, base_desc, _) = fonts
        .vertical_metrics(&ff, base_style.bold)
        .scaled_vertical_twips(base_style.size_hps);
    let local_cmds = build_ruby_draw_cmds(&solved, &ff, base_style, spec.guide_size_hps);
    Some(LaidOutRubyInline {
        total_width: solved.total_advance_twip,
        total_ascent: Twip(solved.total_ascent_twip.0.max(base_asc.0)),
        total_descent: base_desc,
        base_text: spec.base_text,
        ruby_text: spec.guide_text,
        local_cmds,
    })
}

fn parse_ruby_annotation_spec(
    ruby_el: &XmlElement,
    base_style: &ResolvedRunStyle,
) -> Option<RubyAnnotationSpec> {
    let mut align = RubyAlignKind::DistributeSpace;
    let mut guide_size_hps = HalfPt((base_style.size_hps.0 / 2).max(10));
    let mut raise_hps = HalfPt(base_style.size_hps.0.max(12));
    let mut guide_text = String::new();
    let mut base_text = String::new();
    for c in ruby_el.child_elements() {
        match c.local_name() {
            "rubyPr" => parse_ruby_pr(c, &mut align, &mut guide_size_hps, &mut raise_hps),
            "rt" => collect_nested_text(c, &mut guide_text),
            "rubyBase" => collect_nested_text(c, &mut base_text),
            _ => {}
        }
    }
    if base_text.is_empty() && guide_text.is_empty() {
        return None;
    }
    Some(RubyAnnotationSpec {
        base_text,
        guide_text,
        align,
        guide_size_hps,
        base_size_hps: base_style.size_hps,
        raise_hps,
    })
}

fn parse_ruby_pr(
    pr: &XmlElement,
    align: &mut RubyAlignKind,
    guide_hps: &mut HalfPt,
    raise_hps: &mut HalfPt,
) {
    for pc in pr.child_elements() {
        let val = pc.attr("w:val").or_else(|| pc.attr("val"));
        match pc.local_name() {
            "rubyAlign" => {
                if let Some(v) = val {
                    *align = RubyAlignKind::from_ooxml(v);
                }
            }
            "hps" => {
                if let Some(v) = val.and_then(|s| s.parse::<i32>().ok()) {
                    *guide_hps = HalfPt(v.max(8));
                }
            }
            "hpsRaise" => {
                if let Some(v) = val.and_then(|s| s.parse::<i32>().ok()) {
                    *raise_hps = HalfPt(v.max(6));
                }
            }
            _ => {}
        }
    }
}

fn build_ruby_draw_cmds(
    solved: &crate::ruby::LaidOutRubyBox,
    ff: &str,
    base_style: &ResolvedRunStyle,
    guide_hps: HalfPt,
) -> Vec<DrawCmd> {
    let mut cmds = Vec::with_capacity(solved.base_glyphs.len() + solved.guide_glyphs.len());
    for g in &solved.base_glyphs {
        cmds.push(DrawCmd::DrawGlyphCluster {
            font_family: ff.to_string(),
            size_hps: base_style.size_hps,
            bold: base_style.bold,
            italic: base_style.italic,
            color_hex: base_style.color_hex.clone(),
            x: g.rel_x_twip,
            baseline_y: g.rel_y_baseline_twip,
            text: g.ch.to_string(),
        });
    }
    for g in &solved.guide_glyphs {
        cmds.push(DrawCmd::DrawGlyphCluster {
            font_family: ff.to_string(),
            size_hps: guide_hps,
            bold: base_style.bold,
            italic: base_style.italic,
            color_hex: base_style.color_hex.clone(),
            x: g.rel_x_twip,
            baseline_y: g.rel_y_baseline_twip,
            text: g.ch.to_string(),
        });
    }
    cmds
}

/// Emits vertical-flow (`tbRl` / `btLr`) paragraph glyphs using `vertical_tbrl`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_vertical_section_text(
    text: &str,
    mode: VerticalFlowMode,
    area_left: Twip,
    area_top: Twip,
    area_width: Twip,
    area_height: Twip,
    r_style: &ResolvedRunStyle,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    out_cmds: &mut Vec<DrawCmd>,
) -> Twip {
    if text.is_empty() || !mode.is_vertical() {
        return Twip::ZERO;
    }
    let ff = styles.font_for_char(r_style, text.chars().next().unwrap_or('가'));
    let em_twip = r_style.size_hps.to_twip().max(Twip(160));
    let col_pitch = Twip((em_twip.0 * 14 / 10).max(240));
    let vlayout = layout_vertical_text_columns(
        text,
        mode,
        area_left,
        area_top,
        area_width.max(col_pitch),
        area_height.max(Twip(720)),
        em_twip,
        col_pitch,
        true,
        |seg| measure_vertical_segment(seg, &ff, r_style, fonts),
    );
    emit_vertical_atoms(&vlayout.atoms, &ff, em_twip, r_style, out_cmds);
    Twip(((vlayout.columns_used.max(1) as i32) * col_pitch.0).min(area_height.0.max(240)))
}

fn measure_vertical_segment(
    seg: &str,
    ff: &str,
    r_style: &ResolvedRunStyle,
    fonts: &dyn FontMetricsProvider,
) -> Twip {
    Twip(
        seg.chars()
            .map(|ch| {
                fonts
                    .char_advance_styled_twip(
                        ff,
                        r_style.bold,
                        r_style.italic,
                        ch,
                        r_style.size_hps,
                    )
                    .0
            })
            .sum::<i32>()
            .max(60),
    )
}

fn emit_vertical_atoms(
    atoms: &[crate::vertical_tbrl::PlacedVerticalRunAtom],
    ff: &str,
    em_twip: Twip,
    r_style: &ResolvedRunStyle,
    out_cmds: &mut Vec<DrawCmd>,
) {
    for atom in atoms {
        let glyph_text = match &atom.posture {
            crate::vertical_tbrl::VerticalGlyphPosture::UprightTranslated(ch) => ch.to_string(),
            crate::vertical_tbrl::VerticalGlyphPosture::Rotated90Clockwise(s)
            | crate::vertical_tbrl::VerticalGlyphPosture::TateChuYoko(s) => s.clone(),
        };
        out_cmds.push(DrawCmd::DrawGlyphCluster {
            font_family: ff.to_string(),
            size_hps: r_style.size_hps,
            bold: r_style.bold,
            italic: r_style.italic,
            color_hex: r_style.color_hex.clone(),
            x: Twip(atom.x_center_twip.0 - em_twip.0 / 2),
            baseline_y: Twip(atom.y_top_twip.0 + em_twip.0),
            text: glyph_text,
        });
    }
}

/// Evaluates a parametric OOXML preset shape via `preset_shapes_parametric` and emits
/// `FillPolygon` / `StrokePolyline` draw commands in page coordinates.
#[allow(clippy::too_many_arguments)]
pub fn emit_parametric_preset_shape(
    preset_name: &str,
    origin_x: Twip,
    origin_y: Twip,
    width: Twip,
    height: Twip,
    adjustments: &[i32],
    fill_hex: Option<&str>,
    stroke_hex: Option<&str>,
    stroke_twip: Twip,
    out_cmds: &mut Vec<DrawCmd>,
) -> bool {
    let geom = evaluate_preset_shape_geometry(
        preset_name,
        width.0.max(20) as f32,
        height.0.max(20) as f32,
        adjustments,
    );
    let mut emitted = false;
    for poly in &geom.polygons {
        if poly.len() < 3 {
            continue;
        }
        let pts: Vec<PointTwip> = poly
            .iter()
            .map(|&(px, py)| {
                PointTwip::new(
                    origin_x.0 + px.round() as i32,
                    origin_y.0 + py.round() as i32,
                )
            })
            .collect();
        if let Some(fh) = fill_hex {
            out_cmds.push(DrawCmd::FillPolygon {
                points: pts.clone(),
                fill_hex: fh.to_string(),
            });
        }
        if let Some(sh) = stroke_hex {
            out_cmds.push(DrawCmd::StrokePolyline {
                points: pts,
                closed: true,
                stroke_twip: stroke_twip.max(Twip(12)),
                dash: DashPatternBits::SOLID,
                rgba_hex: sh.to_string(),
            });
        }
        emitted = true;
    }
    emitted
}

/// Synthesizes a SmartArt diagram using `smartart_algorithms::solve_smartart_diagram`
/// when a diagram relationship lacks a precompiled `DrawingScene`.
#[allow(clippy::too_many_arguments)]
pub fn emit_algorithmic_smartart_fallback(
    family: SmartArtLayoutFamily,
    labels: &[String],
    origin_x: Twip,
    origin_y: Twip,
    width: Twip,
    height: Twip,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    out_cmds: &mut Vec<DrawCmd>,
) {
    let nodes = build_smartart_node_inputs(labels);
    let solved = solve_smartart_diagram(
        family,
        AabbTwip::from_xywh(origin_x, origin_y, width, height),
        &nodes,
    );
    for seg in &solved.connectors {
        out_cmds.push(DrawCmd::DrawLine {
            x0: seg.start.x,
            y0: seg.start.y,
            x1: seg.end.x,
            y1: seg.end.y,
            stroke_twip: Twip(20),
            rgba_hex: "5B9BD5".to_string(),
        });
    }
    emit_smartart_placed_nodes(&solved.nodes, styles, fonts, out_cmds);
}

fn build_smartart_node_inputs(labels: &[String]) -> Vec<SmartArtNodeInput> {
    if labels.is_empty() {
        return vec![
            SmartArtNodeInput {
                id: 1,
                parent_id: None,
                label: "Step 1".to_string(),
            },
            SmartArtNodeInput {
                id: 2,
                parent_id: Some(1),
                label: "Step 2".to_string(),
            },
            SmartArtNodeInput {
                id: 3,
                parent_id: Some(2),
                label: "Step 3".to_string(),
            },
        ];
    }
    labels
        .iter()
        .enumerate()
        .map(|(i, lbl)| SmartArtNodeInput {
            id: (i + 1) as u32,
            parent_id: if i == 0 { None } else { Some(i as u32) },
            label: lbl.clone(),
        })
        .collect()
}

fn emit_smartart_placed_nodes(
    nodes: &[crate::smartart_algorithms::PlacedSmartArtNode],
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    out_cmds: &mut Vec<DrawCmd>,
) {
    let palette = ["4472C4", "2E75B6", "548235", "ED7D31", "7030A0"];
    let def_r = styles.resolve_run(
        &docx4_model::ParagraphProps::default(),
        &docx4_model::RunProps::default(),
        None,
    );
    let hps = HalfPt(18);
    for (idx, placed) in nodes.iter().enumerate() {
        let bw = Twip((placed.box_twip.max_x.0 - placed.box_twip.min_x.0).max(80));
        let bh = Twip((placed.box_twip.max_y.0 - placed.box_twip.min_y.0).max(80));
        out_cmds.push(DrawCmd::FillRoundedRect {
            x: placed.box_twip.min_x,
            y: placed.box_twip.min_y,
            w: bw,
            h: bh,
            radius_twip: Twip((bw.0.min(bh.0) / 8).clamp(30, 120)),
            fill_hex: Some(palette[idx % palette.len()].to_string()),
            stroke_hex: Some("1F4E79".to_string()),
            stroke_twip: Twip(12),
        });
        let ff = styles.font_for_char(&def_r, placed.label.chars().next().unwrap_or('A'));
        let tw: i32 = placed
            .label
            .chars()
            .map(|ch| fonts.char_advance_styled_twip(&ff, true, false, ch, hps).0)
            .sum();
        out_cmds.push(DrawCmd::DrawGlyphCluster {
            font_family: ff,
            size_hps: hps,
            bold: true,
            italic: false,
            color_hex: "FFFFFF".to_string(),
            x: Twip(placed.box_twip.min_x.0 + (bw.0 - tw) / 2),
            baseline_y: Twip(placed.box_twip.min_y.0 + bh.0 / 2 + hps.to_twip().0 / 3),
            text: placed.label.clone(),
        });
    }
}

/// Emits WordArt text warped along a preset curve via `wordart_warp::evaluate_wordart_warp`.
#[allow(clippy::too_many_arguments)]
pub fn emit_warped_wordart_text(
    text: &str,
    preset_ooxml: &str,
    box_x: Twip,
    box_y: Twip,
    box_w: Twip,
    box_h: Twip,
    r_style: &ResolvedRunStyle,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    out_cmds: &mut Vec<DrawCmd>,
) -> bool {
    let preset = WordArtWarpPreset::from_ooxml(preset_ooxml);
    if preset == WordArtWarpPreset::TextPlain || text.is_empty() {
        return false;
    }
    let bounds = AabbTwip::from_xywh(box_x, box_y, box_w, box_h);
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let ff = styles.font_for_char(r_style, chars[0]);
    for (i, &ch) in chars.iter().enumerate() {
        let u = if n <= 1 {
            0.5
        } else {
            (i as f64) / ((n - 1) as f64)
        };
        let s = evaluate_wordart_warp(preset, bounds, u, 0.5, 0.5);
        let eff_hps =
            HalfPt(((r_style.size_hps.0 as f64) * s.vertical_scale.clamp(0.5, 1.5)).round() as i32);
        let _ = fonts.char_advance_styled_twip(&ff, r_style.bold, r_style.italic, ch, eff_hps);
        out_cmds.push(DrawCmd::DrawGlyphCluster {
            font_family: ff.clone(),
            size_hps: eff_hps,
            bold: r_style.bold,
            italic: r_style.italic,
            color_hex: r_style.color_hex.clone(),
            x: s.pos.x,
            baseline_y: s.pos.y,
            text: ch.to_string(),
        });
    }
    true
}

/// Flows overflow line heights across linked textbox frames via `textbox_chain`.
pub(crate) fn allocate_linked_textbox_story(
    chain_id: u32,
    frames: &[LinkedTextboxFrame],
    line_heights: &[Twip],
) -> Vec<(usize, usize, usize)> {
    let allocs = flow_story_lines_across_linked_frames(chain_id, frames, line_heights);
    allocs
        .into_iter()
        .map(|a| (a.seq as usize, a.line_range.0, a.line_range.1))
        .collect()
}

/// Evaluates whether two consecutive paragraphs should merge their borders & shading into
/// a single continuous framed box (suppressing doubled bottom/top borders and painting `between`).
pub fn should_merge_paragraph_borders(
    prev: &ResolvedParagraphStyle,
    cur: &ResolvedParagraphStyle,
) -> bool {
    let has_prev = prev.borders.is_some() || prev.shading_fill_hex.is_some();
    if !has_prev {
        return false;
    }
    let borders_match = match (&prev.borders, &cur.borders) {
        (None, None) => true,
        (Some(pb), Some(cb)) => {
            border_eq(&pb.left, &cb.left)
                && border_eq(&pb.right, &cb.right)
                && border_eq(&pb.top, &cb.top)
                && border_eq(&pb.bottom, &cb.bottom)
        }
        _ => false,
    };
    borders_match
        && prev.shading_fill_hex == cur.shading_fill_hex
        && prev.indent_left == cur.indent_left
        && prev.indent_right == cur.indent_right
}

fn border_eq(a: &Option<ModelBorderEdge>, b: &Option<ModelBorderEdge>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.val == y.val
                && x.sz_eighth_pt == y.sz_eighth_pt
                && x.color_hex == y.color_hex
                && x.space_pt == y.space_pt
        }
        _ => false,
    }
}

fn collect_nested_text(el: &XmlElement, out: &mut String) {
    for child in &el.children {
        match child {
            docx4_xml::XmlNode::Text(t) => {
                if el.local_name() == "t" {
                    out.push_str(t);
                }
            }
            docx4_xml::XmlNode::Element(ce) => collect_nested_text(ce, out),
        }
    }
}
