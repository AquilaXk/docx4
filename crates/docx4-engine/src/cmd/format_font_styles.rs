// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for `format.*` (42), `font.*` (5), and `styles.*` (17) commands.

use crate::cmd::helpers::{
    ensure_paragraph_at, resolve_block_index, to_sentence_case, to_title_words, toggle_case_str,
    transform_paragraph_runs,
};
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab};
use crate::tab_state::CustomStyleRecord;
use crate::template_engine::{apply_style_set_to_stylesheet, StyleSetPreset};
use docx4_model::{
    Block, FontSlots, InlineNode, Paragraph, Run, RunItem, RunProps, UnderlineSpec, VertAlignRun,
};
use docx4_style::{StyleDef, StyleKind};
use docx4_units::{HalfPt, Twip};
use docx4_xml::{XmlElement, XmlNode};
use std::collections::BTreeMap;

/// Dispatches all `format.*`, `font.*`, and `styles.*` commands.
pub(crate) fn dispatch_format_font_styles(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id.starts_with("styles.") {
        return dispatch_styles(tab, cmd_id, args);
    }
    let blk_idx = resolve_block_index(tab, args);
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    tab.push_structural_undo(cmd_id);

    if cmd_id == "format.painterApply" {
        return apply_format_painter(tab, p_idx);
    }

    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        ensure_at_least_one_run(p);
        if apply_case_transform(p, cmd_id) {
            return Ok(CmdResult::success(cmd_id, "Transformed text case"));
        }
        if apply_east_asian_layout(p, cmd_id, args) {
            return Ok(CmdResult::success(cmd_id, "Applied East Asian typography"));
        }
        let mut applied = false;
        for node in &mut p.inlines {
            if let InlineNode::Run(r) = node {
                if apply_run_property(r, cmd_id, args)? {
                    applied = true;
                }
            }
        }
        if applied {
            p.recompute_summary_mask();
            return Ok(CmdResult::success(cmd_id, "Applied character formatting"));
        }
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn ensure_at_least_one_run(p: &mut Paragraph) {
    let has_run = p.inlines.iter().any(|n| matches!(n, InlineNode::Run(_)));
    if !has_run {
        p.inlines.push(InlineNode::Run(Run {
            attrs: Vec::new(),
            props: RunProps::default(),
            items: vec![RunItem::Text(String::new())],
        }));
    }
}

fn apply_format_painter(
    tab: &mut ManagedDocumentTab,
    p_idx: usize,
) -> Result<CmdResult, EngineCommandError> {
    let copied = tab.state.format_painter.clone();
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        ensure_at_least_one_run(p);
        if let Some(src_props) = copied {
            for node in &mut p.inlines {
                if let InlineNode::Run(r) = node {
                    r.props = src_props.clone();
                }
            }
            p.recompute_summary_mask();
            return Ok(
                CmdResult::success("format.painterApply", "Applied painted formatting")
                    .with_kv("mode", CmdVal::Str("apply".to_string())),
            );
        }
        if let Some(first_props) = p.inlines.iter().find_map(|n| match n {
            InlineNode::Run(r) => Some(r.props.clone()),
            _ => None,
        }) {
            tab.state.format_painter = Some(first_props);
        }
    }
    Ok(
        CmdResult::success("format.painterApply", "Captured source formatting")
            .with_kv("mode", CmdVal::Str("capture".to_string())),
    )
}

fn apply_case_transform(p: &mut Paragraph, cmd_id: &str) -> bool {
    match cmd_id {
        "format.sentenceCase" => transform_paragraph_runs(p, to_sentence_case),
        "format.lowercase" => transform_paragraph_runs(p, |s| s.to_lowercase()),
        "format.uppercase" => transform_paragraph_runs(p, |s| s.to_uppercase()),
        "format.capitalizeEachWord" => transform_paragraph_runs(p, to_title_words),
        "format.toggleCase" => transform_paragraph_runs(p, toggle_case_str),
        _ => return false,
    }
    true
}

