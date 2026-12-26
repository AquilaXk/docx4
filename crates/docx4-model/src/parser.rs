// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lossless WordprocessingML XML parser (`w:document`, `w:body`, `w:p`, `w:r`, `w:tbl`, `w:sectPr`).

use crate::*;
use docx4_units::{HalfPt, Line240, ToggleBitset16, Twip};
use docx4_xml::{XmlElement, XmlError, XmlLimits};

pub fn parse_document_xml(bytes: &[u8], limits: &XmlLimits) -> Result<WordDocument, XmlError> {
    let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
    let mut pre_body = Vec::new();
    let mut post_body = Vec::new();
    let mut parsed_body: Option<Body> = None;

    for child in xml.root.child_elements() {
        if child.qname == "w:body" && parsed_body.is_none() {
            parsed_body = Some(parse_body(child));
        } else if parsed_body.is_none() {
            pre_body.push(child.clone());
        } else {
            post_body.push(child.clone());
        }
    }

    Ok(WordDocument {
        declaration: xml.declaration,
        root_qname: xml.root.qname,
        root_attrs: xml.root.attrs,
        namespaces: xml.root_namespaces,
        pre_body_elements: pre_body,
        body: parsed_body.unwrap_or_default(),
        post_body_elements: post_body,
    })
}

fn parse_body(body_el: &XmlElement) -> Body {
    let mut blocks = Vec::new();
    let mut final_sect_pr = None;
    let elem_children: Vec<&XmlElement> = body_el.child_elements().collect();
    for (idx, el) in elem_children.iter().enumerate() {
        if el.qname == "w:sectPr" && idx + 1 == elem_children.len() {
            final_sect_pr = Some(parse_sect_pr(el));
        } else {
            blocks.push(parse_block(el));
        }
    }
    Body {
        attrs: body_el.attrs.clone(),
        blocks,
        final_sect_pr,
    }
}

const MAX_CONTAINER_DEPTH: u8 = 32;

pub fn parse_block(el: &XmlElement) -> Block {
    parse_block_depth(el, 0)
}

fn parse_block_depth(el: &XmlElement, depth: u8) -> Block {
    match el.qname.as_str() {
        "w:p" => Block::Paragraph(parse_paragraph_depth(el, depth)),
        "w:tbl" => Block::Table(parse_table_depth(el, depth)),
        "w:sdt" if depth < MAX_CONTAINER_DEPTH => Block::Sdt(parse_block_sdt(el, depth + 1)),
        _ => Block::Opaque(el.clone()),
    }
}

fn parse_block_sdt(el: &XmlElement, depth: u8) -> BlockSdt {
    let mut sdt_pr = None;
    let mut sdt_end_pr = None;
    let mut content_attrs = Vec::new();
    let mut blocks = Vec::new();
    let mut child_slots = Vec::new();
    let mut seen_content = false;
    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:sdtPr" if sdt_pr.is_none() => {
                sdt_pr = Some(c.clone());
                child_slots.push(SdtChildSlot::SdtPr);
            }
            "w:sdtEndPr" if sdt_end_pr.is_none() => {
                sdt_end_pr = Some(c.clone());
                child_slots.push(SdtChildSlot::SdtEndPr);
            }
            "w:sdtContent" if !seen_content => {
                seen_content = true;
                content_attrs = c.attrs.clone();
                for bc in c.child_elements() {
                    blocks.push(parse_block_depth(bc, depth));
                }
                child_slots.push(SdtChildSlot::SdtContent);
            }
            _ => {
                child_slots.push(SdtChildSlot::Unknown(c.clone()));
            }
        }
    }
    let mut sdt = BlockSdt {
        attrs: el.attrs.clone(),
        sdt_pr,
        sdt_end_pr,
        content_attrs,
        blocks,
        child_slots,
        summary_mask: BlockSummaryMask::new(),
        content_hash: 0,
    };
    sdt.recompute_summary_mask();
    sdt
}

fn parse_paragraph_depth(el: &XmlElement, depth: u8) -> Paragraph {
    let mut props = ParagraphProps::default();
    let mut inlines = Vec::new();

    for child in el.child_elements() {
        if child.qname == "w:pPr" {
            props = parse_p_pr(child);
        } else {
            inlines.push(parse_inline_depth(child, depth));
        }
    }

    let mut p = Paragraph {
        attrs: el.attrs.clone(),
        props,
        inlines,
        summary_mask: BlockSummaryMask::new(),
        content_hash: 0,
    };
    p.recompute_summary_mask();
    p
}

