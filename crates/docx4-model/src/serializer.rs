// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lossless WordprocessingML XML serializer and drawing/run extraction helpers.

use crate::parser::parse_run;
use crate::*;
use docx4_drawing::parse_drawing_scene;
use docx4_units::{Emu, Twip};
use docx4_xml::{XmlDocument, XmlElement, XmlNode};

pub fn serialize_document_xml(doc: &WordDocument) -> Vec<u8> {
    let mut root = XmlElement {
        qname: doc.root_qname.clone(),
        attrs: doc.root_attrs.clone(),
        children: Vec::new(),
    };
    for pre in &doc.pre_body_elements {
        root.children.push(XmlNode::Element(pre.clone()));
    }
    let mut body_el = XmlElement {
        qname: "w:body".to_string(),
        attrs: doc.body.attrs.clone(),
        children: Vec::new(),
    };
    for block in &doc.body.blocks {
        body_el
            .children
            .push(XmlNode::Element(serialize_block(block)));
    }
    if let Some(sect) = &doc.body.final_sect_pr {
        body_el
            .children
            .push(XmlNode::Element(serialize_sect_pr(sect)));
    }
    root.children.push(XmlNode::Element(body_el));
    for post in &doc.post_body_elements {
        root.children.push(XmlNode::Element(post.clone()));
    }

    let xml_doc = XmlDocument {
        declaration: doc.declaration.clone(),
        root_namespaces: doc.namespaces.clone(),
        root,
    };
    docx4_xml::serialize_xml_document(&xml_doc)
}

pub fn serialize_block(block: &Block) -> XmlElement {
    match block {
        Block::Paragraph(p) => serialize_paragraph(p),
        Block::Table(t) => serialize_table(t),
        Block::Sdt(s) => serialize_block_sdt(s),
        Block::Opaque(el) => el.clone(),
    }
}

fn serialize_block_sdt(s: &BlockSdt) -> XmlElement {
    let mut el = XmlElement {
        qname: "w:sdt".to_string(),
        attrs: s.attrs.clone(),
        children: Vec::new(),
    };
    let build_content = || {
        let mut content = XmlElement {
            qname: "w:sdtContent".to_string(),
            attrs: s.content_attrs.clone(),
            children: Vec::new(),
        };
        for b in &s.blocks {
            content.children.push(XmlNode::Element(serialize_block(b)));
        }
        content
    };
    if s.child_slots.is_empty() {
        if let Some(pr) = &s.sdt_pr {
            el.children.push(XmlNode::Element(pr.clone()));
        }
        if let Some(epr) = &s.sdt_end_pr {
            el.children.push(XmlNode::Element(epr.clone()));
        }
        el.children.push(XmlNode::Element(build_content()));
    } else {
        let mut emitted_pr = false;
        let mut emitted_end_pr = false;
        let mut emitted_content = false;
        for slot in &s.child_slots {
            match slot {
                SdtChildSlot::SdtPr => {
                    if let Some(pr) = &s.sdt_pr {
                        el.children.push(XmlNode::Element(pr.clone()));
                    }
                    emitted_pr = true;
                }
                SdtChildSlot::SdtEndPr => {
                    if let Some(epr) = &s.sdt_end_pr {
                        el.children.push(XmlNode::Element(epr.clone()));
                    }
                    emitted_end_pr = true;
                }
                SdtChildSlot::SdtContent => {
                    el.children.push(XmlNode::Element(build_content()));
                    emitted_content = true;
                }
                SdtChildSlot::Unknown(u) => {
                    el.children.push(XmlNode::Element(u.clone()));
                }
            }
        }
        if !emitted_pr {
            if let Some(pr) = &s.sdt_pr {
                el.children.insert(0, XmlNode::Element(pr.clone()));
            }
        }
        if !emitted_end_pr {
            if let Some(epr) = &s.sdt_end_pr {
                el.children.push(XmlNode::Element(epr.clone()));
            }
        }
        if !emitted_content && (!s.blocks.is_empty() || !s.content_attrs.is_empty()) {
            el.children.push(XmlNode::Element(build_content()));
        }
    }
    el
}

fn serialize_sect_pr(sect: &SectPr) -> XmlElement {
    let mut el = sect.raw.clone();
    if el.qname.is_empty() {
        el.qname = "w:sectPr".to_string();
    }
    // Synchronize header_footer_refs when mutated (e.g. via Docx::add_header / add_footer)
    let existing_refs: Vec<(bool, &str, &str)> = el
        .child_elements()
        .filter_map(|c| match c.qname.as_str() {
            "w:headerReference" => {
                let t = match c.attr("w:type") {
                    Some("first") => "first",
                    Some("even") => "even",
                    _ => "default",
                };
                Some((false, t, c.attr("r:id").unwrap_or("")))
            }
            "w:footerReference" => {
                let t = match c.attr("w:type") {
                    Some("first") => "first",
                    Some("even") => "even",
                    _ => "default",
                };
                Some((true, t, c.attr("r:id").unwrap_or("")))
            }
            _ => None,
        })
        .collect();
    let desired_refs: Vec<(bool, &str, &str)> = sect
        .header_footer_refs
        .iter()
        .map(|r| {
            let slot_s = match r.slot {
                HeaderFooterSlot::Default => "default",
                HeaderFooterSlot::First => "first",
                HeaderFooterSlot::Even => "even",
            };
            (r.is_footer, slot_s, r.rel_id.as_str())
        })
        .collect();
    if existing_refs != desired_refs {
        el.children.retain(|n| {
            !matches!(
                n,
                XmlNode::Element(c)
                    if c.qname == "w:headerReference" || c.qname == "w:footerReference"
            )
        });
        let mut ref_nodes = Vec::with_capacity(sect.header_footer_refs.len());
        let mut needs_title_pg = false;
        for r in &sect.header_footer_refs {
            let mut ref_el = XmlElement::new(if r.is_footer {
                "w:footerReference"
            } else {
                "w:headerReference"
            });
            let slot_s = match r.slot {
                HeaderFooterSlot::Default => "default",
                HeaderFooterSlot::First => {
                    needs_title_pg = true;
                    "first"
                }
                HeaderFooterSlot::Even => "even",
            };
            ref_el.set_attr("w:type", slot_s);
            ref_el.set_attr("r:id", &r.rel_id);
            ref_nodes.push(XmlNode::Element(ref_el));
        }
        ref_nodes.append(&mut el.children);
        el.children = ref_nodes;
        if needs_title_pg && el.find_child("w:titlePg").is_none() {
            el.children
                .push(XmlNode::Element(XmlElement::new("w:titlePg")));
        }
    }
    el
}

