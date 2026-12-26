// SPDX-License-Identifier: MIT OR Apache-2.0
//! Full paragraph shaping, tab stop solving, bidi visual reordering, and line breaking.

#[allow(unused_imports)]
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::*;
use docx4_chart::compile_chart_layout_with_theme;
use docx4_drawing::DrawingScene;
use docx4_fields::{FieldEvalContext, ParsedField};
use docx4_model::{
    extract_child_runs_from_element, extract_drawing_spec, DrawingSpec, InlineNode, Justification,
    Paragraph, Run, RunItem, TabLeaderKind, TabStopKind, VertAlignRun,
};
use docx4_numbering::ResolvedListMarker;
use docx4_omml::{layout_math_expr, parse_omath_expr, parse_omath_para, MathJustification};
use docx4_style::{ResolvedParagraphStyle, ResolvedRunStyle, StyleSheet, TableCellContext};
use docx4_units::{FieldDirtyMask, HalfPt, Twip};

use crate::engine_cache::*;
use crate::floating_stories::*;
use crate::line_break_hash::*;
use crate::line_emit::*;

fn apply_list_marker_indents(
    para_props: &docx4_model::ParagraphProps,
    p_style: &mut ResolvedParagraphStyle,
    list_marker: Option<&ResolvedListMarker>,
) {
    if let Some(lm) = list_marker {
        if para_props.indent_left.is_none() {
            if let Some(il) = lm.indent_left {
                p_style.indent_left = il;
                if let Some(fl) = para_props.indent_first_line {
                    if para_props.indent_hanging.is_none() && fl.0 > 0 && il.0 > fl.0 {
                        p_style.indent_hanging = Twip(il.0 - fl.0);
                        p_style.indent_first_line = Twip::ZERO;
                        return;
                    }
                }
            }
        }
        if para_props.indent_hanging.is_none() && para_props.indent_first_line.is_none() {
            if let Some(ih) = lm.indent_hanging {
                p_style.indent_hanging = ih;
            }
        }
    }
}

fn apply_revision_color(rs: &mut ResolvedRunStyle, rev_dec: RevisionDecoration) {
    match rev_dec {
        RevisionDecoration::InsertedUnderline => rs.color_hex = "1565C0".to_string(),
        RevisionDecoration::DeletedStrikethrough => rs.color_hex = "C62828".to_string(),
        RevisionDecoration::HyperlinkUnderline => rs.color_hex = "0563C1".to_string(),
        RevisionDecoration::None => {}
    }
}

#[inline]
fn resolve_display_char(ch: char, caps: bool) -> char {
    if caps {
        ch.to_ascii_uppercase()
    } else {
        ch
    }
}

#[inline]
fn resolve_small_caps_size(ch: char, small_caps: bool, size_hps: HalfPt) -> HalfPt {
    if small_caps && ch.is_ascii_lowercase() {
        size_hps.scaled_small_caps_size()
    } else {
        size_hps
    }
}

#[inline]
fn resolve_vert_align_shift_and_size(
    vert_align: VertAlignRun,
    base_hps: HalfPt,
    eff_hps: HalfPt,
) -> (HalfPt, Twip) {
    match vert_align {
        VertAlignRun::Superscript => (
            eff_hps.scaled_script_size(),
            Twip(-((base_hps.to_twip().0 * 36) / 100)),
        ),
        VertAlignRun::Subscript => (
            eff_hps.scaled_script_size(),
            Twip((base_hps.to_twip().0 * 18) / 100),
        ),
        VertAlignRun::Baseline => (eff_hps, Twip::ZERO),
    }
}

#[inline]
fn apply_char_scale_twip(adv: Twip, scale_pct: u16) -> Twip {
    if scale_pct != 100 {
        Twip(((adv.0 as i64 * scale_pct as i64 + 50) / 100) as i32)
    } else {
        adv
    }
}

#[inline]
fn apply_char_spacing_twip(adv: Twip, spacing: Twip) -> Twip {
    if spacing.0 != 0 {
        Twip((adv.0 + spacing.0).max(0))
    } else {
        adv
    }
}

#[inline]
fn build_kinsoku_policy(auto_space_de: bool, auto_space_dn: bool) -> crate::kinsoku::KinsokuPolicy {
    crate::kinsoku::KinsokuPolicy {
        auto_space_cjk_latin: auto_space_de,
        auto_space_cjk_digits: auto_space_dn,
        ..crate::kinsoku::KinsokuPolicy::default()
    }
}

#[inline]
fn compute_cjk_autospace_delta(
    prev_ch: char,
    prev_size_hps: HalfPt,
    disp_ch: char,
    cur_size_hps: HalfPt,
    auto_space_de: bool,
    auto_space_dn: bool,
) -> Twip {
    if is_han_ideograph(prev_ch) || is_han_ideograph(disp_ch) {
        let kin_pol = build_kinsoku_policy(auto_space_de, auto_space_dn);
        let ea_em = if is_han_ideograph(disp_ch) {
            cur_size_hps.to_twip()
        } else {
            prev_size_hps.to_twip()
        };
        crate::kinsoku::cjk_autospace_gap_twip(prev_ch, disp_ch, ea_em, &kin_pol)
    } else {
        Twip::ZERO
    }
}

pub fn layout_paragraph(
    para: &Paragraph,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    doc_grid_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
) -> CachedParagraphLayout {
    layout_paragraph_ex(
        para,
        styles,
        fonts,
        avail_width,
        doc_grid_pitch,
        compat_mode,
        MarkupViewMode::AllMarkup,
    )
}

pub fn layout_paragraph_ex(
    para: &Paragraph,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    doc_grid_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
) -> CachedParagraphLayout {
    let mut fctx = FieldEvalContext::new();
    layout_paragraph_full(
        para,
        styles,
        fonts,
        avail_width,
        doc_grid_pitch,
        compat_mode,
        markup_mode,
        None,
        VisualAssets::default(),
        &mut fctx,
    )
}