pub fn parse_p_pr(el: &XmlElement) -> ParagraphProps {
    let mut p = ParagraphProps {
        present: true,
        attrs: el.attrs.clone(),
        ..ParagraphProps::default()
    };

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:pStyle" => p.style_id = c.attr("w:val").map(str::to_string),
            "w:keepNext" => p.keep_next = Some(parse_on_off(c)),
            "w:keepLines" => p.keep_lines = Some(parse_on_off(c)),
            "w:pageBreakBefore" => p.page_break_before = Some(parse_on_off(c)),
            "w:widowControl" => p.widow_control = Some(parse_on_off(c)),
            "w:wordWrap" => p.word_wrap = Some(parse_on_off(c)),
            "w:snapToGrid" => p.snap_to_grid = Some(parse_on_off(c)),
            "w:contextualSpacing" => p.contextual_spacing = Some(parse_on_off(c)),
            "w:outlineLvl" => {
                p.outline_lvl = c.attr("w:val").and_then(|v| v.parse::<u8>().ok());
                p.residual_children.push(c.clone());
            }
            "w:numPr" => {
                for nc in c.child_elements() {
                    if nc.qname == "w:ilvl" {
                        p.num_ilvl = nc.attr("w:val").and_then(|v| v.parse::<u8>().ok());
                    } else if nc.qname == "w:numId" {
                        p.num_id = nc.attr("w:val").and_then(|v| v.parse::<i32>().ok());
                    }
                }
            }
            "w:spacing" => {
                p.space_before = c
                    .attr("w:before")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                p.space_after = c
                    .attr("w:after")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                let rule = match c.attr("w:lineRule") {
                    Some("exact") => LineRule::Exact,
                    Some("atLeast") => LineRule::AtLeast,
                    _ => LineRule::Auto,
                };
                if c.attr("w:lineRule").is_some() || c.attr("w:line").is_some() {
                    p.line_rule = Some(rule);
                }
                if let Some(line_val) = c.attr("w:line").and_then(|v| v.parse::<i32>().ok()) {
                    match rule {
                        LineRule::Auto => p.line_spacing_auto = Some(Line240(line_val)),
                        LineRule::Exact | LineRule::AtLeast => {
                            p.line_spacing_twip = Some(Twip(line_val))
                        }
                    }
                }
                let extra_spacing_attrs: Vec<(String, String)> = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| {
                        !matches!(k.as_str(), "w:before" | "w:after" | "w:line" | "w:lineRule")
                    })
                    .cloned()
                    .collect();
                if !extra_spacing_attrs.is_empty() || c.attrs.is_empty() {
                    p.residual_children.push(XmlElement {
                        qname: "w:spacing".to_string(),
                        attrs: extra_spacing_attrs,
                        children: Vec::new(),
                    });
                }
            }
            "w:ind" => {
                p.indent_left = c
                    .attr("w:left")
                    .or_else(|| c.attr("w:start"))
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                p.indent_right = c
                    .attr("w:right")
                    .or_else(|| c.attr("w:end"))
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                p.indent_first_line = c
                    .attr("w:firstLine")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                p.indent_hanging = c
                    .attr("w:hanging")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
                let extra_ind_attrs: Vec<(String, String)> = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| {
                        !matches!(
                            k.as_str(),
                            "w:left"
                                | "w:start"
                                | "w:right"
                                | "w:end"
                                | "w:firstLine"
                                | "w:hanging"
                        )
                    })
                    .cloned()
                    .collect();
                if !extra_ind_attrs.is_empty() || c.attrs.is_empty() {
                    p.residual_children.push(XmlElement {
                        qname: "w:ind".to_string(),
                        attrs: extra_ind_attrs,
                        children: Vec::new(),
                    });
                }
            }
            "w:jc" => {
                p.justification = match c.attr("w:val") {
                    Some("center") => Some(Justification::Center),
                    Some("right") | Some("end") => Some(Justification::End),
                    Some("both") => Some(Justification::Both),
                    Some("distribute") | Some("thaiDistribute") => Some(Justification::Distribute),
                    Some("left") | Some("start") => Some(Justification::Start),
                    _ => None,
                };
            }
            "w:pBdr" => {
                let mut pb = ParagraphBorders::default();
                for bc in c.child_elements() {
                    let edge = parse_border_edge_el(bc);
                    match bc.local_name() {
                        "top" => pb.top = Some(edge),
                        "bottom" => pb.bottom = Some(edge),
                        "left" | "start" => pb.left = Some(edge),
                        "right" | "end" => pb.right = Some(edge),
                        "between" => pb.between = Some(edge),
                        "bar" => pb.bar = Some(edge),
                        _ => {}
                    }
                }
                p.borders = Some(pb);
            }
            "w:shd" => {
                let mut exact_simple = true;
                if let Some(fill) = c.attr("w:fill") {
                    if fill != "auto" && fill.len() == 6 {
                        p.shading_fill_hex = Some(fill.to_ascii_uppercase());
                        if c.attr("w:val") != Some("clear")
                            || c.attr("w:color") != Some("auto")
                            || c.attrs.len() != 3
                            || fill != fill.to_ascii_uppercase()
                        {
                            exact_simple = false;
                        }
                    } else {
                        exact_simple = false;
                    }
                } else {
                    exact_simple = false;
                }
                if !exact_simple {
                    p.residual_children.push(c.clone());
                }
            }
            "w:tabs" => {
                for tc in c.child_elements() {
                    if tc.qname == "w:tab" {
                        if let Some(pos) = tc.attr("w:pos").and_then(|v| v.parse::<i32>().ok()) {
                            let kind = match tc.attr("w:val").unwrap_or("left") {
                                "clear" => TabStopKind::Clear,
                                "center" => TabStopKind::Center,
                                "right" | "end" => TabStopKind::Right,
                                "decimal" => TabStopKind::Decimal,
                                "bar" => TabStopKind::Bar,
                                "num" => TabStopKind::Num,
                                _ => TabStopKind::Left,
                            };
                            let leader = match tc.attr("w:leader").unwrap_or("none") {
                                "dot" => TabLeaderKind::Dot,
                                "hyphen" => TabLeaderKind::Hyphen,
                                "underscore" => TabLeaderKind::Underscore,
                                "heavy" => TabLeaderKind::Heavy,
                                "middleDot" => TabLeaderKind::MiddleDot,
                                _ => TabLeaderKind::None,
                            };
                            p.tabs.push(TabStopSpec {
                                pos: Twip(pos),
                                kind,
                                leader,
                            });
                        }
                    }
                }
            }
            "w:framePr" => {
                p.frame_pr = Some(FrameProps {
                    drop_cap: c.attr("w:dropCap").map(str::to_string),
                    lines: c.attr("w:lines").and_then(|v| v.parse::<u8>().ok()),
                    w: c.attr("w:w").and_then(|v| v.parse::<i32>().ok()).map(Twip),
                    h: c.attr("w:h").and_then(|v| v.parse::<i32>().ok()).map(Twip),
                    h_space: c
                        .attr("w:hSpace")
                        .and_then(|v| v.parse::<i32>().ok())
                        .map(Twip),
                    v_space: c
                        .attr("w:vSpace")
                        .and_then(|v| v.parse::<i32>().ok())
                        .map(Twip),
                    wrap: c.attr("w:wrap").map(str::to_string),
                    x: c.attr("w:x").and_then(|v| v.parse::<i32>().ok()).map(Twip),
                    y: c.attr("w:y").and_then(|v| v.parse::<i32>().ok()).map(Twip),
                    x_align: c.attr("w:xAlign").map(str::to_string),
                    y_align: c.attr("w:yAlign").map(str::to_string),
                });
                let extra_frame_attrs: Vec<(String, String)> = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| {
                        !matches!(
                            k.as_str(),
                            "w:dropCap"
                                | "w:lines"
                                | "w:w"
                                | "w:h"
                                | "w:hSpace"
                                | "w:vSpace"
                                | "w:wrap"
                                | "w:x"
                                | "w:y"
                                | "w:xAlign"
                                | "w:yAlign"
                        )
                    })
                    .cloned()
                    .collect();
                if !extra_frame_attrs.is_empty() {
                    p.residual_children.push(XmlElement {
                        qname: "w:framePr".to_string(),
                        attrs: extra_frame_attrs,
                        children: Vec::new(),
                    });
                }
            }
            "w:suppressLineNumbers" => p.suppress_line_numbers = Some(parse_on_off(c)),
            "w:suppressAutoHyphens" => p.suppress_auto_hyphens = Some(parse_on_off(c)),
            "w:bidi" => p.bidi = Some(parse_on_off(c)),
            "w:kinsoku" => p.kinsoku = Some(parse_on_off(c)),
            "w:overflowPunct" => p.overflow_punct = Some(parse_on_off(c)),
            "w:topLinePunct" => p.top_line_punct = Some(parse_on_off(c)),
            "w:autoSpaceDE" => p.auto_space_de = Some(parse_on_off(c)),
            "w:autoSpaceDN" => p.auto_space_dn = Some(parse_on_off(c)),
            "w:sectPr" => p.sect_pr = Some(parse_sect_pr(c)),
            _ => p.residual_children.push(c.clone()),
        }
    }
    p
}