fn serialize_paragraph(p: &Paragraph) -> XmlElement {
    let mut el = XmlElement {
        qname: "w:p".to_string(),
        attrs: p.attrs.clone(),
        children: Vec::new(),
    };
    if let Some(ppr) = serialize_p_pr(&p.props) {
        el.children.push(XmlNode::Element(ppr));
    }
    for inline in &p.inlines {
        el.children.push(XmlNode::Element(serialize_inline(inline)));
    }
    el
}

pub fn serialize_p_pr(p: &ParagraphProps) -> Option<XmlElement> {
    let has_data = p.present
        || p.style_id.is_some()
        || p.keep_next.is_some()
        || p.keep_lines.is_some()
        || p.page_break_before.is_some()
        || p.widow_control.is_some()
        || p.num_id.is_some()
        || p.space_before.is_some()
        || p.space_after.is_some()
        || p.line_rule.is_some()
        || p.indent_left.is_some()
        || p.indent_right.is_some()
        || p.indent_first_line.is_some()
        || p.indent_hanging.is_some()
        || p.contextual_spacing.is_some()
        || p.justification.is_some()
        || p.word_wrap.is_some()
        || p.snap_to_grid.is_some()
        || p.borders.is_some()
        || p.shading_fill_hex.is_some()
        || !p.tabs.is_empty()
        || p.frame_pr.is_some()
        || p.suppress_line_numbers.is_some()
        || p.suppress_auto_hyphens.is_some()
        || p.bidi.is_some()
        || p.kinsoku.is_some()
        || p.overflow_punct.is_some()
        || p.top_line_punct.is_some()
        || p.auto_space_de.is_some()
        || p.auto_space_dn.is_some()
        || p.sect_pr.is_some()
        || !p.residual_children.is_empty();
    if !has_data {
        return None;
    }

    let mut el = XmlElement {
        qname: "w:pPr".to_string(),
        attrs: p.attrs.clone(),
        children: Vec::new(),
    };

    if let Some(sid) = &p.style_id {
        push_val_tag(&mut el, "w:pStyle", sid);
    }
    push_opt_on_off(&mut el, "w:keepNext", p.keep_next);
    push_opt_on_off(&mut el, "w:keepLines", p.keep_lines);
    push_opt_on_off(&mut el, "w:pageBreakBefore", p.page_break_before);
    push_opt_on_off(&mut el, "w:widowControl", p.widow_control);

    if p.num_id.is_some() || p.num_ilvl.is_some() {
        let mut num_pr = XmlElement::new("w:numPr");
        if let Some(ilvl) = p.num_ilvl {
            push_val_tag(&mut num_pr, "w:ilvl", &ilvl.to_string());
        }
        if let Some(nid) = p.num_id {
            push_val_tag(&mut num_pr, "w:numId", &nid.to_string());
        }
        el.children.push(XmlNode::Element(num_pr));
    }

    let mut deferred_tail: Vec<&XmlElement> = Vec::new();
    let mut residual_spacing: Option<&XmlElement> = None;
    let mut residual_ind: Option<&XmlElement> = None;
    let mut residual_frame_pr: Option<&XmlElement> = None;
    let mut residual_shd: Option<&XmlElement> = None;
    for res in &p.residual_children {
        if res.qname == "w:spacing" && residual_spacing.is_none() {
            residual_spacing = Some(res);
        } else if res.qname == "w:ind" && residual_ind.is_none() {
            residual_ind = Some(res);
        } else if res.qname == "w:framePr" && residual_frame_pr.is_none() {
            residual_frame_pr = Some(res);
        } else if res.qname == "w:shd" && residual_shd.is_none() {
            residual_shd = Some(res);
        } else if matches!(res.qname.as_str(), "w:rPr" | "w:pPrChange") {
            deferred_tail.push(res);
        } else {
            el.children.push(XmlNode::Element(res.clone()));
        }
    }

    if let Some(pb) = &p.borders {
        let mut p_bdr = XmlElement::new("w:pBdr");
        if let Some(e) = &pb.top {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:top", e)));
        }
        if let Some(e) = &pb.left {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:left", e)));
        }
        if let Some(e) = &pb.bottom {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:bottom", e)));
        }
        if let Some(e) = &pb.right {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:right", e)));
        }
        if let Some(e) = &pb.between {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:between", e)));
        }
        if let Some(e) = &pb.bar {
            p_bdr
                .children
                .push(XmlNode::Element(serialize_border_edge_el("w:bar", e)));
        }
        if !p_bdr.children.is_empty() {
            el.children.push(XmlNode::Element(p_bdr));
        }
    }
    if let Some(raw_shd) = residual_shd {
        let mut shd = raw_shd.clone();
        if let Some(shd_hex) = &p.shading_fill_hex {
            let cur_up = shd.attr("w:fill").map(|s| s.to_ascii_uppercase());
            if cur_up.as_deref() != Some(shd_hex.as_str()) {
                shd.set_attr("w:fill", shd_hex);
            }
        }
        el.children.push(XmlNode::Element(shd));
    } else if let Some(shd_hex) = &p.shading_fill_hex {
        let mut shd = XmlElement::new("w:shd");
        shd.set_attr("w:val", "clear");
        shd.set_attr("w:color", "auto");
        shd.set_attr("w:fill", shd_hex);
        el.children.push(XmlNode::Element(shd));
    }
    if !p.tabs.is_empty() {
        let mut tabs_el = XmlElement::new("w:tabs");
        for ts in &p.tabs {
            let mut t = XmlElement::new("w:tab");
            let kv = match ts.kind {
                TabStopKind::Clear => "clear",
                TabStopKind::Left => "left",
                TabStopKind::Center => "center",
                TabStopKind::Right => "right",
                TabStopKind::Decimal => "decimal",
                TabStopKind::Bar => "bar",
                TabStopKind::Num => "num",
            };
            t.set_attr("w:val", kv);
            if ts.leader != TabLeaderKind::None {
                let lv = match ts.leader {
                    TabLeaderKind::Dot => "dot",
                    TabLeaderKind::Hyphen => "hyphen",
                    TabLeaderKind::Underscore => "underscore",
                    TabLeaderKind::Heavy => "heavy",
                    TabLeaderKind::MiddleDot => "middleDot",
                    TabLeaderKind::None => "none",
                };
                t.set_attr("w:leader", lv);
            }
            t.set_attr("w:pos", ts.pos.0.to_string());
            tabs_el.children.push(XmlNode::Element(t));
        }
        el.children.push(XmlNode::Element(tabs_el));
    }
    push_opt_on_off(&mut el, "w:suppressAutoHyphens", p.suppress_auto_hyphens);
    push_opt_on_off(&mut el, "w:kinsoku", p.kinsoku);
    push_opt_on_off(&mut el, "w:wordWrap", p.word_wrap);
    push_opt_on_off(&mut el, "w:overflowPunct", p.overflow_punct);
    push_opt_on_off(&mut el, "w:topLinePunct", p.top_line_punct);
    push_opt_on_off(&mut el, "w:autoSpaceDE", p.auto_space_de);
    push_opt_on_off(&mut el, "w:autoSpaceDN", p.auto_space_dn);
    push_opt_on_off(&mut el, "w:bidi", p.bidi);
    if let Some(fp) = &p.frame_pr {
        let mut fel = XmlElement::new("w:framePr");
        if let Some(dc) = &fp.drop_cap {
            fel.set_attr("w:dropCap", dc);
        }
        if let Some(ln) = fp.lines {
            fel.set_attr("w:lines", ln.to_string());
        }
        if let Some(w) = fp.w {
            fel.set_attr("w:w", w.0.to_string());
        }
        if let Some(h) = fp.h {
            fel.set_attr("w:h", h.0.to_string());
        }
        if let Some(hs) = fp.h_space {
            fel.set_attr("w:hSpace", hs.0.to_string());
        }
        if let Some(vs) = fp.v_space {
            fel.set_attr("w:vSpace", vs.0.to_string());
        }
        if let Some(wr) = &fp.wrap {
            fel.set_attr("w:wrap", wr);
        }
        if let Some(x) = fp.x {
            fel.set_attr("w:x", x.0.to_string());
        }
        if let Some(y) = fp.y {
            fel.set_attr("w:y", y.0.to_string());
        }
        if let Some(xa) = &fp.x_align {
            fel.set_attr("w:xAlign", xa);
        }
        if let Some(ya) = &fp.y_align {
            fel.set_attr("w:yAlign", ya);
        }
        if let Some(rf) = residual_frame_pr {
            for (k, v) in &rf.attrs {
                fel.set_attr(k, v);
            }
        }
        el.children.push(XmlNode::Element(fel));
    } else if let Some(rf) = residual_frame_pr {
        el.children.push(XmlNode::Element(rf.clone()));
    }
    push_opt_on_off(&mut el, "w:snapToGrid", p.snap_to_grid);
    push_opt_on_off(&mut el, "w:suppressLineNumbers", p.suppress_line_numbers);

    if p.space_before.is_some()
        || p.space_after.is_some()
        || p.line_spacing_twip.is_some()
        || p.line_spacing_auto.is_some()
        || p.line_rule.is_some()
        || residual_spacing.is_some()
    {
        let mut sp = XmlElement::new("w:spacing");
        if let Some(b) = p.space_before {
            sp.set_attr("w:before", b.0.to_string());
        }
        if let Some(a) = p.space_after {
            sp.set_attr("w:after", a.0.to_string());
        }
        if let Some(la) = p.line_spacing_auto {
            sp.set_attr("w:line", la.0.to_string());
        } else if let Some(lt) = p.line_spacing_twip {
            sp.set_attr("w:line", lt.0.to_string());
        }
        if let Some(rule) = p.line_rule {
            let s = match rule {
                LineRule::Auto => "auto",
                LineRule::Exact => "exact",
                LineRule::AtLeast => "atLeast",
            };
            sp.set_attr("w:lineRule", s);
        }
        if let Some(rs) = residual_spacing {
            for (k, v) in &rs.attrs {
                sp.set_attr(k, v);
            }
        }
        el.children.push(XmlNode::Element(sp));
    }

    if p.indent_left.is_some()
        || p.indent_right.is_some()
        || p.indent_first_line.is_some()
        || p.indent_hanging.is_some()
        || residual_ind.is_some()
    {
        let mut ind = XmlElement::new("w:ind");
        if let Some(l) = p.indent_left {
            ind.set_attr("w:left", l.0.to_string());
        }
        if let Some(r) = p.indent_right {
            ind.set_attr("w:right", r.0.to_string());
        }
        if let Some(fl) = p.indent_first_line {
            ind.set_attr("w:firstLine", fl.0.to_string());
        }
        if let Some(h) = p.indent_hanging {
            ind.set_attr("w:hanging", h.0.to_string());
        }
        if let Some(ri) = residual_ind {
            for (k, v) in &ri.attrs {
                ind.set_attr(k, v);
            }
        }
        el.children.push(XmlNode::Element(ind));
    }

    push_opt_on_off(&mut el, "w:contextualSpacing", p.contextual_spacing);

    if let Some(jc) = p.justification {
        let s = match jc {
            Justification::Start => "left",
            Justification::Center => "center",
            Justification::End => "right",
            Justification::Both => "both",
            Justification::Distribute => "distribute",
        };
        push_val_tag(&mut el, "w:jc", s);
    }

    for tail in &deferred_tail {
        if tail.qname == "w:rPr" {
            el.children.push(XmlNode::Element((*tail).clone()));
        }
    }
    if let Some(sect) = &p.sect_pr {
        el.children.push(XmlNode::Element(sect.raw.clone()));
    }
    for tail in &deferred_tail {
        if tail.qname == "w:pPrChange" {
            el.children.push(XmlNode::Element((*tail).clone()));
        }
    }

    Some(el)
}