fn apply_east_asian_layout(
    p: &mut Paragraph,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> bool {
    match cmd_id {
        "format.eastAsianRuby" => {
            let rt_text = args
                .get("ruby")
                .and_then(CmdVal::as_str)
                .unwrap_or("ふりがな");
            let base = args.get("base").and_then(CmdVal::as_str).unwrap_or("漢字");
            let mut ruby = XmlElement::new("w:ruby");
            let mut rt = XmlElement::new("w:rt");
            rt.children
                .push(XmlNode::Element(make_xml_run_text(rt_text)));
            let mut rb = XmlElement::new("w:rubyBase");
            rb.children.push(XmlNode::Element(make_xml_run_text(base)));
            ruby.children.push(XmlNode::Element(rt));
            ruby.children.push(XmlNode::Element(rb));
            p.inlines.push(InlineNode::Opaque(ruby));
            p.recompute_summary_mask();
            true
        }
        "format.eastAsianEnclosure" => {
            for node in &mut p.inlines {
                if let InlineNode::Run(r) = node {
                    r.props.present = true;
                    set_run_residual(r, "w:eastAsianLayout", "w:combine", "1");
                }
            }
            p.recompute_summary_mask();
            true
        }
        "format.eastAsianCombineChars" => {
            for node in &mut p.inlines {
                if let InlineNode::Run(r) = node {
                    r.props.present = true;
                    set_run_residual(r, "w:eastAsianLayout", "w:combineBrackets", "round");
                }
            }
            p.recompute_summary_mask();
            true
        }
        _ => false,
    }
}

fn make_xml_run_text(text: &str) -> XmlElement {
    let mut r = XmlElement::new("w:r");
    let mut t = XmlElement::new("w:t");
    t.children.push(XmlNode::Text(text.to_string()));
    r.children.push(XmlNode::Element(t));
    r
}

fn apply_run_property(
    r: &mut Run,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<bool, EngineCommandError> {
    r.props.present = true;
    match cmd_id {
        "format.bold" | "font.bold" => r.props.bold = Some(r.props.bold != Some(true)),
        "format.italic" | "font.italic" => r.props.italic = Some(r.props.italic != Some(true)),
        "format.underlineSingle" => set_underline(r, "single"),
        "format.underlineDouble" => set_underline(r, "double"),
        "format.underlineWords" => set_underline(r, "words"),
        "format.underlineDotted" => set_underline(r, "dotted"),
        "format.underlineWave" => set_underline(r, "wave"),
        "format.underlineNone" => r.props.underline = None,
        "format.strike" => r.props.strike = Some(r.props.strike != Some(true)),
        "format.doubleStrike" => r.props.dstrike = Some(r.props.dstrike != Some(true)),
        "format.subscript" => toggle_vert_align(r, VertAlignRun::Subscript),
        "format.superscript" => toggle_vert_align(r, VertAlignRun::Superscript),
        "format.fontSize" | "font.setSize" => {
            let hps = args
                .get("hps")
                .and_then(CmdVal::as_i64)
                .unwrap_or(24)
                .clamp(2, 3276) as i32;
            r.props.size_hps = Some(HalfPt(hps));
        }
        "format.fontGrow" => {
            let cur = r.props.size_hps.map(|h| h.0).unwrap_or(22);
            r.props.size_hps = Some(HalfPt((cur + 2).min(3276)));
        }
        "format.fontShrink" => {
            let cur = r.props.size_hps.map(|h| h.0).unwrap_or(22);
            r.props.size_hps = Some(HalfPt((cur - 2).max(2)));
        }
        "format.allCaps" => r.props.caps = Some(r.props.caps != Some(true)),
        "format.smallCaps" => r.props.small_caps = Some(r.props.small_caps != Some(true)),
        "format.clear" => r.props = RunProps::default(),
        "format.color" | "font.setColor" => {
            let hex = args.get("hex").and_then(CmdVal::as_str).unwrap_or("1F4E79");
            r.props.color_hex = Some(hex.trim_start_matches('#').to_string());
        }
        "format.colorAuto" => {
            r.props.color_hex = None;
            r.props.theme_color = None;
        }
        "format.highlightYellow" => r.props.highlight = Some("yellow".to_string()),
        "format.highlightGreen" => r.props.highlight = Some("green".to_string()),
        "format.highlightCyan" => r.props.highlight = Some("cyan".to_string()),
        "format.highlightMagenta" => r.props.highlight = Some("magenta".to_string()),
        "format.highlightNone" => r.props.highlight = None,
        "format.textEffectOutline" => set_run_residual(r, "w:outline", "w:val", "1"),
        "format.textEffectShadow" => set_run_residual(r, "w:shadow", "w:val", "1"),
        "format.textEffectReflection" => {
            set_run_residual(r, "w14:reflection", "w14:blurRad", "6350")
        }
        "format.textEffectGlow" => set_run_residual(r, "w14:glow", "w14:rad", "63500"),
        "format.charSpacingExpand" => {
            let cur = r.props.char_spacing_twip.map(|t| t.0).unwrap_or(0);
            r.props.char_spacing_twip = Some(Twip(cur + 20));
        }
        "format.charSpacingCondense" => {
            let cur = r.props.char_spacing_twip.map(|t| t.0).unwrap_or(0);
            r.props.char_spacing_twip = Some(Twip(cur - 20));
        }
        "format.charScaleWidth" => {
            let pct = args
                .get("percent")
                .and_then(CmdVal::as_i64)
                .unwrap_or(110)
                .clamp(1, 600) as u16;
            r.props.char_scale_pct = Some(pct);
        }
        "format.kerningEnable" => set_run_residual(r, "w:kern", "w:val", "24"),
        "font.setFamily" => {
            let fam = args
                .get("family")
                .and_then(CmdVal::as_str)
                .unwrap_or("Calibri");
            let mut fs = r.props.fonts.clone().unwrap_or_default();
            fs.ascii = Some(fam.to_string());
            fs.h_ansi = Some(fam.to_string());
            r.props.fonts = Some(fs);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn set_underline(r: &mut Run, val: &str) {
    r.props.underline = Some(UnderlineSpec {
        val: val.to_string(),
        color_hex: None,
        theme_color: None,
        theme_tint: None,
        theme_shade: None,
    });
}

fn toggle_vert_align(r: &mut Run, target: VertAlignRun) {
    r.props.vert_align = if r.props.vert_align == Some(target) {
        Some(VertAlignRun::Baseline)
    } else {
        Some(target)
    };
}

fn set_run_residual(r: &mut Run, qname: &str, attr_k: &str, attr_v: &str) {
    r.props.residual_children.retain(|e| e.qname != qname);
    let mut el = XmlElement::new(qname);
    if qname.starts_with("w14:") {
        el.set_attr(
            "xmlns:w14",
            "http://schemas.microsoft.com/office/word/2010/wordml",
        );
    }
    el.set_attr(attr_k, attr_v);
    r.props.residual_children.push(el);
}

fn dispatch_styles(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "styles.createStyle" => create_or_modify_style(tab, cmd_id, args, true),
        "styles.modifyStyle" => create_or_modify_style(tab, cmd_id, args, false),
        "styles.clearStyle" => {
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            tab.push_structural_undo(cmd_id);
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.props.style_id = None;
                p.props.outline_lvl = None;
                p.recompute_summary_mask();
            }
            Ok(CmdResult::success(cmd_id, "Cleared paragraph style"))
        }
        "styles.manageStyleSet" => {
            let set_name = args
                .get("styleSet")
                .and_then(CmdVal::as_str)
                .unwrap_or("Modern");
            tab.state.style_set_name = set_name.to_string();
            let preset = StyleSetPreset::from_name(set_name).unwrap_or(StyleSetPreset::Modern);
            let installed = apply_style_set_to_stylesheet(&mut tab.session.styles, preset);
            Ok(CmdResult::success(cmd_id, "Updated active style set")
                .with_kv("style_set", CmdVal::Str(tab.state.style_set_name.clone()))
                .with_kv("installed_styles", CmdVal::Int(installed as i64))
                .with_kv(
                    "custom_style_count",
                    CmdVal::Int(tab.state.custom_styles.len() as i64),
                ))
        }
        _ => apply_named_style(tab, cmd_id, blk_idx),
    }
}

fn create_or_modify_style(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
    is_create: bool,
) -> Result<CmdResult, EngineCommandError> {
    let sid = args
        .get("styleId")
        .and_then(CmdVal::as_str)
        .unwrap_or("CustomStyle1")
        .to_string();
    let name = args
        .get("name")
        .and_then(CmdVal::as_str)
        .unwrap_or(&sid)
        .to_string();
    let based = args
        .get("basedOn")
        .and_then(CmdVal::as_str)
        .map(str::to_string);
    let family = args
        .get("family")
        .and_then(CmdVal::as_str)
        .map(str::to_string);
    let size_hps = args.get("hps").and_then(CmdVal::as_i64).map(|v| v as i32);
    let color = args
        .get("color")
        .and_then(CmdVal::as_str)
        .map(|s| s.trim_start_matches('#').to_string());
    let bold = args.get("bold").and_then(CmdVal::as_bool);
    let italic = args.get("italic").and_then(CmdVal::as_bool);

    let mut r_pr = RunProps {
        present: true,
        bold,
        italic,
        size_hps: size_hps.map(HalfPt),
        color_hex: color.clone(),
        ..RunProps::default()
    };
    if let Some(fam) = &family {
        r_pr.fonts = Some(FontSlots {
            ascii: Some(fam.clone()),
            h_ansi: Some(fam.clone()),
            ..FontSlots::default()
        });
    }
    let def = StyleDef {
        style_id: sid.clone(),
        kind: Some(StyleKind::Paragraph),
        based_on: based.clone(),
        is_default: false,
        p_pr: Default::default(),
        r_pr,
        table_conditionals: Default::default(),
    };
    tab.session.styles.styles.insert(sid.clone(), def);
    tab.state.custom_styles.insert(
        sid.clone(),
        CustomStyleRecord {
            style_id: sid.clone(),
            display_name: name,
            based_on: based,
            font_family: family,
            size_hps,
            color_hex: color,
            bold,
            italic,
        },
    );
    let msg = if is_create {
        "Created custom style"
    } else {
        "Modified style"
    };
    Ok(CmdResult::success(cmd_id, msg).with_kv("style_id", CmdVal::Str(sid)))
}

fn apply_named_style(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
) -> Result<CmdResult, EngineCommandError> {
    let (style_id, outline, no_space) = match cmd_id {
        "styles.applyNormal" => ("Normal", None, false),
        "styles.applyNoSpacing" => ("NoSpacing", None, true),
        "styles.applyHeading1" => ("Heading1", Some(0), false),
        "styles.applyHeading2" => ("Heading2", Some(1), false),
        "styles.applyHeading3" => ("Heading3", Some(2), false),
        "styles.applyHeading4" => ("Heading4", Some(3), false),
        "styles.applyHeading5" => ("Heading5", Some(4), false),
        "styles.applyHeading6" => ("Heading6", Some(5), false),
        "styles.applyTitle" => ("Title", Some(0), false),
        "styles.applySubtitle" => ("Subtitle", None, false),
        "styles.applyQuote" => ("Quote", None, false),
        "styles.applyIntenseQuote" => ("IntenseQuote", None, false),
        "styles.applyCode" => ("Code", None, false),
        _ => return Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    };
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    tab.push_structural_undo(cmd_id);
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        p.props.present = true;
        p.props.style_id = Some(style_id.to_string());
        p.props.outline_lvl = outline;
        if no_space {
            p.props.space_before = Some(Twip(0));
            p.props.space_after = Some(Twip(0));
        }
        p.recompute_summary_mask();
    }
    Ok(CmdResult::success(cmd_id, "Applied style")
        .with_kv("style_id", CmdVal::Str(style_id.to_string())))
}