pub fn parse_r_pr(el: &XmlElement) -> RunProps {
    let mut r = RunProps {
        present: true,
        attrs: el.attrs.clone(),
        ..RunProps::default()
    };

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:rStyle" => r.style_id = c.attr("w:val").map(str::to_string),
            "w:rFonts" => {
                r.fonts = Some(FontSlots {
                    ascii: c.attr("w:ascii").map(str::to_string),
                    h_ansi: c.attr("w:hAnsi").map(str::to_string),
                    east_asia: c.attr("w:eastAsia").map(str::to_string),
                    cs: c.attr("w:cs").map(str::to_string),
                    ascii_theme: c.attr("w:asciiTheme").map(str::to_string),
                    h_ansi_theme: c.attr("w:hAnsiTheme").map(str::to_string),
                    east_asia_theme: c.attr("w:eastAsiaTheme").map(str::to_string),
                    cs_theme: c.attr("w:cstheme").map(str::to_string),
                    hint: c.attr("w:hint").map(str::to_string),
                });
            }
            "w:b" => {
                let v = parse_on_off(c);
                r.bold = Some(v);
                r.toggles.set(ToggleBitset16::BOLD, Some(v));
            }
            "w:bCs" => {
                let v = parse_on_off(c);
                r.toggles.set(ToggleBitset16::BOLD_CS, Some(v));
                r.residual_children.push(c.clone());
            }
            "w:i" => {
                let v = parse_on_off(c);
                r.italic = Some(v);
                r.toggles.set(ToggleBitset16::ITALIC, Some(v));
            }
            "w:iCs" => {
                let v = parse_on_off(c);
                r.toggles.set(ToggleBitset16::ITALIC_CS, Some(v));
                r.residual_children.push(c.clone());
            }
            "w:caps" => {
                let v = parse_on_off(c);
                r.caps = Some(v);
                r.toggles.set(ToggleBitset16::CAPS, Some(v));
            }
            "w:smallCaps" => {
                let v = parse_on_off(c);
                r.small_caps = Some(v);
                r.toggles.set(ToggleBitset16::SMALL_CAPS, Some(v));
            }
            "w:strike" => {
                let v = parse_on_off(c);
                r.strike = Some(v);
                r.toggles.set(ToggleBitset16::STRIKE, Some(v));
            }
            "w:vanish" => {
                let v = parse_on_off(c);
                r.vanish = Some(v);
                r.toggles.set(ToggleBitset16::VANISH, Some(v));
            }
            "w:sz" => {
                r.size_hps = c
                    .attr("w:val")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(HalfPt)
            }
            "w:szCs" => {
                r.size_cs_hps = c
                    .attr("w:val")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(HalfPt)
            }
            "w:color" => {
                r.color_hex = c.attr("w:val").map(str::to_string);
                r.theme_color = c.attr("w:themeColor").map(str::to_string);
                r.theme_tint = c
                    .attr("w:themeTint")
                    .and_then(|v| u8::from_str_radix(v, 16).ok());
                r.theme_shade = c
                    .attr("w:themeShade")
                    .and_then(|v| u8::from_str_radix(v, 16).ok());
            }
            "w:dstrike" => {
                let v = parse_on_off(c);
                r.dstrike = Some(v);
                r.toggles.set(ToggleBitset16::DSTRIKE, Some(v));
            }
            "w:u" => {
                r.underline = Some(UnderlineSpec {
                    val: c.attr("w:val").unwrap_or("single").to_string(),
                    color_hex: c
                        .attr("w:color")
                        .filter(|v| *v != "auto")
                        .map(str::to_string),
                    theme_color: c.attr("w:themeColor").map(str::to_string),
                    theme_tint: c
                        .attr("w:themeTint")
                        .and_then(|v| u8::from_str_radix(v, 16).ok()),
                    theme_shade: c
                        .attr("w:themeShade")
                        .and_then(|v| u8::from_str_radix(v, 16).ok()),
                });
            }
            "w:vertAlign" => {
                r.vert_align = match c.attr("w:val") {
                    Some("superscript") => Some(VertAlignRun::Superscript),
                    Some("subscript") => Some(VertAlignRun::Subscript),
                    Some("baseline") => Some(VertAlignRun::Baseline),
                    _ => None,
                };
            }
            "w:highlight" => {
                r.highlight = c.attr("w:val").filter(|v| *v != "none").map(str::to_string);
            }
            "w:shd" => {
                let mut exact_simple = true;
                if let Some(fill) = c.attr("w:fill") {
                    if fill != "auto" && fill.len() == 6 {
                        r.shading_fill_hex = Some(fill.to_ascii_uppercase());
                        if c.attr("w:val") != Some("clear")
                            || c.attr("w:color") != Some("auto")
                            || c.attrs.len() != 3
                            || fill != fill.to_ascii_uppercase()
                        {
                            exact_simple = false;
                        }
                    } else {
                        exact_simple = false;
                    }
                } else {
                    exact_simple = false;
                }
                if !exact_simple {
                    r.residual_children.push(c.clone());
                }
            }
            "w:spacing" => {
                r.char_spacing_twip = c
                    .attr("w:val")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
            }
            "w:w" => {
                r.char_scale_pct = c
                    .attr("w:val")
                    .and_then(|v| v.parse::<u16>().ok())
                    .map(|v| v.clamp(1, 600));
            }
            _ => r.residual_children.push(c.clone()),
        }
    }
    r
}