pub fn serialize_r_pr(r: &RunProps) -> Option<XmlElement> {
    let has_data = r.present
        || r.style_id.is_some()
        || r.fonts.is_some()
        || r.bold.is_some()
        || r.italic.is_some()
        || r.caps.is_some()
        || r.small_caps.is_some()
        || r.strike.is_some()
        || r.vanish.is_some()
        || r.color_hex.is_some()
        || r.theme_color.is_some()
        || r.size_hps.is_some()
        || r.size_cs_hps.is_some()
        || r.underline.is_some()
        || r.vert_align.is_some()
        || r.highlight.is_some()
        || r.shading_fill_hex.is_some()
        || r.char_spacing_twip.is_some()
        || r.char_scale_pct.is_some()
        || r.dstrike.is_some()
        || !r.residual_children.is_empty();
    if !has_data {
        return None;
    }

    let mut el = XmlElement {
        qname: "w:rPr".to_string(),
        attrs: r.attrs.clone(),
        children: Vec::new(),
    };

    if let Some(sid) = &r.style_id {
        push_val_tag(&mut el, "w:rStyle", sid);
    }
    if let Some(f) = &r.fonts {
        let mut rf = XmlElement::new("w:rFonts");
        if let Some(v) = &f.ascii {
            rf.set_attr("w:ascii", v);
        }
        if let Some(v) = &f.h_ansi {
            rf.set_attr("w:hAnsi", v);
        }
        if let Some(v) = &f.east_asia {
            rf.set_attr("w:eastAsia", v);
        }
        if let Some(v) = &f.cs {
            rf.set_attr("w:cs", v);
        }
        if let Some(v) = &f.ascii_theme {
            rf.set_attr("w:asciiTheme", v);
        }
        if let Some(v) = &f.h_ansi_theme {
            rf.set_attr("w:hAnsiTheme", v);
        }
        if let Some(v) = &f.east_asia_theme {
            rf.set_attr("w:eastAsiaTheme", v);
        }
        if let Some(v) = &f.cs_theme {
            rf.set_attr("w:cstheme", v);
        }
        if let Some(v) = &f.hint {
            rf.set_attr("w:hint", v);
        }
        el.children.push(XmlNode::Element(rf));
    }

    push_opt_on_off(&mut el, "w:b", r.bold);
    push_opt_on_off(&mut el, "w:i", r.italic);
    push_opt_on_off(&mut el, "w:caps", r.caps);
    push_opt_on_off(&mut el, "w:smallCaps", r.small_caps);
    push_opt_on_off(&mut el, "w:strike", r.strike);
    push_opt_on_off(&mut el, "w:dstrike", r.dstrike);
    push_opt_on_off(&mut el, "w:vanish", r.vanish);

    if r.color_hex.is_some() || r.theme_color.is_some() {
        let mut col = XmlElement::new("w:color");
        if let Some(c) = &r.color_hex {
            col.set_attr("w:val", c);
        }
        if let Some(tc) = &r.theme_color {
            col.set_attr("w:themeColor", tc);
        }
        if let Some(tt) = r.theme_tint {
            col.set_attr("w:themeTint", format!("{:02X}", tt));
        }
        if let Some(ts) = r.theme_shade {
            col.set_attr("w:themeShade", format!("{:02X}", ts));
        }
        el.children.push(XmlNode::Element(col));
    }
    if let Some(sz) = r.size_hps {
        push_val_tag(&mut el, "w:sz", &sz.0.to_string());
    }
    if let Some(sz_cs) = r.size_cs_hps {
        push_val_tag(&mut el, "w:szCs", &sz_cs.0.to_string());
    }
    if let Some(sp) = r.char_spacing_twip {
        push_val_tag(&mut el, "w:spacing", &sp.0.to_string());
    }
    if let Some(sc) = r.char_scale_pct {
        push_val_tag(&mut el, "w:w", &sc.to_string());
    }
    if let Some(hl) = &r.highlight {
        push_val_tag(&mut el, "w:highlight", hl);
    }
    if let Some(u) = &r.underline {
        let mut u_el = XmlElement::new("w:u");
        u_el.set_attr("w:val", &u.val);
        if let Some(c) = &u.color_hex {
            u_el.set_attr("w:color", c);
        }
        if let Some(tc) = &u.theme_color {
            u_el.set_attr("w:themeColor", tc);
        }
        if let Some(tt) = u.theme_tint {
            u_el.set_attr("w:themeTint", format!("{:02X}", tt));
        }
        if let Some(ts) = u.theme_shade {
            u_el.set_attr("w:themeShade", format!("{:02X}", ts));
        }
        el.children.push(XmlNode::Element(u_el));
    }
    let residual_r_shd = r.residual_children.iter().find(|c| c.qname == "w:shd");
    if let Some(raw_shd) = residual_r_shd {
        let mut shd = raw_shd.clone();
        if let Some(shd_hex) = &r.shading_fill_hex {
            let cur_up = shd.attr("w:fill").map(|s| s.to_ascii_uppercase());
            if cur_up.as_deref() != Some(shd_hex.as_str()) {
                shd.set_attr("w:fill", shd_hex);
            }
        }
        el.children.push(XmlNode::Element(shd));
    } else if let Some(shd_hex) = &r.shading_fill_hex {
        let mut shd = XmlElement::new("w:shd");
        shd.set_attr("w:val", "clear");
        shd.set_attr("w:color", "auto");
        shd.set_attr("w:fill", shd_hex);
        el.children.push(XmlNode::Element(shd));
    }
    if let Some(va) = r.vert_align {
        let vs = match va {
            VertAlignRun::Baseline => "baseline",
            VertAlignRun::Superscript => "superscript",
            VertAlignRun::Subscript => "subscript",
        };
        push_val_tag(&mut el, "w:vertAlign", vs);
    }
    let mut skipped_shd = false;
    for res in &r.residual_children {
        if res.qname == "w:shd" && !skipped_shd {
            skipped_shd = true;
            continue;
        }
        el.children.push(XmlNode::Element(res.clone()));
    }

    Some(el)
}

