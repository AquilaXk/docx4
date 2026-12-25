// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for `picture.*` (14), `shape.*` (11), `arrange.*` (15), `smartArt.*` (9),
//! `chart.*` (5), `wordArt.*` (4), and `draw.*` (16) commands.

use crate::cmd::helpers::resolve_block_index;
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab};
use crate::tab_state::{DrawingObject, DrawingObjectKind, InkStroke, WrapMode};
use docx4_model::{Block, InlineNode, Paragraph};
use docx4_xml::{XmlElement, XmlNode};
use std::collections::BTreeMap;

/// Dispatches all graphics, shape, picture, arrange, SmartArt, chart, WordArt, and draw commands.
pub(crate) fn dispatch_graphics_draw(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    if cmd_id.starts_with("picture.") {
        return dispatch_picture(tab, cmd_id, blk_idx, args);
    }
    if cmd_id.starts_with("shape.") {
        return dispatch_shape(tab, cmd_id, blk_idx, args);
    }
    if cmd_id.starts_with("arrange.") {
        return dispatch_arrange(tab, cmd_id, blk_idx, args);
    }
    if cmd_id.starts_with("smartArt.") {
        return dispatch_smartart(tab, cmd_id, blk_idx, args);
    }
    if cmd_id.starts_with("chart.") {
        return dispatch_chart(tab, cmd_id, blk_idx, args);
    }
    if cmd_id.starts_with("wordArt.") {
        return dispatch_wordart(tab, cmd_id, blk_idx, args);
    }
    if cmd_id.starts_with("draw.") {
        return dispatch_draw(tab, cmd_id, blk_idx, args);
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn dispatch_picture(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    let obj = tab
        .state
        .ensure_object_of_kind(DrawingObjectKind::Picture, "picture", blk_idx);
    match cmd_id {
        "picture.removeBackgroundSim" => obj.background_removed = !obj.background_removed,
        "picture.correctionsBrightness" => {
            obj.brightness = args
                .get("delta")
                .and_then(CmdVal::as_i64)
                .unwrap_or(15)
                .clamp(-100, 100) as i32;
        }
        "picture.colorGrayscale" => obj.grayscale = !obj.grayscale,
        "picture.artisticPosterize" => obj.posterize = !obj.posterize,
        "picture.transparencySet" => {
            obj.transparency_pct = args
                .get("percent")
                .and_then(CmdVal::as_i64)
                .unwrap_or(30)
                .clamp(0, 100) as u8;
        }
        "picture.compressPictures" => {
            obj.compressed_dpi = Some(
                args.get("dpi")
                    .and_then(CmdVal::as_i64)
                    .unwrap_or(150)
                    .clamp(72, 330) as u32,
            );
        }
        "picture.changePicture" => {
            if let Some(p) = args.get("preset").and_then(CmdVal::as_str) {
                obj.preset = p.to_string();
            }
            if let Some(b) = args.get("bytes").and_then(CmdVal::as_str) {
                obj.payload_bytes = b.as_bytes().to_vec();
            }
        }
        "picture.resetPicture" => {
            obj.brightness = 0;
            obj.grayscale = false;
            obj.posterize = false;
            obj.transparency_pct = 0;
            obj.background_removed = false;
            obj.effect = None;
        }
        "picture.resetPictureAndSize" => {
            obj.brightness = 0;
            obj.grayscale = false;
            obj.posterize = false;
            obj.transparency_pct = 0;
            obj.width_twip = 2880;
            obj.height_twip = 1800;
            obj.crop_rect = [0.0, 0.0, 1.0, 1.0];
        }
        "picture.borderStroke" => {
            obj.outline_weight_pt = args.get("weight").and_then(CmdVal::as_f64).unwrap_or(2.0);
            if let Some(hex) = args.get("color").and_then(CmdVal::as_str) {
                obj.fill_hex = Some(hex.trim_start_matches('#').to_string());
            }
        }
        "picture.effectDropShadow" => obj.effect = Some("dropShadow".to_string()),
        "picture.altTextSet" => {
            obj.alt_text = args
                .get("alt")
                .and_then(CmdVal::as_str)
                .unwrap_or("Accessible description")
                .to_string();
        }
        "picture.cropRect" => {
            let l = args
                .get("left")
                .and_then(CmdVal::as_f64)
                .unwrap_or(0.05)
                .clamp(0.0, 0.45);
            let t = args
                .get("top")
                .and_then(CmdVal::as_f64)
                .unwrap_or(0.05)
                .clamp(0.0, 0.45);
            let r = args
                .get("right")
                .and_then(CmdVal::as_f64)
                .unwrap_or(0.95)
                .clamp(0.55, 1.0);
            let b = args
                .get("bottom")
                .and_then(CmdVal::as_f64)
                .unwrap_or(0.95)
                .clamp(0.55, 1.0);
            obj.crop_rect = [l, t, r, b];
        }
        "picture.cropToAspect" => {
            let ratio = args
                .get("ratio")
                .and_then(CmdVal::as_f64)
                .unwrap_or(16.0 / 9.0)
                .clamp(0.25, 4.0);
            obj.height_twip = ((obj.width_twip as f64) / ratio).round() as i32;
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    let oid = obj.id;
    Ok(CmdResult::success(cmd_id, "Updated picture").with_kv("object_id", CmdVal::Int(oid as i64)))
}

fn dispatch_shape(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    if let Some(preset) = match cmd_id {
        "shape.insertRect" => Some("rect"),
        "shape.insertRoundRect" => Some("roundRect"),
        "shape.insertOval" => Some("ellipse"),
        "shape.insertArrowRight" => Some("rightArrow"),
        "shape.insertCallout" => Some("wedgeRectCallout"),
        _ => None,
    } {
        let id = tab.state.alloc_id();
        let obj = DrawingObject::new(id, DrawingObjectKind::Shape, preset, blk_idx);
        tab.state.objects.push(obj);
        tab.state.active_object_id = Some(id);
        append_drawing_block(tab, blk_idx, id, preset);
        return Ok(CmdResult::success(cmd_id, "Inserted shape")
            .with_kv("object_id", CmdVal::Int(id as i64))
            .with_kv("preset", CmdVal::Str(preset.to_string())));
    }

    let obj = tab
        .state
        .ensure_object_of_kind(DrawingObjectKind::Shape, "rect", blk_idx);
    match cmd_id {
        "shape.editShapePreset" => {
            obj.preset = args
                .get("preset")
                .and_then(CmdVal::as_str)
                .unwrap_or("diamond")
                .to_string();
        }
        "shape.addShapeText" => {
            obj.text = args
                .get("text")
                .and_then(CmdVal::as_str)
                .unwrap_or("Shape Text")
                .to_string();
        }
        "shape.fillSolidColor" => {
            let hex = args.get("hex").and_then(CmdVal::as_str).unwrap_or("4472C4");
            obj.fill_hex = Some(hex.trim_start_matches('#').to_string());
        }
        "shape.outlineWeight" => {
            obj.outline_weight_pt = args
                .get("weight")
                .and_then(CmdVal::as_f64)
                .unwrap_or(1.5)
                .clamp(0.25, 24.0);
        }
        "shape.outlineDash" => {
            obj.outline_dash = args
                .get("dash")
                .and_then(CmdVal::as_str)
                .unwrap_or("dash")
                .to_string();
        }
        "shape.effectPreset" => {
            obj.effect = Some(
                args.get("effect")
                    .and_then(CmdVal::as_str)
                    .unwrap_or("bevel")
                    .to_string(),
            );
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    let oid = obj.id;
    Ok(CmdResult::success(cmd_id, "Updated shape").with_kv("object_id", CmdVal::Int(oid as i64)))
}

fn dispatch_arrange(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    if tab.state.objects.is_empty() {
        let id = tab.state.alloc_id();
        tab.state.objects.push(DrawingObject::new(
            id,
            DrawingObjectKind::Shape,
            "rect",
            blk_idx,
        ));
        tab.state.active_object_id = Some(id);
    }
    let max_z = tab
        .state
        .objects
        .iter()
        .map(|o| o.z_order)
        .max()
        .unwrap_or(0);
    let min_z = tab
        .state
        .objects
        .iter()
        .map(|o| o.z_order)
        .min()
        .unwrap_or(0);
    if cmd_id == "arrange.groupObjects" {
        let gid = tab.state.alloc_id();
        for o in &mut tab.state.objects {
            o.group_id = Some(gid);
        }
        return Ok(CmdResult::success(cmd_id, "Grouped drawing objects")
            .with_kv("group_id", CmdVal::Int(gid as i64)));
    }
    let Some(obj) = tab.state.active_object_mut() else {
        return Err(EngineCommandError::ExecutionFailed(
            "No drawing object".to_string(),
        ));
    };
    match cmd_id {
        "arrange.positionInLine" => obj.wrap_mode = WrapMode::InLine,
        "arrange.wrapSquare" => obj.wrap_mode = WrapMode::Square,
        "arrange.wrapTight" => obj.wrap_mode = WrapMode::Tight,
        "arrange.wrapThrough" => obj.wrap_mode = WrapMode::Through,
        "arrange.wrapTopBottom" => obj.wrap_mode = WrapMode::TopAndBottom,
        "arrange.wrapBehindText" => obj.wrap_mode = WrapMode::BehindText,
        "arrange.wrapInFrontOfText" => obj.wrap_mode = WrapMode::InFrontOfText,
        "arrange.editWrapPoints" => {
            let x = args.get("x").and_then(CmdVal::as_i64).unwrap_or(0) as i32;
            let y = args.get("y").and_then(CmdVal::as_i64).unwrap_or(0) as i32;
            obj.wrap_points.push((x, y));
        }
        "arrange.bringForward" => obj.z_order += 1,
        "arrange.bringToFront" => obj.z_order = max_z + 1,
        "arrange.sendBackward" => obj.z_order -= 1,
        "arrange.sendToBack" => obj.z_order = min_z - 1,
        "arrange.alignObjectsCenter" => obj.x_twip = 4680 - (obj.width_twip / 2),
        "arrange.rotate90Right" => obj.rotation_deg = (obj.rotation_deg + 90) % 360,
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    let wrap = obj.wrap_mode.as_str().to_string();
    let z = obj.z_order;
    Ok(CmdResult::success(cmd_id, "Arranged object")
        .with_kv("wrap", CmdVal::Str(wrap))
        .with_kv("z_order", CmdVal::Int(z as i64)))
}

fn dispatch_smartart(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    if let Some(layout) = match cmd_id {
        "smartArt.insertProcess" => Some("process"),
        "smartArt.insertHierarchy" => Some("hierarchy"),
        "smartArt.insertCycle" => Some("cycle"),
        "smartArt.insertRelationship" => Some("relationship"),
        _ => None,
    } {
        let id = tab.state.alloc_id();
        let mut obj = DrawingObject::new(id, DrawingObjectKind::SmartArt, layout, blk_idx);
        obj.smartart_nodes = vec![(0, "Node 1".to_string()), (0, "Node 2".to_string())];
        tab.state.objects.push(obj);
        tab.state.active_object_id = Some(id);
        append_drawing_block(tab, blk_idx, id, layout);
        return Ok(CmdResult::success(cmd_id, "Inserted SmartArt")
            .with_kv("object_id", CmdVal::Int(id as i64)));
    }

    let obj = tab
        .state
        .ensure_object_of_kind(DrawingObjectKind::SmartArt, "process", blk_idx);
    match cmd_id {
        "smartArt.addBulletNode" => {
            let txt = args
                .get("text")
                .and_then(CmdVal::as_str)
                .unwrap_or("New Node");
            obj.smartart_nodes.push((0, txt.to_string()));
        }
        "smartArt.promoteNode" => {
            if let Some(last) = obj.smartart_nodes.last_mut() {
                last.0 = last.0.saturating_sub(1);
            }
        }
        "smartArt.demoteNode" => {
            if let Some(last) = obj.smartart_nodes.last_mut() {
                last.0 = (last.0 + 1).min(4);
            }
        }
        "smartArt.rightToLeftToggle" => obj.smartart_rtl = !obj.smartart_rtl,
        "smartArt.changeColors" => {
            obj.smartart_palette = args
                .get("palette")
                .and_then(CmdVal::as_str)
                .unwrap_or("accent2")
                .to_string();
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    let cnt = obj.smartart_nodes.len();
    Ok(CmdResult::success(cmd_id, "Updated SmartArt").with_kv("nodes", CmdVal::Int(cnt as i64)))
}

fn dispatch_chart(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    if let Some(ctype) = match cmd_id {
        "chart.insertColumnChart" => Some("column"),
        "chart.insertLineChart" => Some("line"),
        "chart.insertPieChart" => Some("pie"),
        _ => None,
    } {
        let id = tab.state.alloc_id();
        let mut obj = DrawingObject::new(id, DrawingObjectKind::Chart, ctype, blk_idx);
        obj.chart_series = vec![("Series 1".to_string(), vec![12.0, 24.0, 18.0, 30.0])];
        tab.state.objects.push(obj);
        tab.state.active_object_id = Some(id);
        append_drawing_block(tab, blk_idx, id, ctype);
        return Ok(CmdResult::success(cmd_id, "Inserted chart")
            .with_kv("object_id", CmdVal::Int(id as i64))
            .with_kv("chart_type", CmdVal::Str(ctype.to_string())));
    }

    let obj = tab
        .state
        .ensure_object_of_kind(DrawingObjectKind::Chart, "column", blk_idx);
    match cmd_id {
        "chart.updateSeriesValues" => {
            let name = args
                .get("series")
                .and_then(CmdVal::as_str)
                .unwrap_or("Series 1")
                .to_string();
            let vals: Vec<f64> = args
                .get("values")
                .and_then(|v| match v {
                    CmdVal::List(l) => Some(l.iter().filter_map(CmdVal::as_f64).collect()),
                    _ => None,
                })
                .unwrap_or_else(|| vec![5.0, 15.0, 25.0]);
            if let Some(existing) = obj.chart_series.iter_mut().find(|(n, _)| n == &name) {
                existing.1 = vals;
            } else {
                obj.chart_series.push((name, vals));
            }
        }
        "chart.changeChartType" => {
            obj.preset = args
                .get("type")
                .and_then(CmdVal::as_str)
                .unwrap_or("bar")
                .to_string();
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    let preset = obj.preset.clone();
    Ok(CmdResult::success(cmd_id, "Updated chart").with_kv("chart_type", CmdVal::Str(preset)))
}

fn dispatch_wordart(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    tab.push_structural_undo(cmd_id);
    let obj = tab
        .state
        .ensure_object_of_kind(DrawingObjectKind::WordArt, "wordArt", blk_idx);
    match cmd_id {
        "wordArt.applyWarpArchUp" => obj.wordart_warp = Some("textArchUp".to_string()),
        "wordArt.applyWarpWave" => obj.wordart_warp = Some("textWave1".to_string()),
        "wordArt.applyTextFill" => {
            let hex = args.get("hex").and_then(CmdVal::as_str).unwrap_or("2F5597");
            obj.fill_hex = Some(hex.trim_start_matches('#').to_string());
        }
        "wordArt.clearWarp" => obj.wordart_warp = None,
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    Ok(CmdResult::success(cmd_id, "Updated WordArt"))
}

fn dispatch_draw(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    match cmd_id {
        "draw.selectCursor" => tab.state.draw_tool = "select".to_string(),
        "draw.lassoSelect" => tab.state.draw_tool = "lasso".to_string(),
        "draw.penBlack" => set_ink_pen(tab, "pen", "000000", 1.5),
        "draw.penBlue" => set_ink_pen(tab, "pen", "0070C0", 1.5),
        "draw.penRed" => set_ink_pen(tab, "pen", "C00000", 1.5),
        "draw.pencilSketch" => set_ink_pen(tab, "pencil", "595959", 1.0),
        "draw.highlighterInk" => set_ink_pen(tab, "highlighter", "FFFF00", 8.0),
        "draw.eraserStroke" => {
            tab.state.ink_strokes.pop();
        }
        "draw.inkToShape" => {
            let id = tab.state.alloc_id();
            tab.state.objects.push(DrawingObject::new(
                id,
                DrawingObjectKind::Shape,
                "ellipse",
                blk_idx,
            ));
            tab.state.active_object_id = Some(id);
            tab.state.ink_strokes.clear();
        }
        "draw.inkToMath" => {
            let latex = args
                .get("latex")
                .and_then(CmdVal::as_str)
                .unwrap_or("x + y");
            tab.session.insert_text(latex, "2026-12-23T00:00:00Z");
            tab.state.ink_strokes.clear();
        }
        "draw.drawingCanvasInsert" => {
            let id = tab.state.alloc_id();
            tab.state.objects.push(DrawingObject::new(
                id,
                DrawingObjectKind::DrawingCanvas,
                "canvas",
                blk_idx,
            ));
            tab.state.active_object_id = Some(id);
            append_drawing_block(tab, blk_idx, id, "drawingCanvas");
        }
        "draw.inkReplay" => {
            let n = tab.state.ink_strokes.len();
            return Ok(CmdResult::success(cmd_id, "Replayed ink strokes")
                .with_kv("strokes", CmdVal::Int(n as i64)));
        }
        "draw.rulerGuideToggle" => tab.state.ext_view.ruler_guide = !tab.state.ext_view.ruler_guide,
        "draw.strokeThicknessSet" => {
            tab.state.stroke_thickness_pt = args
                .get("thickness")
                .and_then(CmdVal::as_f64)
                .unwrap_or(2.0)
                .clamp(0.25, 36.0);
        }
        "draw.strokeColorSet" => {
            let hex = args.get("hex").and_then(CmdVal::as_str).unwrap_or("000000");
            tab.state.stroke_color_hex = hex.trim_start_matches('#').to_string();
        }
        "draw.flattenInkToDrawing" => {
            let count = tab.state.ink_strokes.len();
            let id = tab.state.alloc_id();
            tab.state.objects.push(DrawingObject::new(
                id,
                DrawingObjectKind::Picture,
                "inkFlattened",
                blk_idx,
            ));
            tab.state.ink_strokes.clear();
            return Ok(CmdResult::success(cmd_id, "Flattened ink strokes")
                .with_kv("flattened_strokes", CmdVal::Int(count as i64)));
        }
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
    Ok(CmdResult::success(cmd_id, "Updated drawing tool")
        .with_kv("tool", CmdVal::Str(tab.state.draw_tool.clone())))
}

fn set_ink_pen(tab: &mut ManagedDocumentTab, tool: &str, color_hex: &str, thickness_pt: f64) {
    tab.state.draw_tool = tool.to_string();
    tab.state.stroke_color_hex = color_hex.to_string();
    tab.state.stroke_thickness_pt = thickness_pt;
    let id = tab.state.alloc_id();
    tab.state.ink_strokes.push(InkStroke {
        id,
        tool: tool.to_string(),
        color_hex: color_hex.to_string(),
        thickness_pt,
        points: vec![(0.0, 0.0), (10.0, 10.0)],
    });
}

fn append_drawing_block(tab: &mut ManagedDocumentTab, blk_idx: usize, id: u32, name: &str) {
    let mut drawing = XmlElement::new("w:drawing");
    let mut inline = XmlElement::new("wp:inline");
    inline.set_attr(
        "xmlns:wp",
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
    );
    let mut doc_pr = XmlElement::new("wp:docPr");
    doc_pr.set_attr("id", id.to_string());
    doc_pr.set_attr("name", name);
    inline.children.push(XmlNode::Element(doc_pr));
    drawing.children.push(XmlNode::Element(inline));
    let mut p = Paragraph::default();
    p.inlines.push(InlineNode::Opaque(drawing));
    p.recompute_summary_mask();
    let pos = (blk_idx + 1).min(tab.session.doc.body.blocks.len());
    tab.session.doc.body.blocks.insert(pos, Block::Paragraph(p));
}