fn parse_inline_depth(el: &XmlElement, depth: u8) -> InlineNode {
    match el.qname.as_str() {
        "w:r" => InlineNode::Run(parse_run(el, false)),
        "w:ins" => {
            let (meta, runs, residual) = parse_revision_container(el, false);
            InlineNode::Inserted {
                meta,
                runs,
                residual,
            }
        }
        "w:del" => {
            let (meta, runs, residual) = parse_revision_container(el, true);
            InlineNode::Deleted {
                meta,
                runs,
                residual,
            }
        }
        "w:moveFrom" => {
            let (meta, runs, residual) = parse_revision_container(el, false);
            InlineNode::MovedFrom {
                meta,
                runs,
                residual,
            }
        }
        "w:moveTo" => {
            let (meta, runs, residual) = parse_revision_container(el, false);
            InlineNode::MovedTo {
                meta,
                runs,
                residual,
            }
        }
        "w:bookmarkStart" => InlineNode::BookmarkStart {
            id: el.attr("w:id").unwrap_or("0").to_string(),
            name: el.attr("w:name").unwrap_or("").to_string(),
            extra_attrs: el
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id" && k != "w:name")
                .cloned()
                .collect(),
        },
        "w:bookmarkEnd" => InlineNode::BookmarkEnd {
            id: el.attr("w:id").unwrap_or("0").to_string(),
            extra_attrs: el
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id")
                .cloned()
                .collect(),
        },
        "w:commentRangeStart" => InlineNode::CommentRangeStart {
            id: el.attr("w:id").unwrap_or("0").to_string(),
            extra_attrs: el
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id")
                .cloned()
                .collect(),
        },
        "w:commentRangeEnd" => InlineNode::CommentRangeEnd {
            id: el.attr("w:id").unwrap_or("0").to_string(),
            extra_attrs: el
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id")
                .cloned()
                .collect(),
        },
        "w:hyperlink" if depth < MAX_CONTAINER_DEPTH => {
            let mut r_id = None;
            let mut anchor = None;
            let mut tooltip = None;
            let mut tgt_frame = None;
            let mut history = None;
            let mut extra_attrs = Vec::new();
            for (k, v) in &el.attrs {
                match k.as_str() {
                    "r:id" => r_id = Some(v.clone()),
                    "w:anchor" => anchor = Some(v.clone()),
                    "w:tooltip" => tooltip = Some(v.clone()),
                    "w:tgtFrame" => tgt_frame = Some(v.clone()),
                    "w:history" => history = Some(!matches!(v.as_str(), "0" | "false" | "off")),
                    _ => extra_attrs.push((k.clone(), v.clone())),
                }
            }
            let children = el
                .child_elements()
                .map(|c| parse_inline_depth(c, depth + 1))
                .collect();
            InlineNode::Hyperlink(HyperlinkInline {
                r_id,
                anchor,
                tooltip,
                tgt_frame,
                history,
                extra_attrs,
                children,
            })
        }
        "w:fldSimple" if depth < MAX_CONTAINER_DEPTH => {
            let mut instr = String::new();
            let mut fld_lock = None;
            let mut dirty = None;
            let mut extra_attrs = Vec::new();
            for (k, v) in &el.attrs {
                match k.as_str() {
                    "w:instr" => instr = v.clone(),
                    "w:fldLock" => fld_lock = Some(!matches!(v.as_str(), "0" | "false" | "off")),
                    "w:dirty" => dirty = Some(!matches!(v.as_str(), "0" | "false" | "off")),
                    _ => extra_attrs.push((k.clone(), v.clone())),
                }
            }
            let children = el
                .child_elements()
                .map(|c| parse_inline_depth(c, depth + 1))
                .collect();
            InlineNode::SimpleField(SimpleFieldInline {
                instr,
                fld_lock,
                dirty,
                extra_attrs,
                children,
            })
        }
        "w:sdt" if depth < MAX_CONTAINER_DEPTH => {
            let mut sdt_pr = None;
            let mut sdt_end_pr = None;
            let mut content_attrs = Vec::new();
            let mut children = Vec::new();
            let mut child_slots = Vec::new();
            let mut seen_content = false;
            for c in el.child_elements() {
                match c.qname.as_str() {
                    "w:sdtPr" if sdt_pr.is_none() => {
                        sdt_pr = Some(c.clone());
                        child_slots.push(SdtChildSlot::SdtPr);
                    }
                    "w:sdtEndPr" if sdt_end_pr.is_none() => {
                        sdt_end_pr = Some(c.clone());
                        child_slots.push(SdtChildSlot::SdtEndPr);
                    }
                    "w:sdtContent" if !seen_content => {
                        seen_content = true;
                        content_attrs = c.attrs.clone();
                        for ic in c.child_elements() {
                            children.push(parse_inline_depth(ic, depth + 1));
                        }
                        child_slots.push(SdtChildSlot::SdtContent);
                    }
                    _ => {
                        child_slots.push(SdtChildSlot::Unknown(c.clone()));
                    }
                }
            }
            InlineNode::Sdt(InlineSdt {
                attrs: el.attrs.clone(),
                sdt_pr,
                sdt_end_pr,
                content_attrs,
                children,
                child_slots,
            })
        }
        "w:smartTag" if depth < MAX_CONTAINER_DEPTH => {
            let mut uri = None;
            let mut element = String::new();
            let mut extra_attrs = Vec::new();
            for (k, v) in &el.attrs {
                match k.as_str() {
                    "w:uri" => uri = Some(v.clone()),
                    "w:element" => element = v.clone(),
                    _ => extra_attrs.push((k.clone(), v.clone())),
                }
            }
            let mut smart_tag_pr = None;
            let mut children = Vec::new();
            for c in el.child_elements() {
                if c.qname == "w:smartTagPr" {
                    smart_tag_pr = Some(c.clone());
                } else {
                    children.push(parse_inline_depth(c, depth + 1));
                }
            }
            InlineNode::SmartTag(SmartTagInline {
                uri,
                element,
                extra_attrs,
                smart_tag_pr,
                children,
            })
        }
        _ => InlineNode::Opaque(el.clone()),
    }
}