fn serialize_inline(node: &InlineNode) -> XmlElement {
    match node {
        InlineNode::Run(r) => serialize_run(r, false),
        InlineNode::Inserted {
            meta,
            runs,
            residual,
        } => serialize_revision("w:ins", meta, runs, residual, false),
        InlineNode::Deleted {
            meta,
            runs,
            residual,
        } => serialize_revision("w:del", meta, runs, residual, true),
        InlineNode::MovedFrom {
            meta,
            runs,
            residual,
        } => serialize_revision("w:moveFrom", meta, runs, residual, false),
        InlineNode::MovedTo {
            meta,
            runs,
            residual,
        } => serialize_revision("w:moveTo", meta, runs, residual, false),
        InlineNode::BookmarkStart {
            id,
            name,
            extra_attrs,
        } => {
            let mut el = XmlElement::new("w:bookmarkStart");
            el.set_attr("w:id", id);
            el.set_attr("w:name", name);
            for (k, v) in extra_attrs {
                el.set_attr(k, v);
            }
            el
        }
        InlineNode::BookmarkEnd { id, extra_attrs } => {
            let mut el = XmlElement::new("w:bookmarkEnd");
            el.set_attr("w:id", id);
            for (k, v) in extra_attrs {
                el.set_attr(k, v);
            }
            el
        }
        InlineNode::CommentRangeStart { id, extra_attrs } => {
            let mut el = XmlElement::new("w:commentRangeStart");
            el.set_attr("w:id", id);
            for (k, v) in extra_attrs {
                el.set_attr(k, v);
            }
            el
        }
        InlineNode::CommentRangeEnd { id, extra_attrs } => {
            let mut el = XmlElement::new("w:commentRangeEnd");
            el.set_attr("w:id", id);
            for (k, v) in extra_attrs {
                el.set_attr(k, v);
            }
            el
        }
        InlineNode::Hyperlink(hl) => {
            let mut el = XmlElement::new("w:hyperlink");
            if let Some(rid) = &hl.r_id {
                el.set_attr("r:id", rid);
            }
            if let Some(anc) = &hl.anchor {
                el.set_attr("w:anchor", anc);
            }
            if let Some(tt) = &hl.tooltip {
                el.set_attr("w:tooltip", tt);
            }
            if let Some(tf) = &hl.tgt_frame {
                el.set_attr("w:tgtFrame", tf);
            }
            if let Some(h) = hl.history {
                el.set_attr("w:history", if h { "1" } else { "0" });
            }
            for (k, v) in &hl.extra_attrs {
                el.set_attr(k, v);
            }
            for ch in &hl.children {
                el.children.push(XmlNode::Element(serialize_inline(ch)));
            }
            el
        }
        InlineNode::SimpleField(fld) => {
            let mut el = XmlElement::new("w:fldSimple");
            el.set_attr("w:instr", &fld.instr);
            if let Some(l) = fld.fld_lock {
                el.set_attr("w:fldLock", if l { "1" } else { "0" });
            }
            if let Some(d) = fld.dirty {
                el.set_attr("w:dirty", if d { "1" } else { "0" });
            }
            for (k, v) in &fld.extra_attrs {
                el.set_attr(k, v);
            }
            for ch in &fld.children {
                el.children.push(XmlNode::Element(serialize_inline(ch)));
            }
            el
        }
        InlineNode::Sdt(sdt) => {
            let mut el = XmlElement {
                qname: "w:sdt".to_string(),
                attrs: sdt.attrs.clone(),
                children: Vec::new(),
            };
            let build_content = || {
                let mut content = XmlElement {
                    qname: "w:sdtContent".to_string(),
                    attrs: sdt.content_attrs.clone(),
                    children: Vec::new(),
                };
                for ch in &sdt.children {
                    content
                        .children
                        .push(XmlNode::Element(serialize_inline(ch)));
                }
                content
            };
            if sdt.child_slots.is_empty() {
                if let Some(pr) = &sdt.sdt_pr {
                    el.children.push(XmlNode::Element(pr.clone()));
                }
                if let Some(epr) = &sdt.sdt_end_pr {
                    el.children.push(XmlNode::Element(epr.clone()));
                }
                el.children.push(XmlNode::Element(build_content()));
            } else {
                let mut emitted_pr = false;
                let mut emitted_end_pr = false;
                let mut emitted_content = false;
                for slot in &sdt.child_slots {
                    match slot {
                        SdtChildSlot::SdtPr => {
                            if let Some(pr) = &sdt.sdt_pr {
                                el.children.push(XmlNode::Element(pr.clone()));
                            }
                            emitted_pr = true;
                        }
                        SdtChildSlot::SdtEndPr => {
                            if let Some(epr) = &sdt.sdt_end_pr {
                                el.children.push(XmlNode::Element(epr.clone()));
                            }
                            emitted_end_pr = true;
                        }
                        SdtChildSlot::SdtContent => {
                            el.children.push(XmlNode::Element(build_content()));
                            emitted_content = true;
                        }
                        SdtChildSlot::Unknown(u) => {
                            el.children.push(XmlNode::Element(u.clone()));
                        }
                    }
                }
                if !emitted_pr {
                    if let Some(pr) = &sdt.sdt_pr {
                        el.children.insert(0, XmlNode::Element(pr.clone()));
                    }
                }
                if !emitted_end_pr {
                    if let Some(epr) = &sdt.sdt_end_pr {
                        el.children.push(XmlNode::Element(epr.clone()));
                    }
                }
                if !emitted_content && (!sdt.children.is_empty() || !sdt.content_attrs.is_empty()) {
                    el.children.push(XmlNode::Element(build_content()));
                }
            }
            el
        }
        InlineNode::SmartTag(st) => {
            let mut el = XmlElement::new("w:smartTag");
            if let Some(u) = &st.uri {
                el.set_attr("w:uri", u);
            }
            el.set_attr("w:element", &st.element);
            for (k, v) in &st.extra_attrs {
                el.set_attr(k, v);
            }
            if let Some(pr) = &st.smart_tag_pr {
                el.children.push(XmlNode::Element(pr.clone()));
            }
            for ch in &st.children {
                el.children.push(XmlNode::Element(serialize_inline(ch)));
            }
            el
        }
        InlineNode::Opaque(el) => el.clone(),
    }
}