fn is_dark_hex_fill(hex: &str) -> bool {
    let h = hex.trim_start_matches('#');
    if h.len() < 6 {
        return false;
    }
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255) as u32;
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255) as u32;
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255) as u32;
    let luma = (77 * r + 150 * g + 29 * b) >> 8;
    luma < 100
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_paragraph_full(
    para: &Paragraph,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    doc_grid_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    list_marker: Option<&ResolvedListMarker>,
    visual_assets: VisualAssets<'_>,
    field_ctx: &mut FieldEvalContext,
) -> CachedParagraphLayout {
    layout_paragraph_full_with_table_ctx(
        para,
        styles,
        fonts,
        avail_width,
        doc_grid_pitch,
        compat_mode,
        markup_mode,
        list_marker,
        visual_assets,
        field_ctx,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_paragraph_full_with_table_ctx(
    para: &Paragraph,
    styles: &StyleSheet,
    fonts: &dyn FontMetricsProvider,
    avail_width: Twip,
    doc_grid_pitch: Option<Twip>,
    compat_mode: CompatibilityMode,
    markup_mode: MarkupViewMode,
    list_marker: Option<&ResolvedListMarker>,
    visual_assets: VisualAssets<'_>,
    field_ctx: &mut FieldEvalContext,
    table_ctx: Option<TableCellContext<'_>>,
    cell_fill_hex: Option<&str>,
) -> CachedParagraphLayout {
    let mut p_style = styles.resolve_paragraph(&para.props, table_ctx);
    let cell_has_dark_fill = cell_fill_hex.map(is_dark_hex_fill).unwrap_or(false);
    apply_list_marker_indents(&para.props, &mut p_style, list_marker);

    struct Atom {
        utf8_start: usize,
        utf8_end: usize,
        ch: char,
        font_family: String,
        r_style: ResolvedRunStyle,
        rev_decoration: RevisionDecoration,
        footnote_ref: Option<i32>,
        endnote_ref: Option<i32>,
        comment_ref: Option<String>,
        baseline_shift: Twip,
        advance: Twip,
        asc: Twip,
        desc: Twip,
        single_h: Twip,
        visual: InlineVisualPayload,
        break_after: LineAfterBreak,
    }

    let mut atoms: Vec<Atom> = Vec::new();
    let mut floating_anchors: Vec<DrawingSpec> = Vec::new();
    let mut field_dirty = FieldDirtyMask::empty();
    let mut byte_cursor = 0usize;

    #[derive(Default)]
    struct ComplexFieldAcc {
        in_instr: bool,
        instr_buf: String,
        cached_buf: String,
        style_run: Option<Run>,
    }
    let mut cf_stack: Vec<ComplexFieldAcc> = Vec::new();

    let push_text_chars = |text: &str,
                           mut rs: ResolvedRunStyle,
                           rev_dec: RevisionDecoration,
                           atoms_out: &mut Vec<Atom>,
                           cursor: &mut usize| {
        apply_revision_color(&mut rs, rev_dec);
        for ch in text.chars() {
            if ch == '\n' {
                let ff = styles.font_for_char(&rs, ' ');
                let (asc, desc, sh) = fonts
                    .vertical_metrics(&ff, rs.bold)
                    .scaled_vertical_twips(rs.size_hps);
                atoms_out.push(Atom {
                    utf8_start: *cursor,
                    utf8_end: *cursor + 1,
                    ch: '\n',
                    font_family: ff,
                    r_style: rs.clone(),
                    rev_decoration: rev_dec,
                    footnote_ref: None,
                    endnote_ref: None,
                    comment_ref: None,
                    baseline_shift: Twip::ZERO,
                    advance: Twip::ZERO,
                    asc,
                    desc,
                    single_h: sh,
                    visual: InlineVisualPayload::None,
                    break_after: LineAfterBreak::None,
                });
                *cursor += 1;
                continue;
            }
            let disp_ch = resolve_display_char(ch, rs.caps);
            let sc_hps = resolve_small_caps_size(ch, rs.small_caps, rs.size_hps);
            let (eff_hps, base_shift) =
                resolve_vert_align_shift_and_size(rs.vert_align, rs.size_hps, sc_hps);
            let c_len = ch.len_utf8();
            let ff = styles.font_for_char(&rs, disp_ch);
            let mut adv = fonts.char_advance_styled_twip(&ff, rs.bold, rs.italic, disp_ch, eff_hps);
            adv = apply_char_scale_twip(adv, rs.char_scale_pct);
            adv = apply_char_spacing_twip(adv, rs.char_spacing_twip);
            if let Some(prev) = atoms_out.last() {
                adv += compute_cjk_autospace_delta(
                    prev.ch,
                    prev.r_style.size_hps,
                    disp_ch,
                    rs.size_hps,
                    p_style.auto_space_de,
                    p_style.auto_space_dn,
                );
            }
            let (asc, desc, sh) = fonts
                .vertical_metrics(&ff, rs.bold)
                .scaled_vertical_twips(rs.size_hps);
            let mut atom_rs = rs.clone();
            atom_rs.size_hps = eff_hps;
            atoms_out.push(Atom {
                utf8_start: *cursor,
                utf8_end: *cursor + c_len,
                ch: disp_ch,
                font_family: ff,
                r_style: atom_rs,
                rev_decoration: rev_dec,
                footnote_ref: None,
                endnote_ref: None,
                comment_ref: None,
                baseline_shift: base_shift,
                advance: adv,
                asc,
                desc,
                single_h: sh,
                visual: InlineVisualPayload::None,
                break_after: LineAfterBreak::None,
            });
            *cursor += c_len;
        }
    };

    let process_run = |r: &Run,
                       rev_dec: RevisionDecoration,
                       include_del: bool,
                       cf_stack: &mut Vec<ComplexFieldAcc>,
                       atoms: &mut Vec<Atom>,
                       floating_anchors: &mut Vec<DrawingSpec>,
                       field_dirty: &mut FieldDirtyMask,
                       byte_cursor: &mut usize,
                       field_ctx: &mut FieldEvalContext| {
        let mut rs = styles.resolve_run(&para.props, &r.props, table_ctx);
        if cell_has_dark_fill
            && r.props.color_hex.is_none()
            && r.props.theme_color.is_none()
            && rs.color_hex.eq_ignore_ascii_case("000000")
        {
            rs.color_hex = "FFFFFF".to_string();
        }
        if rs.vanish {
            return;
        }

        for item in &r.items {
            match item {
                RunItem::Opaque(el) if el.qname == "w:fldChar" => {
                    match el.attr("w:fldCharType") {
                        Some("begin") => {
                            cf_stack.push(ComplexFieldAcc {
                                in_instr: true,
                                instr_buf: String::new(),
                                cached_buf: String::new(),
                                style_run: Some(r.clone()),
                            });
                        }
                        Some("separate") => {
                            if let Some(top) = cf_stack.last_mut() {
                                top.in_instr = false;
                            }
                        }
                        Some("end") => {
                            if let Some(fin) = cf_stack.pop() {
                                let pf = ParsedField::parse(&fin.instr_buf);
                                *field_dirty = field_dirty.union(pf.dirty_mask);
                                let eval_str = field_ctx.evaluate(&pf, Some(&fin.cached_buf));
                                let sr = fin.style_run.as_ref().unwrap_or(r);
                                let s_res = styles.resolve_run(&para.props, &sr.props, table_ctx);
                                push_text_chars(&eval_str, s_res, rev_dec, atoms, byte_cursor);
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                RunItem::Opaque(el) if el.qname == "w:instrText" => {
                    if let Some(top) = cf_stack.last_mut() {
                        if top.in_instr {
                            top.instr_buf.push_str(&el.text_concat());
                        }
                    }
                    continue;
                }
                _ => {}
            }

            if let Some(top) = cf_stack.last_mut() {
                if !top.in_instr {
                    if top.style_run.is_none() {
                        top.style_run = Some(r.clone());
                    }
                    if let RunItem::Text(t) = item {
                        top.cached_buf.push_str(t);
                    }
                }
                continue;
            }

            match item {
                RunItem::Text(t) => {
                    push_text_chars(t, rs.clone(), rev_dec, atoms, byte_cursor);
                }
                RunItem::DeletedText(dt) if include_del => {
                    push_text_chars(dt, rs.clone(), rev_dec, atoms, byte_cursor);
                }
                RunItem::FootnoteReference { id, .. } => {
                    let sup_hps = rs.size_hps.scaled_script_size();
                    let label = format!("{}", id);
                    let mut first = true;
                    for ch in label.chars() {
                        let ff = styles.font_for_char(&rs, ch);
                        let adv = fonts.char_advance_twip(&ff, rs.bold, ch, sup_hps);
                        let (asc, desc, sh) = fonts
                            .vertical_metrics(&ff, rs.bold)
                            .scaled_vertical_twips(rs.size_hps);
                        let mut sup_rs = rs.clone();
                        sup_rs.size_hps = sup_hps;
                        let sup_shift = Twip(-((rs.size_hps.to_twip().0 * 36) / 100));
                        atoms.push(Atom {
                            utf8_start: *byte_cursor,
                            utf8_end: *byte_cursor + 1,
                            ch,
                            font_family: ff,
                            r_style: sup_rs,
                            rev_decoration: rev_dec,
                            footnote_ref: if first { Some(*id) } else { None },
                            endnote_ref: None,
                            comment_ref: None,
                            baseline_shift: sup_shift,
                            advance: adv,
                            asc,
                            desc,
                            single_h: sh,
                            visual: InlineVisualPayload::None,
                            break_after: LineAfterBreak::None,
                        });
                        *byte_cursor += 1;
                        first = false;
                    }
                }
                RunItem::EndnoteReference { id, .. } => {
                    let sup_hps = rs.size_hps.scaled_script_size();
                    let label = crate::footnote_endnote_engine::FootnoteOverflowTracker::format_endnote_marker(
                        *id,
                        None,
                    );
                    let mut first = true;
                    for ch in label.chars() {
                        let ff = styles.font_for_char(&rs, ch);
                        let adv = fonts.char_advance_twip(&ff, rs.bold, ch, sup_hps);
                        let (asc, desc, sh) = fonts
                            .vertical_metrics(&ff, rs.bold)
                            .scaled_vertical_twips(rs.size_hps);
                        let mut sup_rs = rs.clone();
                        sup_rs.size_hps = sup_hps;
                        let sup_shift = Twip(-((rs.size_hps.to_twip().0 * 36) / 100));
                        atoms.push(Atom {
                            utf8_start: *byte_cursor,
                            utf8_end: *byte_cursor + 1,
                            ch,
                            font_family: ff,
                            r_style: sup_rs,
                            rev_decoration: rev_dec,
                            footnote_ref: None,
                            endnote_ref: if first { Some(*id) } else { None },
                            comment_ref: None,
                            baseline_shift: sup_shift,
                            advance: adv,
                            asc,
                            desc,
                            single_h: sh,
                            visual: InlineVisualPayload::None,
                            break_after: LineAfterBreak::None,
                        });
                        *byte_cursor += 1;
                        first = false;
                    }
                }
                RunItem::CommentReference { id, .. } => {
                    if markup_mode == MarkupViewMode::AllMarkup {
                        let ff = styles.font_for_char(&rs, 'C');
                        let sup_hps = HalfPt(14);
                        let (asc, desc, sh) = fonts
                            .vertical_metrics(&ff, rs.bold)
                            .scaled_vertical_twips(rs.size_hps);
                        let mut crs = rs.clone();
                        crs.size_hps = sup_hps;
                        crs.color_hex = "B45309".to_string();
                        crs.shading_fill_hex = Some("FEF3C7".to_string());
                        atoms.push(Atom {
                            utf8_start: *byte_cursor,
                            utf8_end: *byte_cursor + 1,
                            ch: '\u{203B}',
                            font_family: ff,
                            r_style: crs,
                            rev_decoration: RevisionDecoration::None,
                            footnote_ref: None,
                            endnote_ref: None,
                            comment_ref: Some(id.clone()),
                            baseline_shift: Twip(-40),
                            advance: fonts.char_advance_twip("Carlito", false, '*', sup_hps)
                                + Twip(30),
                            asc,
                            desc,
                            single_h: sh,
                            visual: InlineVisualPayload::None,
                            break_after: LineAfterBreak::None,
                        });
                        *byte_cursor += 1;
                    }
                }
                RunItem::Tab => {
                    let ff = styles.font_for_char(&rs, ' ');
                    let (asc, desc, sh) = fonts
                        .vertical_metrics(&ff, rs.bold)
                        .scaled_vertical_twips(rs.size_hps);
                    atoms.push(Atom {
                        utf8_start: *byte_cursor,
                        utf8_end: *byte_cursor + 1,
                        ch: '\t',
                        font_family: ff,
                        r_style: rs.clone(),
                        rev_decoration: rev_dec,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: Twip(720),
                        asc,
                        desc,
                        single_h: sh,
                        visual: InlineVisualPayload::None,
                        break_after: LineAfterBreak::None,
                    });
                    *byte_cursor += 1;
                }
                RunItem::Break(kind) => {
                    let ff = styles.font_for_char(&rs, ' ');
                    let (asc, desc, sh) = fonts
                        .vertical_metrics(&ff, rs.bold)
                        .scaled_vertical_twips(rs.size_hps);
                    let bk = match kind.as_deref() {
                        Some("column") => LineAfterBreak::Column,
                        Some("page") => LineAfterBreak::Page,
                        _ => LineAfterBreak::None,
                    };
                    atoms.push(Atom {
                        utf8_start: *byte_cursor,
                        utf8_end: *byte_cursor + 1,
                        ch: '\n',
                        font_family: ff,
                        r_style: rs.clone(),
                        rev_decoration: rev_dec,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: Twip::ZERO,
                        asc,
                        desc,
                        single_h: sh,
                        visual: InlineVisualPayload::None,
                        break_after: bk,
                    });
                    *byte_cursor += 1;
                }
                RunItem::Opaque(el) if el.qname == "w:br" => {
                    let ff = styles.font_for_char(&rs, ' ');
                    let (asc, desc, sh) = fonts
                        .vertical_metrics(&ff, rs.bold)
                        .scaled_vertical_twips(rs.size_hps);
                    let bk = match el.attr("w:type") {
                        Some("column") => LineAfterBreak::Column,
                        Some("page") => LineAfterBreak::Page,
                        _ => LineAfterBreak::None,
                    };
                    atoms.push(Atom {
                        utf8_start: *byte_cursor,
                        utf8_end: *byte_cursor + 1,
                        ch: '\n',
                        font_family: ff,
                        r_style: rs.clone(),
                        rev_decoration: rev_dec,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: Twip::ZERO,
                        asc,
                        desc,
                        single_h: sh,
                        visual: InlineVisualPayload::None,
                        break_after: bk,
                    });
                    *byte_cursor += 1;
                }
                RunItem::Opaque(el) if el.qname == "w:ptab" => {
                    let ff = styles.font_for_char(&rs, ' ');
                    let (asc, desc, sh) = fonts
                        .vertical_metrics(&ff, rs.bold)
                        .scaled_vertical_twips(rs.size_hps);
                    let alignment = match el
                        .attr("w:alignment")
                        .or_else(|| el.attr("alignment"))
                        .unwrap_or("left")
                    {
                        "right" => TabStopKind::Right,
                        "center" => TabStopKind::Center,
                        _ => TabStopKind::Left,
                    };
                    let leader = match el
                        .attr("w:leader")
                        .or_else(|| el.attr("leader"))
                        .unwrap_or("none")
                    {
                        "dot" => TabLeaderKind::Dot,
                        "hyphen" => TabLeaderKind::Hyphen,
                        "underscore" => TabLeaderKind::Underscore,
                        "middleDot" => TabLeaderKind::MiddleDot,
                        _ => TabLeaderKind::None,
                    };
                    atoms.push(Atom {
                        utf8_start: *byte_cursor,
                        utf8_end: *byte_cursor + 1,
                        ch: '\t',
                        font_family: ff,
                        r_style: rs.clone(),
                        rev_decoration: rev_dec,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: Twip(720),
                        asc,
                        desc,
                        single_h: sh,
                        visual: InlineVisualPayload::PositionalTab { alignment, leader },
                        break_after: LineAfterBreak::None,
                    });
                    *byte_cursor += 1;
                }
                RunItem::Opaque(el)
                    if el.qname == "w:drawing" || el.qname == "mc:AlternateContent" =>
                {
                    if let Some(ds) = extract_drawing_spec(el) {
                        if ds.is_anchor {
                            floating_anchors.push(ds);
                        } else {
                            let resolved_scene: Option<Arc<DrawingScene>> = ds
                                .diagram_data_rel_id
                                .as_deref()
                                .and_then(|drid| visual_assets.get_smartart(drid).cloned())
                                .or_else(|| {
                                    ds.vector_scene.as_ref().map(|sc| Arc::new(sc.clone()))
                                });
                            let vis = if let Some(rid) = &ds.embed_rel_id {
                                if let Some(img) = visual_assets.get_image(rid) {
                                    InlineVisualPayload::Image {
                                        w: ds.width_twip,
                                        h: ds.height_twip,
                                        img: Arc::clone(img),
                                    }
                                } else {
                                    InlineVisualPayload::Shape {
                                        w: ds.width_twip,
                                        h: ds.height_twip,
                                        fill_hex: Some("EEF2F6".to_string()),
                                        stroke_hex: Some("94A3B8".to_string()),
                                    }
                                }
                            } else if let Some(crid) = &ds.chart_rel_id {
                                if let Some(cmodel) = visual_assets.get_chart(crid) {
                                    let compiled = Arc::new(compile_chart_layout_with_theme(
                                        cmodel,
                                        ds.width_twip,
                                        ds.height_twip,
                                        |sc| {
                                            styles.theme_palette.colors.get(sc).map(|rgb| {
                                                format!(
                                                    "{:02X}{:02X}{:02X}",
                                                    rgb[0], rgb[1], rgb[2]
                                                )
                                            })
                                        },
                                    ));
                                    let local_cmds = build_chart_draw_cmds(
                                        &compiled,
                                        Twip::ZERO,
                                        Twip::ZERO,
                                        styles,
                                        fonts,
                                    );
                                    InlineVisualPayload::Chart {
                                        h: ds.height_twip,
                                        chart: compiled,
                                        local_cmds,
                                    }
                                } else {
                                    InlineVisualPayload::Shape {
                                        w: ds.width_twip,
                                        h: ds.height_twip,
                                        fill_hex: Some("F8FAFC".to_string()),
                                        stroke_hex: Some("CBD5E1".to_string()),
                                    }
                                }
                            } else if let Some(scene_arc) = resolved_scene {
                                let mut local_cmds = Vec::new();
                                let mut local_textbox_lines = Vec::new();
                                build_drawing_scene_cmds_and_textboxes(
                                    0,
                                    &scene_arc,
                                    Twip::ZERO,
                                    Twip::ZERO,
                                    styles,
                                    fonts,
                                    compat_mode,
                                    markup_mode,
                                    visual_assets,
                                    &mut local_cmds,
                                    &mut local_textbox_lines,
                                );
                                InlineVisualPayload::VectorScene {
                                    h: ds.height_twip,
                                    scene: scene_arc,
                                    local_cmds,
                                    local_textbox_lines,
                                }
                            } else if ds.diagram_data_rel_id.is_some() {
                                let mut local_cmds = Vec::new();
                                crate::paragraph_layout_passes::emit_algorithmic_smartart_fallback(
                                    crate::smartart_algorithms::SmartArtLayoutFamily::LinearProcess,
                                    &[],
                                    Twip::ZERO,
                                    Twip(-ds.height_twip.0),
                                    ds.width_twip,
                                    ds.height_twip,
                                    styles,
                                    fonts,
                                    &mut local_cmds,
                                );
                                InlineVisualPayload::InlineCommands { local_cmds }
                            } else {
                                InlineVisualPayload::Shape {
                                    w: ds.width_twip,
                                    h: ds.height_twip,
                                    fill_hex: ds.shape_fill_hex.clone(),
                                    stroke_hex: ds.shape_stroke_hex.clone(),
                                }
                            };
                            let ff = styles.font_for_char(&rs, 'A');
                            let (_, desc, font_sh) = fonts
                                .vertical_metrics(&ff, rs.bold)
                                .scaled_vertical_twips(rs.size_hps);
                            atoms.push(Atom {
                                utf8_start: *byte_cursor,
                                utf8_end: *byte_cursor + 1,
                                ch: '\u{FFFC}',
                                font_family: ff,
                                r_style: rs.clone(),
                                rev_decoration: RevisionDecoration::None,
                                footnote_ref: None,
                                endnote_ref: None,
                                comment_ref: None,
                                baseline_shift: Twip::ZERO,
                                advance: ds.width_twip,
                                asc: ds.height_twip,
                                desc,
                                single_h: font_sh,
                                visual: vis,
                                break_after: LineAfterBreak::None,
                            });
                            *byte_cursor += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    };

    let show_markup = markup_mode == MarkupViewMode::AllMarkup;
    for node in &para.inlines {
        match node {
            InlineNode::Run(r) => process_run(
                r,
                RevisionDecoration::None,
                false,
                &mut cf_stack,
                &mut atoms,
                &mut floating_anchors,
                &mut field_dirty,
                &mut byte_cursor,
                field_ctx,
            ),
            InlineNode::Inserted { runs, .. } | InlineNode::MovedTo { runs, .. } => {
                let dec = if show_markup {
                    RevisionDecoration::InsertedUnderline
                } else {
                    RevisionDecoration::None
                };
                for r in runs {
                    process_run(
                        r,
                        dec,
                        false,
                        &mut cf_stack,
                        &mut atoms,
                        &mut floating_anchors,
                        &mut field_dirty,
                        &mut byte_cursor,
                        field_ctx,
                    );
                }
            }
            InlineNode::Deleted { runs, .. } | InlineNode::MovedFrom { runs, .. } => {
                if show_markup {
                    for r in runs {
                        process_run(
                            r,
                            RevisionDecoration::DeletedStrikethrough,
                            true,
                            &mut cf_stack,
                            &mut atoms,
                            &mut floating_anchors,
                            &mut field_dirty,
                            &mut byte_cursor,
                            field_ctx,
                        );
                    }
                }
            }
            InlineNode::Opaque(el) if el.local_name() == "ruby" => {
                let rs =
                    styles.resolve_run(&para.props, &docx4_model::RunProps::default(), table_ctx);
                if let Some(rb) = crate::paragraph_layout_passes::layout_ooxml_ruby_element(
                    el, &rs, styles, fonts,
                ) {
                    let ff = styles.font_for_char(&rs, '漢');
                    let (_, _, sh) = fonts
                        .vertical_metrics(&ff, rs.bold)
                        .scaled_vertical_twips(rs.size_hps);
                    atoms.push(Atom {
                        utf8_start: byte_cursor,
                        utf8_end: byte_cursor + rb.base_text.len().max(1),
                        ch: '\u{FFFC}',
                        font_family: ff,
                        r_style: rs,
                        rev_decoration: RevisionDecoration::None,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: rb.total_width,
                        asc: rb.total_ascent,
                        desc: rb.total_descent,
                        single_h: sh,
                        visual: InlineVisualPayload::InlineCommands {
                            local_cmds: rb.local_cmds,
                        },
                        break_after: LineAfterBreak::None,
                    });
                    byte_cursor += rb.base_text.len().max(1);
                }
            }
            InlineNode::Hyperlink(hl) => {
                for ch in &hl.children {
                    if let InlineNode::Run(r) = ch {
                        process_run(
                            r,
                            RevisionDecoration::HyperlinkUnderline,
                            false,
                            &mut cf_stack,
                            &mut atoms,
                            &mut floating_anchors,
                            &mut field_dirty,
                            &mut byte_cursor,
                            field_ctx,
                        );
                    }
                }
            }
            InlineNode::SimpleField(fld) => {
                let pf = ParsedField::parse(&fld.instr);
                field_dirty = field_dirty.union(pf.dirty_mask);
                let cached = fld.plain_text();
                let eval_str = field_ctx.evaluate(&pf, Some(&cached));
                let sample_rpr = fld
                    .children
                    .iter()
                    .find_map(|c| match c {
                        InlineNode::Run(r) => Some(r.props.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let rs = styles.resolve_run(&para.props, &sample_rpr, table_ctx);
                push_text_chars(
                    &eval_str,
                    rs,
                    RevisionDecoration::None,
                    &mut atoms,
                    &mut byte_cursor,
                );
            }
            InlineNode::Sdt(sdt) => {
                for ch in &sdt.children {
                    if let InlineNode::Run(r) = ch {
                        process_run(
                            r,
                            RevisionDecoration::None,
                            false,
                            &mut cf_stack,
                            &mut atoms,
                            &mut floating_anchors,
                            &mut field_dirty,
                            &mut byte_cursor,
                            field_ctx,
                        );
                    }
                }
            }
            InlineNode::SmartTag(st) => {
                for ch in &st.children {
                    if let InlineNode::Run(r) = ch {
                        process_run(
                            r,
                            RevisionDecoration::None,
                            false,
                            &mut cf_stack,
                            &mut atoms,
                            &mut floating_anchors,
                            &mut field_dirty,
                            &mut byte_cursor,
                            field_ctx,
                        );
                    }
                }
            }
            InlineNode::Opaque(el) if el.qname == "w:hyperlink" => {
                for r in extract_child_runs_from_element(el) {
                    process_run(
                        &r,
                        RevisionDecoration::HyperlinkUnderline,
                        false,
                        &mut cf_stack,
                        &mut atoms,
                        &mut floating_anchors,
                        &mut field_dirty,
                        &mut byte_cursor,
                        field_ctx,
                    );
                }
            }
            InlineNode::Opaque(el) if el.qname == "w:fldSimple" => {
                let instr = el.attr("w:instr").unwrap_or("");
                let pf = ParsedField::parse(instr);
                field_dirty = field_dirty.union(pf.dirty_mask);
                let child_runs = extract_child_runs_from_element(el);
                let cached: String = child_runs
                    .iter()
                    .flat_map(|r| r.items.iter())
                    .filter_map(|it| match it {
                        RunItem::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect();
                let eval_str = field_ctx.evaluate(&pf, Some(&cached));
                let sample_rpr = child_runs
                    .first()
                    .map(|r| &r.props)
                    .cloned()
                    .unwrap_or_default();
                let rs = styles.resolve_run(&para.props, &sample_rpr, table_ctx);
                push_text_chars(
                    &eval_str,
                    rs,
                    RevisionDecoration::None,
                    &mut atoms,
                    &mut byte_cursor,
                );
            }
            InlineNode::Opaque(el)
                if el.qname == "m:oMathPara" || el.local_name() == "oMathPara" =>
            {
                if let Some(mp) = parse_omath_para(el) {
                    if para.props.justification.is_none() {
                        p_style.justification = match mp.justification {
                            MathJustification::Left => Justification::Start,
                            MathJustification::Right => Justification::End,
                            MathJustification::Center | MathJustification::CenterGroup => {
                                Justification::Center
                            }
                        };
                    }
                    let def_rs = styles.resolve_run(
                        &para.props,
                        &docx4_model::RunProps::default(),
                        table_ctx,
                    );
                    let base_ff = styles.font_for_char(&def_rs, 'x');
                    let ea_ff = styles.font_for_char(&def_rs, '한');
                    let oracle = LayoutFontMathOracle::new(fonts);
                    for (eq_i, expr) in mp.expressions.iter().enumerate() {
                        if eq_i > 0 {
                            atoms.push(Atom {
                                utf8_start: byte_cursor,
                                utf8_end: byte_cursor + 1,
                                ch: '\n',
                                font_family: base_ff.clone(),
                                r_style: def_rs.clone(),
                                rev_decoration: RevisionDecoration::None,
                                footnote_ref: None,
                                endnote_ref: None,
                                comment_ref: None,
                                baseline_shift: Twip::ZERO,
                                advance: Twip::ZERO,
                                asc: Twip(200),
                                desc: Twip(60),
                                single_h: Twip(260),
                                visual: InlineVisualPayload::None,
                                break_after: LineAfterBreak::None,
                            });
                            byte_cursor += 1;
                        }
                        let laid = Arc::new(layout_math_expr(
                            expr,
                            true,
                            def_rs.size_hps,
                            &base_ff,
                            &ea_ff,
                            &def_rs.color_hex,
                            &oracle,
                        ));
                        let pad = Twip(70);
                        let asc = laid.ascent + pad;
                        let desc = laid.descent + pad;
                        atoms.push(Atom {
                            utf8_start: byte_cursor,
                            utf8_end: byte_cursor + 1,
                            ch: '\u{FFFC}',
                            font_family: base_ff.clone(),
                            r_style: def_rs.clone(),
                            rev_decoration: RevisionDecoration::None,
                            footnote_ref: None,
                            endnote_ref: None,
                            comment_ref: None,
                            baseline_shift: Twip::ZERO,
                            advance: laid.width,
                            asc,
                            desc,
                            single_h: asc + desc,
                            visual: InlineVisualPayload::Math { math: laid },
                            break_after: LineAfterBreak::None,
                        });
                        byte_cursor += 1;
                    }
                }
            }
            InlineNode::Opaque(el) if el.qname == "m:oMath" || el.local_name() == "oMath" => {
                if let Some(expr) = parse_omath_expr(el) {
                    let is_standalone = para.inlines.iter().all(|n| {
                        matches!(
                            n,
                            InlineNode::BookmarkStart { .. } | InlineNode::BookmarkEnd { .. }
                        ) || matches!(n, InlineNode::Opaque(e) if e.qname == "m:oMath" || e.local_name() == "oMath")
                    });
                    if is_standalone && para.props.justification.is_none() {
                        p_style.justification = Justification::Center;
                    }
                    let def_rs = styles.resolve_run(
                        &para.props,
                        &docx4_model::RunProps::default(),
                        table_ctx,
                    );
                    let base_ff = styles.font_for_char(&def_rs, 'x');
                    let ea_ff = styles.font_for_char(&def_rs, '한');
                    let oracle = LayoutFontMathOracle::new(fonts);
                    let laid = Arc::new(layout_math_expr(
                        &expr,
                        is_standalone,
                        def_rs.size_hps,
                        &base_ff,
                        &ea_ff,
                        &def_rs.color_hex,
                        &oracle,
                    ));
                    let pad = if is_standalone { Twip(60) } else { Twip(16) };
                    let asc = laid.ascent + pad;
                    let desc = laid.descent + pad;
                    atoms.push(Atom {
                        utf8_start: byte_cursor,
                        utf8_end: byte_cursor + 1,
                        ch: '\u{FFFC}',
                        font_family: base_ff,
                        r_style: def_rs,
                        rev_decoration: RevisionDecoration::None,
                        footnote_ref: None,
                        endnote_ref: None,
                        comment_ref: None,
                        baseline_shift: Twip::ZERO,
                        advance: laid.width,
                        asc,
                        desc,
                        single_h: asc + desc,
                        visual: InlineVisualPayload::Math { math: laid },
                        break_after: LineAfterBreak::None,
                    });
                    byte_cursor += 1;
                }
            }
            InlineNode::CommentRangeStart { id, .. } if show_markup => {
                let def_rs =
                    styles.resolve_run(&para.props, &docx4_model::RunProps::default(), table_ctx);
                let ff = styles.font_for_char(&def_rs, ' ');
                let (asc, desc, sh) = fonts
                    .vertical_metrics(&ff, false)
                    .scaled_vertical_twips(def_rs.size_hps);
                atoms.push(Atom {
                    utf8_start: byte_cursor,
                    utf8_end: byte_cursor,
                    ch: '\u{200B}',
                    font_family: ff,
                    r_style: def_rs,
                    rev_decoration: RevisionDecoration::None,
                    footnote_ref: None,
                    endnote_ref: None,
                    comment_ref: Some(id.clone()),
                    baseline_shift: Twip::ZERO,
                    advance: Twip::ZERO,
                    asc,
                    desc,
                    single_h: sh,
                    visual: InlineVisualPayload::None,
                    break_after: LineAfterBreak::None,
                });
            }
            _ => {}
        }
    }

    let def_r = styles.resolve_run(&para.props, &docx4_model::RunProps::default(), table_ctx);
    let marker_metrics = list_marker.and_then(|lm| {
        if lm.text.is_empty() {
            return None;
        }
        let ff = lm
            .font_family
            .clone()
            .unwrap_or_else(|| styles.font_for_char(&def_r, lm.text.chars().next().unwrap_or('1')));
        let mut mw = 0i32;
        for ch in lm.text.chars() {
            mw += fonts
                .char_advance_styled_twip(&ff, def_r.bold, false, ch, def_r.size_hps)
                .0;
        }
        let default_x = Twip((p_style.indent_left.0 - p_style.indent_hanging.0).max(0));
        Some((default_x, mw, ff))
    });
    let build_marker_cmd_at = |base_off: Twip, override_x: Option<Twip>| -> Option<DrawCmd> {
        let lm = list_marker?;
        if lm.text.is_empty() {
            return None;
        }
        let (default_x, _, ff) = marker_metrics.as_ref()?;
        let marker_x = override_x.unwrap_or(*default_x);
        let col = lm
            .color_hex
            .clone()
            .unwrap_or_else(|| def_r.color_hex.clone());
        Some(DrawCmd::DrawGlyphCluster {
            font_family: ff.clone(),
            size_hps: def_r.size_hps,
            bold: def_r.bold,
            italic: false,
            color_hex: col,
            x: marker_x,
            baseline_y: base_off,
            text: lm.text.clone(),
        })
    };

    if atoms.is_empty() {
        let empty_r = para
            .props
            .residual_children
            .iter()
            .find(|c| c.qname == "w:rPr")
            .map(|rpr_el| {
                styles.resolve_run(&para.props, &docx4_model::parse_r_pr(rpr_el), table_ctx)
            })
            .unwrap_or_else(|| def_r.clone());
        let ff = styles.font_for_char(&empty_r, 'A');
        let (asc, _desc, sh) = fonts
            .vertical_metrics(&ff, empty_r.bold)
            .scaled_vertical_twips(empty_r.size_hps);
        let (line_h, base_off) = compute_word_line_box(&p_style, asc, sh, sh, doc_grid_pitch);
        let mcmd = build_marker_cmd_at(base_off, None);
        let mut pre = Vec::new();
        if let Some(c) = mcmd {
            pre.push(c);
        }
        return CachedParagraphLayout {
            lines: vec![Arc::new(LaidOutLine {
                after_break: LineAfterBreak::None,
                utf8_start: 0,
                utf8_end: 0,
                x_twip: p_style.indent_left + p_style.indent_first_line - p_style.indent_hanging,
                width_twip: avail_width,
                height_twip: line_h,
                baseline_offset_twip: base_off,
                has_revision: false,
                referenced_footnotes: Vec::new(),
                referenced_endnotes: Vec::new(),
                referenced_comments: Vec::new(),
                clusters: Vec::new(),
                prebuilt_cmds: pre,
                inline_math_boxes: Vec::new(),
                inline_vector_scenes: Vec::new(),
                inline_charts: Vec::new(),
            })],
            floating_anchors,
            field_dirty_mask: field_dirty,
            space_before: p_style.space_before,
            space_after: p_style.space_after,
            style_id: para.props.style_id.clone(),
            p_style,
        };
    }

    let mut drop_cap_solved: Option<(
        crate::drop_cap::SolvedDropCapBox,
        String,
        String,
        bool,
        bool,
        String,
    )> = None;
    let mut start_idx = 0usize;
    if let Some(fp) = &p_style.frame_pr {
        if let Some(dc_raw) = &fp.drop_cap {
            let placement = crate::drop_cap::DropCapPlacement::from_ooxml(dc_raw);
            if placement != crate::drop_cap::DropCapPlacement::None
                && !atoms.is_empty()
                && atoms[0].ch != '\n'
            {
                let first_a = &atoms[0];
                let init_str = first_a.ch.to_string();
                let dc_spec = crate::drop_cap::DropCapSpec {
                    placement,
                    span_lines: fp.lines.unwrap_or(3).max(1) as usize,
                    h_space_twip: fp.h_space.unwrap_or(Twip(120)),
                    v_space_twip: fp.v_space.unwrap_or(Twip::ZERO),
                    initial_text: init_str.clone(),
                    body_line_height_twip: first_a.single_h.max(Twip(240)),
                    cap_height_ratio_permille: 720,
                };
                let solved = crate::drop_cap::solve_drop_cap_box(
                    &dc_spec,
                    p_style.indent_left,
                    Twip::ZERO,
                    |txt, hps| {
                        txt.chars()
                            .map(|c| {
                                fonts.char_advance_styled_twip(
                                    &first_a.font_family,
                                    first_a.r_style.bold,
                                    first_a.r_style.italic,
                                    c,
                                    hps,
                                )
                            })
                            .fold(Twip::ZERO, |acc, w| acc + w)
                    },
                );
                drop_cap_solved = Some((
                    solved,
                    init_str,
                    first_a.font_family.clone(),
                    first_a.r_style.bold,
                    first_a.r_style.italic,
                    first_a.r_style.color_hex.clone(),
                ));
                start_idx = 1;
            }
        }
    }

    let default_tab_stop = if visual_assets.default_tab_stop_twip > 0 {
        Twip(visual_assets.default_tab_stop_twip.max(20))
    } else {
        Twip(720)
    };
    let tab_table = crate::tab_leader_solver::ResolvedTabTable::build(
        &p_style.tabs,
        default_tab_stop,
        p_style.indent_left,
        p_style.indent_hanging,
    );
    let resolve_next_tab = |x_pos: i32| -> (i32, TabStopKind, TabLeaderKind) {
        let r = tab_table.resolve_next(Twip(x_pos), Twip::ZERO, None);
        (r.tab_stop_pos.0, r.kind, r.leader)
    };

    let mut lines = Vec::new();
    let total = atoms.len();

    let mut kp_planned_breaks: Option<Vec<usize>> = None;
    let mut kp_break_cursor = 0usize;
    if p_style.justification == Justification::Both
        && drop_cap_solved.is_none()
        && !atoms
            .iter()
            .any(|a| matches!(a.ch, '\t' | '\n' | '\u{FFFC}'))
    {
        let mut word_spans = Vec::new();
        let mut wi = start_idx;
        while wi < atoms.len() {
            while wi < atoms.len() && atoms[wi].ch == ' ' {
                wi += 1;
            }
            if wi >= atoms.len() {
                break;
            }
            let w_start = wi;
            let mut w_w = 0i32;
            while wi < atoms.len() && atoms[wi].ch != ' ' {
                w_w += atoms[wi].advance.0;
                wi += 1;
            }
            let mut sp_w = 0i32;
            while wi < atoms.len() && atoms[wi].ch == ' ' {
                sp_w += atoms[wi].advance.0;
                wi += 1;
            }
            word_spans.push(crate::paragraph_layout_passes::ParagraphWordSpan {
                atom_start: w_start,
                atom_end: wi,
                width_twip: w_w,
                trailing_space_twip: sp_w,
                ends_with_hyphen_penalty: None,
            });
        }
        let first_x = p_style.indent_left + p_style.indent_first_line - p_style.indent_hanging;
        let first_w = Twip((avail_width.0 - first_x.0 - p_style.indent_right.0).max(360));
        let sub_w = Twip((avail_width.0 - p_style.indent_left.0 - p_style.indent_right.0).max(360));
        kp_planned_breaks = crate::paragraph_layout_passes::compute_knuth_plass_atom_breaks(
            &word_spans,
            first_w,
            sub_w,
            1_000,
        );
    }

    while start_idx < total {
        let line_num_in_para = lines.len();
        let is_first_line = line_num_in_para == 0;
        let dc_indent = drop_cap_solved
            .as_ref()
            .and_then(|(dc, _, _, _, _, _)| {
                if line_num_in_para < dc.affected_lines {
                    dc.exclusion_aabb
                        .map(|b| (b.max_x.0 - p_style.indent_left.0).max(0))
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let base_line_x = if is_first_line && list_marker.is_none() && dc_indent == 0 {
            Twip(
                (p_style.indent_left.0 + p_style.indent_first_line.0 - p_style.indent_hanging.0)
                    .max(0),
            )
        } else if is_first_line
            && dc_indent == 0
            && !matches!(
                p_style.justification,
                Justification::Center | Justification::End
            )
        {
            if let Some((mx, mw, _)) = &marker_metrics {
                if mx.0 + *mw + 20 > p_style.indent_left.0 {
                    let (next_tab_x, _, _) = resolve_next_tab(mx.0 + *mw + 40);
                    Twip(
                        next_tab_x
                            .min(avail_width.0 - 360)
                            .max(p_style.indent_left.0),
                    )
                } else {
                    p_style.indent_left
                }
            } else {
                p_style.indent_left
            }
        } else {
            p_style.indent_left + Twip(dc_indent)
        };
        let line_x = base_line_x;
        let max_w = (avail_width.0 - line_x.0 - p_style.indent_right.0).max(240);

        let mut cur_w = 0i32;
        let mut last_break_end: Option<usize> = None;
        let mut idx = start_idx;
        let mut forced_newline = false;
        let mut injected_hyphen = false;

        if let Some(ref kp_breaks) = kp_planned_breaks {
            if kp_break_cursor < kp_breaks.len() {
                let target_end = kp_breaks[kp_break_cursor].min(total);
                if target_end > start_idx {
                    idx = target_end;
                    kp_break_cursor += 1;
                }
            }
        }

        if idx == start_idx && p_style.top_line_punct && idx < total {
            let kin_pol = crate::kinsoku::KinsokuPolicy {
                compress_top_line_punct: true,
                ..crate::kinsoku::KinsokuPolicy::default()
            };
            let comp = crate::kinsoku::top_line_opening_punct_compression_twip(
                atoms[idx].ch,
                atoms[idx].advance,
                &kin_pol,
            );
            cur_w -= (atoms[idx].advance.0 - comp.0).max(0);
        }

        while (kp_planned_breaks.is_none() || idx == start_idx) && idx < total {
            let a = &atoms[idx];
            if a.ch == '\n' {
                idx += 1;
                forced_newline = true;
                break;
            }
            if a.ch == '\u{200B}' {
                idx += 1;
                continue;
            }
            if a.ch == '\t' {
                if let InlineVisualPayload::PositionalTab { alignment, .. } = a.visual {
                    match alignment {
                        TabStopKind::Right | TabStopKind::Center => {
                            // Text following a right/center positional tab is laid out to the left
                            // of the target edge, so only reserve minimum inter-segment gap here.
                            cur_w += 40;
                        }
                        _ => {
                            let tab_adv = (line_x.0 - (line_x.0 + cur_w)).max(40);
                            cur_w = (cur_w + tab_adv).min(max_w);
                        }
                    }
                    last_break_end = Some(idx + 1);
                    idx += 1;
                    continue;
                }
                let (target_x, _, _) = resolve_next_tab(line_x.0 + cur_w);
                let tab_adv = (target_x - (line_x.0 + cur_w)).max(40);
                if cur_w + tab_adv > max_w && idx > start_idx {
                    if cur_w >= max_w {
                        break;
                    }
                    // Consume this tab to fill right up to the right margin, then wrap subsequent items.
                    idx += 1;
                    break;
                }
                cur_w += tab_adv;
                last_break_end = Some(idx + 1);
                idx += 1;
                continue;
            }
            if a.ch == ' ' {
                cur_w += a.advance.0;
                last_break_end = Some(idx + 1);
                idx += 1;
                continue;
            }

            if cur_w + a.advance.0 > max_w && idx > start_idx {
                let mut shrunk_fit = false;
                if compat_mode == CompatibilityMode::Word2013PlusMode15
                    && p_style.justification == Justification::Both
                {
                    let spaces_cnt = atoms[start_idx..idx].iter().filter(|x| x.ch == ' ').count();
                    let nom_space = atoms[start_idx..idx]
                        .iter()
                        .find(|x| x.ch == ' ')
                        .map(|x| x.advance)
                        .unwrap_or(Twip(50));
                    let mut word_end = idx;
                    let mut word_w = 0i32;
                    while word_end < total
                        && atoms[word_end].ch != ' '
                        && atoms[word_end].ch != '\n'
                        && atoms[word_end].ch != '\t'
                    {
                        word_w += atoms[word_end].advance.0;
                        word_end += 1;
                    }
                    let non_sp_w =
                        Twip((cur_w + word_w - (spaces_cnt as i32) * nom_space.0).max(0));
                    if crate::linebreak_uax14::can_fit_with_word2013_space_shrink(
                        non_sp_w,
                        nom_space,
                        spaces_cnt,
                        Twip(max_w),
                    )
                    .is_some()
                    {
                        idx = word_end;
                        shrunk_fit = true;
                    }
                }

                if !shrunk_fit && visual_assets.auto_hyphenation && !p_style.suppress_auto_hyphens {
                    let word_start = last_break_end.unwrap_or(start_idx);
                    let mut word_end = idx;
                    while word_end < total && atoms[word_end].ch.is_ascii_alphabetic() {
                        word_end += 1;
                    }
                    if word_end > word_start + 4
                        && atoms[word_start..word_end]
                            .iter()
                            .all(|x| x.ch.is_ascii_alphabetic())
                    {
                        let word_str: String =
                            atoms[word_start..word_end].iter().map(|x| x.ch).collect();
                        let pre_word_w: i32 = atoms[start_idx..word_start]
                            .iter()
                            .map(|x| x.advance.0)
                            .sum();
                        let rem_for_word = Twip((max_w - pre_word_w).max(0));
                        let sample_a = &atoms[word_start];
                        let hyph_w = fonts.char_advance_styled_twip(
                            &sample_a.font_family,
                            sample_a.r_style.bold,
                            sample_a.r_style.italic,
                            '-',
                            sample_a.r_style.size_hps,
                        );
                        let hcfg = crate::hyphen_wrap::HyphenationConfig {
                            auto_hyphenation: true,
                            ..crate::hyphen_wrap::HyphenationConfig::default()
                        };
                        let hyph_engine = docx4_proof::hyphen_liang::Hyphenator::default();
                        if let Some(choice) = crate::hyphen_wrap::find_best_hyphen_split(
                            &word_str,
                            rem_for_word,
                            hyph_w,
                            0,
                            &hcfg,
                            &hyph_engine,
                            |prefix| {
                                Twip(
                                    atoms[word_start..(word_start + prefix.len())]
                                        .iter()
                                        .map(|x| x.advance.0)
                                        .sum(),
                                )
                            },
                        ) {
                            let split_idx = word_start + choice.split_byte_offset;
                            if split_idx > start_idx && split_idx < word_end {
                                idx = split_idx;
                                injected_hyphen = true;
                                shrunk_fit = true;
                            }
                        }
                    }
                }

                if !shrunk_fit {
                    if let Some(brk) = last_break_end {
                        if brk > start_idx {
                            idx = brk;
                        }
                    }
                }
                break;
            }

            cur_w += a.advance.0;
            if is_break_opportunity_with_policies(
                a.ch,
                atoms.get(idx + 1).map(|n| n.ch),
                p_style.word_wrap,
                p_style.kinsoku,
                compat_mode != CompatibilityMode::Word2007Mode12,
            ) {
                last_break_end = Some(idx + 1);
            }
            idx += 1;
        }

        let slice = &atoms[start_idx..idx];
        let mut last_non_space = slice.len();
        while last_non_space > 0
            && (slice[last_non_space - 1].ch == ' ' || slice[last_non_space - 1].ch == '\n')
        {
            last_non_space -= 1;
        }

        let has_tab_on_line = slice[..last_non_space].iter().any(|a| a.ch == '\t');
        let mut measured_vis_w = 0i32;
        for (si, a) in slice[..last_non_space].iter().enumerate() {
            if a.ch == '\t' {
                let (tx, tkind, _) = match a.visual {
                    InlineVisualPayload::PositionalTab { alignment, leader } => {
                        let ptx = match alignment {
                            TabStopKind::Right => avail_width.0 - p_style.indent_right.0,
                            TabStopKind::Center => line_x.0 + max_w / 2,
                            _ => line_x.0,
                        };
                        (ptx, alignment, leader)
                    }
                    _ => resolve_next_tab(line_x.0 + measured_vis_w),
                };
                let mut seg_w = 0i32;
                let mut dec_w = None;
                for nxt in &slice[(si + 1)..last_non_space] {
                    if nxt.ch == '\t' {
                        break;
                    }
                    if nxt.ch == '.' && dec_w.is_none() {
                        dec_w = Some(seg_w);
                    }
                    seg_w += nxt.advance.0;
                }
                let shifted_target = match tkind {
                    TabStopKind::Center => tx - seg_w / 2,
                    TabStopKind::Right => tx - seg_w,
                    TabStopKind::Decimal => tx - dec_w.unwrap_or(seg_w),
                    _ => tx.min(line_x.0 + max_w),
                };
                measured_vis_w = (shifted_target - line_x.0).max(measured_vis_w + 40);
            } else {
                measured_vis_w += a.advance.0;
            }
        }
        if injected_hyphen {
            if let Some(last_a) = slice[..last_non_space].last() {
                measured_vis_w += fonts
                    .char_advance_styled_twip(
                        &last_a.font_family,
                        last_a.r_style.bold,
                        last_a.r_style.italic,
                        '-',
                        last_a.r_style.size_hps,
                    )
                    .0;
            }
        }

        let visible_w = measured_vis_w;
        let is_last_para_line = idx == total || forced_newline;
        let inter_word_spaces = slice[..last_non_space]
            .iter()
            .filter(|a| a.ch == ' ')
            .count() as i32;

        let line_chars: Vec<char> = slice[..last_non_space].iter().map(|a| a.ch).collect();
        let just_strategy = crate::line_justification_kashida::select_justification_strategy(
            p_style.justification,
            &line_chars,
            is_last_para_line,
            has_tab_on_line,
        );
        let just_deltas = if just_strategy
            != crate::line_justification_kashida::JustificationStrategy::None
            && max_w > visible_w
        {
            crate::line_justification_kashida::compute_line_justification_deltas(
                just_strategy,
                &line_chars,
                max_w - visible_w,
                120,
            )
        } else {
            Vec::new()
        };
        let space_delta = if p_style.justification == Justification::Both
            && !is_last_para_line
            && !has_tab_on_line
            && inter_word_spaces > 0
            && just_deltas.is_empty()
        {
            (max_w - visible_w) / inter_word_spaces
        } else {
            0
        };

        let align_shift = if has_tab_on_line {
            0
        } else {
            match p_style.justification {
                Justification::Center => ((max_w - visible_w).max(0)) / 2,
                Justification::End => (max_w - visible_w).max(0),
                _ => {
                    if p_style.bidi && p_style.justification == Justification::Start {
                        (max_w - visible_w).max(0)
                    } else {
                        0
                    }
                }
            }
        };

        let mut max_asc = Twip::ZERO;
        let mut max_desc = Twip::ZERO;
        let mut tallest_single_run_h = Twip::ZERO;
        for a in slice {
            if a.ch != ' ' && a.ch != '\t' && a.ch != '\u{3000}' && a.ch != '\u{200B}' {
                if a.asc > max_asc {
                    max_asc = a.asc;
                }
                if a.desc > max_desc {
                    max_desc = a.desc;
                }
                if a.single_h > tallest_single_run_h {
                    tallest_single_run_h = a.single_h;
                }
            }
        }
        if tallest_single_run_h == Twip::ZERO {
            max_asc = slice[0].asc;
            max_desc = slice[0].desc;
            tallest_single_run_h = slice[0].single_h;
        }
        let combined_h = max_asc + max_desc;
        let (line_h, baseline_off) = compute_word_line_box(
            &p_style,
            max_asc,
            combined_h,
            tallest_single_run_h,
            doc_grid_pitch,
        );

        let has_rtl_char = p_style.bidi || slice.iter().any(|a| is_rtl_bidi_char(a.ch));
        let shaped_rtl_map: Option<Vec<char>> = if has_rtl_char {
            let raw_line: String = slice.iter().map(|a| a.ch).collect();
            let dir = if p_style.bidi {
                docx4_shaping::bidi_uax9::ParagraphDirection::RightToLeft
            } else {
                docx4_shaping::bidi_uax9::ParagraphDirection::LeftToRight
            };
            let base_ff = styles.font_for_char(&def_r, 'A');
            let shaped = docx4_shaping::shape_line_visual(
                &raw_line,
                &base_ff,
                def_r.size_hps,
                def_r.bold,
                dir,
                fonts.resolve_ttf(&base_ff, def_r.bold, 'A'),
            );
            let chars: Vec<char> = shaped.visual_text.chars().collect();
            if chars.len() == slice.len() {
                Some(chars)
            } else {
                None
            }
        } else {
            None
        };

        let mut clusters = Vec::with_capacity(slice.len() + 1);
        let mut inline_visuals = Vec::new();
        let mut x_cursor = Twip(align_shift);
        let mut has_revision = false;
        let mut referenced_footnotes = Vec::new();
        let mut referenced_endnotes = Vec::new();
        let mut referenced_comments = Vec::new();

        for (s_i, a) in slice.iter().enumerate() {
            if let Some(fid) = a.footnote_ref {
                referenced_footnotes.push(fid);
            }
            if let Some(eid) = a.endnote_ref {
                referenced_endnotes.push(eid);
            }
            if let Some(cid) = &a.comment_ref {
                if !referenced_comments.contains(cid) {
                    referenced_comments.push(cid.clone());
                }
            }
            if a.ch == '\u{200B}' {
                continue;
            }
            let is_trailing = s_i >= last_non_space;
            let mut adv = a.advance;
            let mut tab_leader_info = None;
            if a.ch == '\t' {
                let (tx, tkind, tleader) = match a.visual {
                    InlineVisualPayload::PositionalTab { alignment, leader } => {
                        let ptx = match alignment {
                            TabStopKind::Right => avail_width.0 - p_style.indent_right.0,
                            TabStopKind::Center => line_x.0 + max_w / 2,
                            _ => line_x.0,
                        };
                        (ptx, alignment, leader)
                    }
                    _ => resolve_next_tab(line_x.0 + x_cursor.0),
                };
                let mut seg_w = 0i32;
                let mut dec_w = None;
                for nxt in &slice[(s_i + 1)..last_non_space] {
                    if nxt.ch == '\t' {
                        break;
                    }
                    if nxt.ch == '.' && dec_w.is_none() {
                        dec_w = Some(seg_w);
                    }
                    seg_w += nxt.advance.0;
                }
                let shifted_target = match tkind {
                    TabStopKind::Center => tx - seg_w / 2,
                    TabStopKind::Right => tx - seg_w,
                    TabStopKind::Decimal => tx - dec_w.unwrap_or(seg_w),
                    _ => tx.min(line_x.0 + max_w),
                };
                let span_w = Twip((shifted_target - (line_x.0 + x_cursor.0)).max(40));
                adv = span_w;
                if tleader != TabLeaderKind::None {
                    tab_leader_info = Some((tleader, span_w));
                }
            } else if !is_trailing {
                if let Some(jd) = just_deltas.get(s_i) {
                    if jd.extra_advance_twip != 0 {
                        adv = Twip((adv.0 + jd.extra_advance_twip).max(20));
                    }
                } else if a.ch == ' ' && space_delta != 0 {
                    adv = Twip((adv.0 + space_delta).max(20));
                }
            }
            if matches!(
                a.rev_decoration,
                RevisionDecoration::InsertedUnderline | RevisionDecoration::DeletedStrikethrough
            ) {
                has_revision = true;
            }
            if !matches!(
                a.visual,
                InlineVisualPayload::None | InlineVisualPayload::PositionalTab { .. }
            ) {
                inline_visuals.push((x_cursor, a.visual.clone()));
            }
            let txt = if a.ch == '\u{FFFC}' || a.ch == '\n' || a.ch == '\t' {
                String::new()
            } else {
                a.ch.to_string()
            };
            clusters.push(PositionedCluster {
                utf8_start: a.utf8_start,
                utf8_end: a.utf8_end,
                text: txt,
                font_family: a.font_family.clone(),
                size_hps: a.r_style.size_hps,
                color_hex: a.r_style.color_hex.clone(),
                bold: a.r_style.bold,
                italic: a.r_style.italic,
                strike: a.r_style.strike,
                dstrike: a.r_style.dstrike,
                underline_style: a.r_style.underline_style.clone(),
                underline_color_hex: a.r_style.underline_color_hex.clone(),
                highlight_hex: a.r_style.highlight_hex.clone(),
                shading_fill_hex: a.r_style.shading_fill_hex.clone(),
                tab_leader: tab_leader_info,
                rev_decoration: a.rev_decoration,
                x_twip: x_cursor,
                advance_twip: adv,
                baseline_shift_twip: a.baseline_shift,
                is_trailing_space: is_trailing,
            });
            x_cursor += adv;
        }

        if injected_hyphen {
            if let Some(last_cl) = clusters.last().cloned() {
                let hw = fonts.char_advance_styled_twip(
                    &last_cl.font_family,
                    last_cl.bold,
                    last_cl.italic,
                    '-',
                    last_cl.size_hps,
                );
                clusters.push(PositionedCluster {
                    utf8_start: last_cl.utf8_end,
                    utf8_end: last_cl.utf8_end,
                    text: "-".to_string(),
                    advance_twip: hw,
                    x_twip: x_cursor,
                    is_trailing_space: false,
                    ..last_cl
                });
            }
        }

        if has_rtl_char && !clusters.is_empty() && inline_visuals.is_empty() {
            let logical_inputs: Vec<(String, Twip)> = clusters
                .iter()
                .map(|c| (c.text.clone(), c.advance_twip))
                .collect();
            let vis_clusters = crate::bidi_layout::layout_bidi_visual_line(
                &logical_inputs,
                Some(p_style.bidi),
                Twip(align_shift),
                None,
                crate::bidi_layout::KashidaScale::None,
            );
            if vis_clusters.len() == clusters.len() {
                let orig = clusters.clone();
                let mut reordered = Vec::with_capacity(orig.len());
                for (v_pos, vc) in vis_clusters.into_iter().enumerate() {
                    let mut cl = orig[vc.logical_index].clone();
                    cl.x_twip = vc.visual_x_twip;
                    cl.advance_twip = vc.width_twip;
                    if let Some(ref vchars) = shaped_rtl_map {
                        if v_pos < vchars.len() && !cl.text.is_empty() {
                            cl.text = vchars[v_pos].to_string();
                        }
                    } else {
                        cl.text = vc.text;
                    }
                    reordered.push(cl);
                }
                clusters = reordered;
            }
        }

        let marker_override_x = if is_first_line {
            match (p_style.justification, &marker_metrics) {
                (Justification::Center | Justification::End, Some((_, mw, _))) => {
                    let text_start_x = line_x.0 + align_shift;
                    Some(Twip((text_start_x - *mw - 180).max(0)))
                }
                _ => None,
            }
        } else {
            None
        };
        let marker_base_off = if is_first_line && !inline_visuals.is_empty() {
            let def_ff = styles.font_for_char(&def_r, 'A');
            let (def_asc, _, def_sh) = fonts
                .vertical_metrics(&def_ff, def_r.bold)
                .scaled_vertical_twips(def_r.size_hps);
            if baseline_off.0 > def_sh.0 * 2 {
                def_asc
            } else {
                baseline_off
            }
        } else {
            baseline_off
        };
        let marker_cmd = if is_first_line {
            build_marker_cmd_at(marker_base_off, marker_override_x)
        } else {
            None
        };
        let mut inline_math_boxes = Vec::new();
        let mut inline_vector_scenes = Vec::new();
        let mut inline_charts = Vec::new();
        let mut prebuilt_cmds = prebuild_coalesced_line_commands(
            line_x,
            line_h,
            baseline_off,
            has_revision,
            &clusters,
            &inline_visuals,
            marker_cmd.as_ref(),
            fonts,
            &mut inline_math_boxes,
            &mut inline_vector_scenes,
            &mut inline_charts,
        );
        if is_first_line {
            if let Some((ref dc, ref init_txt, ref ff, b, it, ref col)) = drop_cap_solved {
                prebuilt_cmds.insert(
                    0,
                    DrawCmd::DrawGlyphCluster {
                        font_family: ff.clone(),
                        size_hps: dc.glyph_font_size_hps,
                        bold: b,
                        italic: it,
                        color_hex: col.clone(),
                        x: dc.glyph_x_twip,
                        baseline_y: dc.glyph_baseline_y_twip,
                        text: init_txt.clone(),
                    },
                );
            }
        }
        for ts in &p_style.tabs {
            if ts.kind == TabStopKind::Bar {
                prebuilt_cmds.push(DrawCmd::DrawLine {
                    x0: ts.pos,
                    y0: Twip::ZERO,
                    x1: ts.pos,
                    y1: line_h,
                    stroke_twip: Twip(12),
                    rgba_hex: def_r.color_hex.clone(),
                });
            }
        }
        let line_bk = slice
            .last()
            .map(|a| a.break_after)
            .unwrap_or(LineAfterBreak::None);
        lines.push(Arc::new(LaidOutLine {
            after_break: line_bk,
            utf8_start: slice.first().map(|a| a.utf8_start).unwrap_or(0),
            utf8_end: slice.last().map(|a| a.utf8_end).unwrap_or(0),
            x_twip: line_x,
            width_twip: Twip(max_w),
            height_twip: line_h,
            baseline_offset_twip: baseline_off,
            has_revision,
            referenced_footnotes,
            referenced_endnotes,
            referenced_comments,
            clusters,
            prebuilt_cmds,
            inline_math_boxes,
            inline_vector_scenes,
            inline_charts,
        }));

        start_idx = idx;
    }

    CachedParagraphLayout {
        lines,
        floating_anchors,
        field_dirty_mask: field_dirty,
        space_before: p_style.space_before,
        space_after: p_style.space_after,
        style_id: para.props.style_id.clone(),
        p_style,
    }
}