fn parse_revision_container(
    el: &XmlElement,
    is_deletion: bool,
) -> (RevisionMeta, Vec<Run>, Vec<XmlElement>) {
    let mut id = String::new();
    let mut author = String::new();
    let mut date = None;
    let mut extra_attrs = Vec::new();
    for (k, v) in &el.attrs {
        match k.as_str() {
            "w:id" => id = v.clone(),
            "w:author" => author = v.clone(),
            "w:date" => date = Some(v.clone()),
            _ => extra_attrs.push((k.clone(), v.clone())),
        }
    }
    let mut runs = Vec::new();
    let mut residual = Vec::new();
    let mut child_order = Vec::new();
    for c in el.child_elements() {
        if c.qname == "w:r" {
            runs.push(parse_run(c, is_deletion));
            child_order.push(true);
        } else {
            residual.push(c.clone());
            child_order.push(false);
        }
    }
    (
        RevisionMeta {
            id,
            author,
            date,
            extra_attrs,
            child_order,
        },
        runs,
        residual,
    )
}

pub(crate) fn parse_run(el: &XmlElement, expect_deleted_text: bool) -> Run {
    let mut props = RunProps::default();
    let mut items = Vec::new();
    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:rPr" => props = parse_r_pr(c),
            "w:t" => items.push(RunItem::Text(c.text_concat())),
            "w:delText" => {
                if expect_deleted_text {
                    items.push(RunItem::DeletedText(c.text_concat()));
                } else {
                    items.push(RunItem::Text(c.text_concat()));
                }
            }
            "w:tab" => {
                if c.attrs.is_empty() && c.children.is_empty() {
                    items.push(RunItem::Tab);
                } else {
                    items.push(RunItem::Opaque(c.clone()));
                }
            }
            "w:br" => {
                if c.attrs.iter().all(|(k, _)| k == "w:type") && c.children.is_empty() {
                    items.push(RunItem::Break(c.attr("w:type").map(str::to_string)));
                } else {
                    items.push(RunItem::Opaque(c.clone()));
                }
            }
            "w:footnoteReference" => {
                let id = c
                    .attr("w:id")
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(1);
                let extra_attrs = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| k != "w:id")
                    .cloned()
                    .collect();
                items.push(RunItem::FootnoteReference { id, extra_attrs });
            }
            "w:endnoteReference" => {
                let id = c
                    .attr("w:id")
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(1);
                let extra_attrs = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| k != "w:id")
                    .cloned()
                    .collect();
                items.push(RunItem::EndnoteReference { id, extra_attrs });
            }
            "w:commentReference" => {
                let id = c.attr("w:id").unwrap_or("0").to_string();
                let extra_attrs = c
                    .attrs
                    .iter()
                    .filter(|(k, _)| k != "w:id")
                    .cloned()
                    .collect();
                items.push(RunItem::CommentReference { id, extra_attrs });
            }
            _ => items.push(RunItem::Opaque(c.clone())),
        }
    }
    Run {
        attrs: el.attrs.clone(),
        props,
        items,
    }
}