fn serialize_revision(
    tag: &str,
    meta: &RevisionMeta,
    runs: &[Run],
    residual: &[XmlElement],
    use_del_text: bool,
) -> XmlElement {
    let mut el = XmlElement::new(tag);
    el.set_attr("w:id", &meta.id);
    el.set_attr("w:author", &meta.author);
    if let Some(d) = &meta.date {
        el.set_attr("w:date", d);
    }
    for (k, v) in &meta.extra_attrs {
        el.set_attr(k, v);
    }
    if meta.child_order.is_empty() {
        for r in runs {
            el.children
                .push(XmlNode::Element(serialize_run(r, use_del_text)));
        }
        for res in residual {
            el.children.push(XmlNode::Element(res.clone()));
        }
    } else {
        let mut r_idx = 0usize;
        let mut res_idx = 0usize;
        for &is_run in &meta.child_order {
            if is_run {
                if let Some(r) = runs.get(r_idx) {
                    el.children
                        .push(XmlNode::Element(serialize_run(r, use_del_text)));
                    r_idx += 1;
                }
            } else if let Some(res) = residual.get(res_idx) {
                el.children.push(XmlNode::Element(res.clone()));
                res_idx += 1;
            }
        }
        while let Some(r) = runs.get(r_idx) {
            el.children
                .push(XmlNode::Element(serialize_run(r, use_del_text)));
            r_idx += 1;
        }
        while let Some(res) = residual.get(res_idx) {
            el.children.push(XmlNode::Element(res.clone()));
            res_idx += 1;
        }
    }
    el
}

fn serialize_run(r: &Run, force_del_text: bool) -> XmlElement {
    let mut el = XmlElement {
        qname: "w:r".to_string(),
        attrs: r.attrs.clone(),
        children: Vec::new(),
    };
    if let Some(rpr) = serialize_r_pr(&r.props) {
        el.children.push(XmlNode::Element(rpr));
    }
    for item in &r.items {
        match item {
            RunItem::Text(t) | RunItem::DeletedText(t) => {
                let tag = if force_del_text { "w:delText" } else { "w:t" };
                let mut tel = XmlElement::new(tag);
                tel.children.push(XmlNode::Text(t.clone()));
                el.children.push(XmlNode::Element(tel));
            }
            RunItem::Tab => el.children.push(XmlNode::Element(XmlElement::new("w:tab"))),
            RunItem::Break(kind) => {
                let mut br = XmlElement::new("w:br");
                if let Some(k) = kind {
                    br.set_attr("w:type", k);
                }
                el.children.push(XmlNode::Element(br));
            }
            RunItem::FootnoteReference { id, extra_attrs } => {
                let mut fref = XmlElement::new("w:footnoteReference");
                for (k, v) in extra_attrs {
                    fref.set_attr(k, v);
                }
                fref.set_attr("w:id", id.to_string());
                el.children.push(XmlNode::Element(fref));
            }
            RunItem::EndnoteReference { id, extra_attrs } => {
                let mut eref = XmlElement::new("w:endnoteReference");
                for (k, v) in extra_attrs {
                    eref.set_attr(k, v);
                }
                eref.set_attr("w:id", id.to_string());
                el.children.push(XmlNode::Element(eref));
            }
            RunItem::CommentReference { id, extra_attrs } => {
                let mut cref = XmlElement::new("w:commentReference");
                for (k, v) in extra_attrs {
                    cref.set_attr(k, v);
                }
                cref.set_attr("w:id", id);
                el.children.push(XmlNode::Element(cref));
            }
            RunItem::Opaque(o) => el.children.push(XmlNode::Element(o.clone())),
        }
    }
    el
}

fn serialize_table_cell(cell: &TableCell) -> XmlElement {
    let mut tc = XmlElement {
        qname: "w:tc".to_string(),
        attrs: cell.attrs.clone(),
        children: Vec::new(),
    };
    if let Some(tc_pr) = &cell.tc_pr {
        tc.children.push(XmlNode::Element(tc_pr.clone()));
    }
    for b in &cell.blocks {
        tc.children.push(XmlNode::Element(serialize_block(b)));
    }
    tc
}