fn parse_table_depth(el: &XmlElement, depth: u8) -> Table {
    let mut tbl_pr = None;
    let mut tbl_grid = Vec::new();
    let mut tbl_grid_raw = None;
    let mut rows = Vec::new();
    let mut extra_children = Vec::new();
    let mut child_slots = Vec::new();

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:tblPr" if tbl_pr.is_none() => {
                tbl_pr = Some(c.clone());
                child_slots.push(TableChildSlot::TblPr);
            }
            "w:tblGrid" if tbl_grid_raw.is_none() => {
                tbl_grid_raw = Some(c.clone());
                for gc in c.child_elements() {
                    if gc.qname == "w:gridCol" {
                        let w = gc
                            .attr("w:w")
                            .and_then(|v| v.parse::<i32>().ok())
                            .unwrap_or(0);
                        tbl_grid.push(Twip(w));
                    }
                }
                child_slots.push(TableChildSlot::TblGrid);
            }
            "w:tr" => {
                let idx = rows.len();
                rows.push(parse_table_row_depth(c, depth));
                child_slots.push(TableChildSlot::Row(idx));
            }
            _ => {
                let idx = extra_children.len();
                extra_children.push(c.clone());
                child_slots.push(TableChildSlot::Extra(idx));
            }
        }
    }

    let mut tbl = Table {
        tbl_pr,
        tbl_grid,
        tbl_grid_raw,
        rows,
        extra_children,
        child_slots,
        summary_mask: BlockSummaryMask::new(),
        content_hash: 0,
    };
    tbl.recompute_summary_mask();
    tbl
}