fn serialize_table_row(row: &TableRow) -> XmlElement {
    let mut tr = XmlElement {
        qname: "w:tr".to_string(),
        attrs: row.attrs.clone(),
        children: Vec::new(),
    };
    if row.child_slots.is_empty() {
        if let Some(tr_pr) = &row.tr_pr {
            tr.children.push(XmlNode::Element(tr_pr.clone()));
        }
        for cell in &row.cells {
            tr.children
                .push(XmlNode::Element(serialize_table_cell(cell)));
        }
    } else {
        let mut emitted_tr_pr = false;
        let mut emitted_cells = vec![false; row.cells.len()];
        for slot in &row.child_slots {
            match slot {
                TableRowChildSlot::TrPr => {
                    if let Some(tr_pr) = &row.tr_pr {
                        tr.children.push(XmlNode::Element(tr_pr.clone()));
                    }
                    emitted_tr_pr = true;
                }
                TableRowChildSlot::Cell(idx) => {
                    if let Some(cell) = row.cells.get(*idx) {
                        tr.children
                            .push(XmlNode::Element(serialize_table_cell(cell)));
                        emitted_cells[*idx] = true;
                    }
                }
                TableRowChildSlot::Unknown(u) => {
                    tr.children.push(XmlNode::Element(u.clone()));
                }
            }
        }
        if !emitted_tr_pr {
            if let Some(tr_pr) = &row.tr_pr {
                tr.children.insert(0, XmlNode::Element(tr_pr.clone()));
            }
        }
        for (idx, cell) in row.cells.iter().enumerate() {
            if !emitted_cells[idx] {
                tr.children
                    .push(XmlNode::Element(serialize_table_cell(cell)));
            }
        }
    }
    tr
}

fn serialize_table(t: &Table) -> XmlElement {
    let mut el = XmlElement::new("w:tbl");
    let build_grid = || -> Option<XmlElement> {
        if let Some(raw_grid) = &t.tbl_grid_raw {
            Some(raw_grid.clone())
        } else if !t.tbl_grid.is_empty() {
            let mut grid = XmlElement::new("w:tblGrid");
            for w in &t.tbl_grid {
                let mut col = XmlElement::new("w:gridCol");
                col.set_attr("w:w", w.0.to_string());
                grid.children.push(XmlNode::Element(col));
            }
            Some(grid)
        } else {
            None
        }
    };
    if t.child_slots.is_empty() {
        if let Some(pr) = &t.tbl_pr {
            el.children.push(XmlNode::Element(pr.clone()));
        }
        if let Some(grid) = build_grid() {
            el.children.push(XmlNode::Element(grid));
        }
        for row in &t.rows {
            el.children.push(XmlNode::Element(serialize_table_row(row)));
        }
        for extra in &t.extra_children {
            el.children.push(XmlNode::Element(extra.clone()));
        }
    } else {
        let mut emitted_pr = false;
        let mut emitted_grid = false;
        let mut emitted_rows = vec![false; t.rows.len()];
        let mut emitted_extras = vec![false; t.extra_children.len()];
        for slot in &t.child_slots {
            match slot {
                TableChildSlot::TblPr => {
                    if let Some(pr) = &t.tbl_pr {
                        el.children.push(XmlNode::Element(pr.clone()));
                    }
                    emitted_pr = true;
                }
                TableChildSlot::TblGrid => {
                    if let Some(grid) = build_grid() {
                        el.children.push(XmlNode::Element(grid));
                    }
                    emitted_grid = true;
                }
                TableChildSlot::Row(idx) => {
                    if let Some(row) = t.rows.get(*idx) {
                        el.children.push(XmlNode::Element(serialize_table_row(row)));
                        emitted_rows[*idx] = true;
                    }
                }
                TableChildSlot::Extra(idx) => {
                    if let Some(extra) = t.extra_children.get(*idx) {
                        el.children.push(XmlNode::Element(extra.clone()));
                        emitted_extras[*idx] = true;
                    }
                }
            }
        }
        if !emitted_pr {
            if let Some(pr) = &t.tbl_pr {
                el.children.insert(0, XmlNode::Element(pr.clone()));
            }
        }
        if !emitted_grid {
            if let Some(grid) = build_grid() {
                let insert_at = usize::from(t.tbl_pr.is_some());
                el.children
                    .insert(insert_at.min(el.children.len()), XmlNode::Element(grid));
            }
        }
        for (idx, row) in t.rows.iter().enumerate() {
            if !emitted_rows[idx] {
                el.children.push(XmlNode::Element(serialize_table_row(row)));
            }
        }
        for (idx, extra) in t.extra_children.iter().enumerate() {
            if !emitted_extras[idx] {
                el.children.push(XmlNode::Element(extra.clone()));
            }
        }
    }
    el
}

fn push_val_tag(parent: &mut XmlElement, tag: &str, val: &str) {
    let mut el = XmlElement::new(tag);
    el.set_attr("w:val", val);
    parent.children.push(XmlNode::Element(el));
}

fn push_opt_on_off(parent: &mut XmlElement, tag: &str, val: Option<bool>) {
    if let Some(b) = val {
        let mut el = XmlElement::new(tag);
        if !b {
            el.set_attr("w:val", "0");
        }
        parent.children.push(XmlNode::Element(el));
    }
}

/// Extracts normalized fixed-point `DrawingSpec` from `<w:drawing>` or active `<mc:AlternateContent>` choice.
pub fn extract_drawing_spec(el: &XmlElement) -> Option<DrawingSpec> {
    if el.qname == "mc:AlternateContent" {
        for c in el.child_elements() {
            if c.local_name() == "Choice" {
                for sub in c.child_elements() {
                    if let Some(d) = extract_drawing_spec(sub) {
                        return Some(d);
                    }
                }
            }
        }
        for c in el.child_elements() {
            if c.local_name() == "Fallback" {
                for sub in c.child_elements() {
                    if let Some(d) = extract_drawing_spec(sub) {
                        return Some(d);
                    }
                }
            }
        }
        return None;
    }
    if el.qname != "w:drawing" {
        return None;
    }
    let container = el
        .child_elements()
        .find(|c| c.local_name() == "inline" || c.local_name() == "anchor")?;
    let is_anchor = container.local_name() == "anchor";
    let behind_doc = container
        .attr("behindDoc")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);

    let parse_dist = |attr_name: &str| -> Twip {
        container
            .attr(attr_name)
            .and_then(|v| v.parse::<i64>().ok())
            .map(|emu| Emu(emu).round_to_twip())
            .unwrap_or(Twip::ZERO)
    };
    let dist_top = parse_dist("distT");
    let dist_bottom = parse_dist("distB");
    let dist_left = parse_dist("distL");
    let dist_right = parse_dist("distR");

    let mut width_twip = Twip(1440);
    let mut height_twip = Twip(1440);
    let mut wrap_mode = if is_anchor {
        DrawingWrapMode::WrapSquare
    } else {
        DrawingWrapMode::Inline
    };
    let mut h_align = DrawingHAlign::Offset(Twip::ZERO);
    let mut h_rel_page = false;
    let mut v_offset_twip = Twip::ZERO;
    let mut v_rel_page = false;

    for c in container.child_elements() {
        match c.local_name() {
            "extent" => {
                if let Some(cx) = c.attr("cx").and_then(|v| v.parse::<i64>().ok()) {
                    width_twip = Emu(cx).truncate_to_twip().max(Twip(20));
                }
                if let Some(cy) = c.attr("cy").and_then(|v| v.parse::<i64>().ok()) {
                    height_twip = Emu(cy).truncate_to_twip().max(Twip(20));
                }
            }
            "wrapNone" => wrap_mode = DrawingWrapMode::WrapNone,
            "wrapSquare" => wrap_mode = DrawingWrapMode::WrapSquare,
            "wrapTight" | "wrapThrough" => wrap_mode = DrawingWrapMode::WrapTight,
            "wrapTopAndBottom" => wrap_mode = DrawingWrapMode::WrapTopAndBottom,
            "positionH" => {
                h_rel_page = c.attr("relativeFrom") == Some("page");
                for pc in c.child_elements() {
                    if pc.local_name() == "posOffset" {
                        if let Ok(emu) = pc.text_concat().trim().parse::<i64>() {
                            h_align = DrawingHAlign::Offset(Emu(emu).round_to_twip());
                        }
                    } else if pc.local_name() == "align" {
                        h_align = match pc.text_concat().trim() {
                            "center" => DrawingHAlign::Center,
                            "right" | "outside" => DrawingHAlign::Right,
                            "left" | "inside" => DrawingHAlign::Left,
                            _ => DrawingHAlign::Offset(Twip::ZERO),
                        };
                    }
                }
            }
            "positionV" => {
                v_rel_page = c.attr("relativeFrom") == Some("page");
                for pc in c.child_elements() {
                    if pc.local_name() == "posOffset" {
                        if let Ok(emu) = pc.text_concat().trim().parse::<i64>() {
                            v_offset_twip = Emu(emu).round_to_twip();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut embed_rel_id = None;
    let mut chart_rel_id = None;
    let mut diagram_data_rel_id = None;
    let mut diagram_layout_rel_id = None;
    let mut shape_fill_hex = None;
    let mut shape_stroke_hex = None;
    let mut caption_parts = Vec::new();
    let mut stack = vec![container];
    while let Some(node) = stack.pop() {
        match node.local_name() {
            "blip" => {
                if let Some(rid) = node.attr("r:embed").or_else(|| node.attr("embed")) {
                    embed_rel_id = Some(rid.to_string());
                }
            }
            "chart" => {
                if let Some(rid) = node.attr("r:id").or_else(|| node.attr("id")) {
                    if !rid.is_empty() {
                        chart_rel_id = Some(rid.to_string());
                    }
                }
            }
            "relIds" => {
                if let Some(dm) = node.attr("r:dm").or_else(|| node.attr("dm")) {
                    if !dm.is_empty() {
                        diagram_data_rel_id = Some(dm.to_string());
                    }
                }
                if let Some(lo) = node.attr("r:lo").or_else(|| node.attr("lo")) {
                    if !lo.is_empty() {
                        diagram_layout_rel_id = Some(lo.to_string());
                    }
                }
            }
            "solidFill" if shape_fill_hex.is_none() => {
                for sc in node.child_elements() {
                    if sc.local_name() == "srgbClr" {
                        if let Some(val) = sc.attr("val") {
                            shape_fill_hex = Some(val.to_string());
                        }
                    }
                }
            }
            "ln" => {
                for lc in node.child_elements() {
                    if lc.local_name() == "solidFill" {
                        for sc in lc.child_elements() {
                            if sc.local_name() == "srgbClr" {
                                if let Some(val) = sc.attr("val") {
                                    shape_stroke_hex = Some(val.to_string());
                                }
                            }
                        }
                    }
                }
            }
            "t" if node.qname == "w:t" => {
                let txt = node.text_concat();
                if !txt.is_empty() {
                    caption_parts.push(txt);
                }
            }
            _ => {}
        }
        let ch: Vec<&XmlElement> = node.child_elements().collect();
        for sub in ch.into_iter().rev() {
            stack.push(sub);
        }
    }

    let vector_scene =
        if embed_rel_id.is_none() && chart_rel_id.is_none() && diagram_data_rel_id.is_none() {
            parse_drawing_scene(el)
        } else {
            None
        };
    let has_rich_textbox = vector_scene
        .as_ref()
        .map(|vs| (vs.summary_flags & BlockSummaryMask::HAS_TEXTBOX) != 0)
        .unwrap_or(false);
    let caption_text = if caption_parts.is_empty() || has_rich_textbox {
        None
    } else {
        Some(caption_parts.join(""))
    };

    Some(DrawingSpec {
        is_anchor,
        wrap_mode,
        behind_doc,
        width_twip,
        height_twip,
        h_align,
        h_rel_page,
        v_offset_twip,
        v_rel_page,
        dist_top,
        dist_bottom,
        dist_left,
        dist_right,
        embed_rel_id,
        chart_rel_id,
        diagram_data_rel_id,
        diagram_layout_rel_id,
        shape_fill_hex,
        shape_stroke_hex,
        caption_text,
        vector_scene,
    })
}

/// Parses child `<w:r>` runs inside `<w:hyperlink>` or `<w:fldSimple>` Opaque inline elements on demand.
pub fn extract_child_runs_from_element(el: &XmlElement) -> Vec<Run> {
    el.child_elements()
        .filter(|c| c.qname == "w:r")
        .map(|c| parse_run(c, false))
        .collect()
}