fn parse_table_row_depth(el: &XmlElement, depth: u8) -> TableRow {
    let mut tr_pr = None;
    let mut is_header = false;
    let mut cant_split = false;
    let mut cells = Vec::new();
    let mut child_slots = Vec::new();

    for c in el.child_elements() {
        if c.qname == "w:trPr" && tr_pr.is_none() {
            for p in c.child_elements() {
                if p.qname == "w:tblHeader" && parse_on_off(p) {
                    is_header = true;
                } else if p.qname == "w:cantSplit" && parse_on_off(p) {
                    cant_split = true;
                }
            }
            tr_pr = Some(c.clone());
            child_slots.push(TableRowChildSlot::TrPr);
        } else if c.qname == "w:tc" {
            let idx = cells.len();
            cells.push(parse_table_cell_depth(c, depth));
            child_slots.push(TableRowChildSlot::Cell(idx));
        } else {
            child_slots.push(TableRowChildSlot::Unknown(c.clone()));
        }
    }

    TableRow {
        attrs: el.attrs.clone(),
        tr_pr,
        is_header,
        cant_split,
        cells,
        child_slots,
    }
}

fn parse_table_cell_depth(el: &XmlElement, depth: u8) -> TableCell {
    let mut tc_pr = None;
    let mut width_twip = None;
    let mut shading_fill_hex = None;
    let mut grid_span = 1u32;
    let mut v_merge = None;
    let mut v_align = CellVAlign::Top;
    let mut blocks = Vec::new();

    for c in el.child_elements() {
        if c.qname == "w:tcPr" {
            for p in c.child_elements() {
                if p.qname == "w:tcW" {
                    let is_dxa = p.attr("w:type").map(|t| t == "dxa").unwrap_or(true);
                    if is_dxa {
                        width_twip = p.attr("w:w").and_then(|v| v.parse::<i32>().ok()).map(Twip);
                    }
                } else if p.qname == "w:gridSpan" {
                    grid_span = p
                        .attr("w:val")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(1)
                        .clamp(1, 63);
                } else if p.qname == "w:vMerge" {
                    v_merge = match p.attr("w:val") {
                        Some("restart") => Some(VMergeState::Restart),
                        _ => Some(VMergeState::Continue),
                    };
                } else if p.qname == "w:vAlign" {
                    v_align = match p.attr("w:val") {
                        Some("center") => CellVAlign::Center,
                        Some("bottom") => CellVAlign::Bottom,
                        _ => CellVAlign::Top,
                    };
                } else if p.qname == "w:shd" {
                    if let Some(fill) = p.attr("w:fill") {
                        if fill != "auto" && fill.len() == 6 {
                            shading_fill_hex = Some(fill.to_string());
                        }
                    }
                }
            }
            tc_pr = Some(c.clone());
        } else {
            blocks.push(parse_block_depth(c, depth));
        }
    }

    TableCell {
        attrs: el.attrs.clone(),
        tc_pr,
        width_twip,
        shading_fill_hex,
        grid_span,
        v_merge,
        v_align,
        blocks,
    }
}

fn parse_sect_pr(el: &XmlElement) -> SectPr {
    let mut page_width = Twip(11906);
    let mut page_height = Twip(16838);
    let mut margin_top = Twip(1440);
    let mut margin_bottom = Twip(1440);
    let mut margin_left = Twip(1440);
    let mut margin_right = Twip(1440);
    let mut header_margin = Twip(720);
    let mut footer_margin = Twip(720);
    let mut break_kind = SectionBreakKind::NextPage;
    let mut title_pg = false;
    let mut cols = ColumnLayoutSpec::default();
    let mut header_footer_refs = Vec::new();
    let mut line_pitch = None;
    let mut ln_num_type = None;
    let mut pg_borders = None;
    let mut no_endnote = false;

    for c in el.child_elements() {
        match c.qname.as_str() {
            "w:type" => {
                break_kind = match c.attr("w:val") {
                    Some("continuous") => SectionBreakKind::Continuous,
                    Some("evenPage") => SectionBreakKind::EvenPage,
                    Some("oddPage") => SectionBreakKind::OddPage,
                    _ => SectionBreakKind::NextPage,
                };
            }
            "w:cols" => {
                let num = c
                    .attr("w:num")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 12);
                let space = c
                    .attr("w:space")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip)
                    .unwrap_or(Twip(720));
                let equal_width = c
                    .attr("w:equalWidth")
                    .map(|v| !matches!(v, "0" | "false" | "off"))
                    .unwrap_or(true);
                let draw_separator = c
                    .attr("w:sep")
                    .map(|v| !matches!(v, "0" | "false" | "off"))
                    .unwrap_or(false);
                let mut custom_cols = Vec::new();
                for cc in c.child_elements() {
                    if cc.qname == "w:col" {
                        let cw = cc
                            .attr("w:w")
                            .and_then(|v| v.parse::<i32>().ok())
                            .map(Twip)
                            .unwrap_or(Twip(2880));
                        let cs = cc
                            .attr("w:space")
                            .and_then(|v| v.parse::<i32>().ok())
                            .map(Twip)
                            .unwrap_or(space);
                        custom_cols.push((cw, cs));
                    }
                }
                let final_num = if !equal_width && !custom_cols.is_empty() {
                    custom_cols.len()
                } else {
                    num
                };
                cols = ColumnLayoutSpec {
                    num_cols: final_num,
                    equal_width,
                    space,
                    draw_separator,
                    custom_cols,
                };
            }
            "w:pgSz" => {
                if let Some(w) = c.attr("w:w").and_then(|v| v.parse::<i32>().ok()) {
                    page_width = Twip(w);
                }
                if let Some(h) = c.attr("w:h").and_then(|v| v.parse::<i32>().ok()) {
                    page_height = Twip(h);
                }
            }
            "w:pgMar" => {
                if let Some(v) = c.attr("w:top").and_then(|v| v.parse::<i32>().ok()) {
                    margin_top = Twip(v);
                }
                if let Some(v) = c.attr("w:bottom").and_then(|v| v.parse::<i32>().ok()) {
                    margin_bottom = Twip(v);
                }
                if let Some(v) = c.attr("w:left").and_then(|v| v.parse::<i32>().ok()) {
                    margin_left = Twip(v);
                }
                if let Some(v) = c.attr("w:right").and_then(|v| v.parse::<i32>().ok()) {
                    margin_right = Twip(v);
                }
                if let Some(v) = c.attr("w:header").and_then(|v| v.parse::<i32>().ok()) {
                    header_margin = Twip(v);
                }
                if let Some(v) = c.attr("w:footer").and_then(|v| v.parse::<i32>().ok()) {
                    footer_margin = Twip(v);
                }
            }
            "w:titlePg" => title_pg = parse_on_off(c),
            "w:headerReference" | "w:footerReference" => {
                if let Some(rid) = c.attr("r:id") {
                    let slot = match c.attr("w:type") {
                        Some("first") => HeaderFooterSlot::First,
                        Some("even") => HeaderFooterSlot::Even,
                        _ => HeaderFooterSlot::Default,
                    };
                    header_footer_refs.push(HeaderFooterRef {
                        is_footer: c.qname == "w:footerReference",
                        slot,
                        rel_id: rid.to_string(),
                    });
                }
            }
            "w:docGrid" => {
                line_pitch = c
                    .attr("w:linePitch")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(Twip);
            }
            "w:lnNumType" => {
                ln_num_type = Some(SectionLineNumberSpec {
                    count_by: c
                        .attr("w:countBy")
                        .and_then(|v| v.parse::<u16>().ok())
                        .unwrap_or(1)
                        .max(1),
                    start: c
                        .attr("w:start")
                        .and_then(|v| v.parse::<u16>().ok())
                        .unwrap_or(1),
                    distance: c
                        .attr("w:distance")
                        .and_then(|v| v.parse::<i32>().ok())
                        .map(Twip),
                    restart: c.attr("w:restart").unwrap_or("newPage").to_string(),
                });
            }
            "w:pgBorders" => {
                let mut pgb = SectionPageBorders {
                    offset_from: c.attr("w:offsetFrom").unwrap_or("text").to_string(),
                    display: c.attr("w:display").unwrap_or("allPages").to_string(),
                    ..SectionPageBorders::default()
                };
                for bc in c.child_elements() {
                    let edge = parse_border_edge_el(bc);
                    match bc.local_name() {
                        "top" => pgb.top = Some(edge),
                        "bottom" => pgb.bottom = Some(edge),
                        "left" | "start" => pgb.left = Some(edge),
                        "right" | "end" => pgb.right = Some(edge),
                        _ => {}
                    }
                }
                pg_borders = Some(pgb);
            }
            "w:noEndnote" => no_endnote = parse_on_off(c),
            _ => {}
        }
    }

    SectPr {
        break_kind,
        page_width,
        page_height,
        margin_top,
        margin_bottom,
        margin_left,
        margin_right,
        header_margin,
        footer_margin,
        title_pg,
        cols,
        header_footer_refs,
        line_pitch,
        ln_num_type,
        pg_borders,
        no_endnote,
        raw: el.clone(),
    }
}

pub fn parse_on_off(el: &XmlElement) -> bool {
    match el.attr("w:val") {
        None => true,
        Some("false") | Some("0") | Some("off") => false,
        Some(_) => true,
    }
}
