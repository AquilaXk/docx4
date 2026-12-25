// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stateful handlers for `insert.*` (44), `object.*` (2), and `link.*` (1) commands.

use crate::cmd::helpers::{
    ensure_paragraph_at, make_hyperlink_element, make_simple_field_element, make_text_paragraph,
    resolve_block_index,
};
use crate::cmd::table::build_default_table;
use crate::model3d::{parse_model3d_bytes, render_mesh3d_headless_rgba8, Mesh3d};
use crate::normal_session::{CmdResult, CmdVal, EngineCommandError, ManagedDocumentTab};
use crate::references_bib_formula::{insert_citation_mid_paragraph, BibSource};
use crate::tab_state::{CommentEntry, DrawingObject, DrawingObjectKind, FieldEntry};
use docx4_model::{
    Block, FrameProps, InlineNode, Paragraph, ParagraphProps, Run, RunItem, RunProps,
};
use docx4_omml::{parse_latex_math_to_omml, serialize_omath_para_xml, MathJustification, MathPara};
use docx4_xml::{XmlElement, XmlNode};
use std::collections::BTreeMap;

/// Dispatches all `insert.*`, `object.*`, and `link.*` commands.
pub(crate) fn dispatch_insert_object_link(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    if cmd_id.starts_with("object.") {
        return dispatch_object(tab, cmd_id, args);
    }
    if cmd_id == "link.editOrRemoveHyperlink" {
        return edit_or_remove_hyperlink(tab, args);
    }
    let blk_idx = resolve_block_index(tab, args);
    tab.push_structural_undo(cmd_id);

    if let Some(res) = dispatch_insert_structure(tab, cmd_id, blk_idx, args)? {
        return Ok(res);
    }
    if let Some(res) = dispatch_insert_media_objects(tab, cmd_id, blk_idx, args)? {
        return Ok(res);
    }
    if let Some(res) = dispatch_insert_links_headers_parts(tab, cmd_id, blk_idx, args)? {
        return Ok(res);
    }
    Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string()))
}

fn dispatch_insert_structure(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<Option<CmdResult>, EngineCommandError> {
    match cmd_id {
        "insert.coverPage" => {
            let title = args
                .get("title")
                .and_then(CmdVal::as_str)
                .unwrap_or("Document Title");
            let props = ParagraphProps {
                present: true,
                style_id: Some("Title".to_string()),
                ..ParagraphProps::default()
            };
            let cover = make_text_paragraph(title, props, RunProps::default());
            tab.session
                .doc
                .body
                .blocks
                .insert(0, Block::Paragraph(cover));
            let mut brk_p = Paragraph::default();
            brk_p.inlines.push(InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Break(Some("page".to_string()))],
            }));
            brk_p.recompute_summary_mask();
            tab.session
                .doc
                .body
                .blocks
                .insert(1, Block::Paragraph(brk_p));
            Ok(Some(CmdResult::success(cmd_id, "Inserted cover page")))
        }
        "insert.blankPage" | "insert.pageBreak" => {
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            let mut brk = Paragraph::default();
            brk.inlines.push(InlineNode::Run(Run {
                attrs: Vec::new(),
                props: RunProps::default(),
                items: vec![RunItem::Break(Some("page".to_string()))],
            }));
            brk.recompute_summary_mask();
            let pos = (p_idx + 1).min(tab.session.doc.body.blocks.len());
            tab.session
                .doc
                .body
                .blocks
                .insert(pos, Block::Paragraph(brk));
            if cmd_id == "insert.blankPage" {
                let empty = make_text_paragraph("", ParagraphProps::default(), RunProps::default());
                tab.session
                    .doc
                    .body
                    .blocks
                    .insert(pos + 1, Block::Paragraph(empty));
            }
            Ok(Some(CmdResult::success(cmd_id, "Inserted page break")))
        }
        "insert.paragraph" => {
            tab.session.split_paragraph_at_caret("2026-12-23T00:00:00Z");
            Ok(Some(CmdResult::success(cmd_id, "Inserted paragraph")))
        }
        "insert.tableQuick" => {
            let rows = args
                .get("rows")
                .and_then(CmdVal::as_i64)
                .unwrap_or(3)
                .clamp(1, 50) as usize;
            let cols = args
                .get("cols")
                .and_then(CmdVal::as_i64)
                .unwrap_or(3)
                .clamp(1, 20) as usize;
            let pos = (blk_idx + 1).min(tab.session.doc.body.blocks.len());
            tab.session
                .doc
                .body
                .blocks
                .insert(pos, Block::Table(build_default_table(rows, cols)));
            Ok(Some(
                CmdResult::success(cmd_id, "Inserted quick table")
                    .with_kv("table_block", CmdVal::Int(pos as i64)),
            ))
        }
        "insert.dropCap" => {
            let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.props.present = true;
                p.props.frame_pr = Some(FrameProps {
                    drop_cap: Some("drop".to_string()),
                    lines: Some(3),
                    wrap: Some("around".to_string()),
                    ..FrameProps::default()
                });
                p.recompute_summary_mask();
            }
            Ok(Some(CmdResult::success(cmd_id, "Inserted drop cap")))
        }
        "insert.equation" => {
            let latex = args
                .get("latex")
                .and_then(CmdVal::as_str)
                .unwrap_or("a^2 + b^2 = c^2");
            let expr = parse_latex_math_to_omml(latex);
            let mp = MathPara {
                justification: MathJustification::CenterGroup,
                expressions: vec![expr],
            };
            let el = serialize_omath_para_xml(&mp);
            let mut p = Paragraph::default();
            p.inlines.push(InlineNode::Opaque(el));
            p.recompute_summary_mask();
            let pos = (blk_idx + 1).min(tab.session.doc.body.blocks.len());
            tab.session.doc.body.blocks.insert(pos, Block::Paragraph(p));
            Ok(Some(CmdResult::success(cmd_id, "Inserted OMML equation")))
        }
        "insert.symbolUnicode" => {
            let sym = args
                .get("symbol")
                .and_then(CmdVal::as_str)
                .unwrap_or("\u{00A9}");
            tab.session.insert_text(sym, "2026-12-23T00:00:00Z");
            Ok(Some(
                CmdResult::success(cmd_id, "Inserted Unicode symbol")
                    .with_kv("symbol", CmdVal::Str(sym.to_string())),
            ))
        }
        _ => Ok(None),
    }
}

fn dispatch_insert_media_objects(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<Option<CmdResult>, EngineCommandError> {
    if cmd_id == "insert.model3d" {
        let mesh = if let Some(raw_stl) = args.get("stl").and_then(CmdVal::as_str) {
            parse_model3d_bytes(raw_stl.as_bytes()).unwrap_or_else(|_| Mesh3d::unit_cube())
        } else {
            Mesh3d::unit_cube()
        };
        let yaw = args.get("yaw").and_then(CmdVal::as_f64).unwrap_or(0.55) as f32;
        let pitch = args.get("pitch").and_then(CmdVal::as_f64).unwrap_or(0.38) as f32;
        let rgba = render_mesh3d_headless_rgba8(&mesh, 160, 120, yaw, pitch, true);
        tab.model3d_previews.push((160, 120, rgba));
        let mut p = Paragraph::default();
        let mut m_el = XmlElement::new("w:drawing");
        m_el.set_attr("data-model3d-triangles", mesh.triangles.len().to_string());
        p.inlines.push(InlineNode::Opaque(m_el));
        p.recompute_summary_mask();
        let pos = (blk_idx + 1).min(tab.session.doc.body.blocks.len());
        tab.session.doc.body.blocks.insert(pos, Block::Paragraph(p));
        return Ok(Some(
            CmdResult::success(cmd_id, "Inserted 3D model")
                .with_kv("triangles", CmdVal::Int(mesh.triangles.len() as i64)),
        ));
    }

    let spec = match cmd_id {
        "insert.pictureFromBytes" => Some((DrawingObjectKind::Picture, "embeddedPicture")),
        "insert.onlinePicturePlaceholder" => Some((DrawingObjectKind::Picture, "onlinePicture")),
        "insert.shapePreset" => Some((DrawingObjectKind::Shape, "rect")),
        "insert.iconSvg" => Some((DrawingObjectKind::IconSvg, "iconSvg")),
        "insert.smartArtGraphic" => Some((DrawingObjectKind::SmartArt, "basicProcess")),
        "insert.chartGraphic" => Some((DrawingObjectKind::Chart, "column")),
        "insert.screenshotPlaceholder" => Some((DrawingObjectKind::Picture, "screenshot")),
        "insert.onlineVideoLink" => Some((DrawingObjectKind::OnlineVideo, "video")),
        "insert.textBoxSimple" => Some((DrawingObjectKind::TextBox, "horizontal")),
        "insert.textBoxVertical" => Some((DrawingObjectKind::TextBox, "vertical")),
        "insert.wordArtPreset" => Some((DrawingObjectKind::WordArt, "fillAccent1")),
        "insert.signatureLine" => Some((DrawingObjectKind::SignatureLine, "signatureLine")),
        "insert.objectEmbedded" => Some((DrawingObjectKind::OlePackage, "oleObject")),
        _ => None,
    };
    let Some((kind, default_preset)) = spec else {
        return Ok(None);
    };
    let preset = args
        .get("preset")
        .and_then(CmdVal::as_str)
        .unwrap_or(default_preset)
        .to_string();
    let id = tab.state.alloc_id();
    let pos = (blk_idx + 1).min(tab.session.doc.body.blocks.len());
    let mut obj = DrawingObject::new(id, kind.clone(), preset.clone(), pos);
    if let Some(txt) = args.get("text").and_then(CmdVal::as_str) {
        obj.text = txt.to_string();
    }
    if let Some(alt) = args.get("alt").and_then(CmdVal::as_str) {
        obj.alt_text = alt.to_string();
    }
    if let Some(data) = args.get("bytes").and_then(CmdVal::as_str) {
        obj.payload_bytes = data.as_bytes().to_vec();
    }
    if kind == DrawingObjectKind::Chart {
        obj.chart_series = vec![("Series 1".to_string(), vec![10.0, 20.0, 30.0])];
    } else if kind == DrawingObjectKind::SmartArt {
        obj.smartart_nodes = vec![(0, "Step 1".to_string()), (0, "Step 2".to_string())];
    }
    tab.state.objects.push(obj);
    tab.state.active_object_id = Some(id);

    let mut drawing = XmlElement::new("w:drawing");
    let mut inline = XmlElement::new("wp:inline");
    inline.set_attr(
        "xmlns:wp",
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
    );
    let mut doc_pr = XmlElement::new("wp:docPr");
    doc_pr.set_attr("id", id.to_string());
    doc_pr.set_attr("name", preset);
    inline.children.push(XmlNode::Element(doc_pr));
    drawing.children.push(XmlNode::Element(inline));
    let mut p = Paragraph::default();
    p.inlines.push(InlineNode::Opaque(drawing));
    p.recompute_summary_mask();
    tab.session.doc.body.blocks.insert(pos, Block::Paragraph(p));

    Ok(Some(
        CmdResult::success(cmd_id, "Inserted graphical object")
            .with_kv("object_id", CmdVal::Int(id as i64)),
    ))
}

fn dispatch_insert_links_headers_parts(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    blk_idx: usize,
    args: &BTreeMap<String, CmdVal>,
) -> Result<Option<CmdResult>, EngineCommandError> {
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    match cmd_id {
        "insert.wikipediaCitation" => {
            let topic = args
                .get("topic")
                .and_then(CmdVal::as_str)
                .unwrap_or("Document");
            let src = BibSource {
                tag: format!("Wiki_{}", tab.state.alloc_id()),
                source_type: "InternetSite".to_string(),
                author_last: "Wikipedia".to_string(),
                author_first: "Contributors".to_string(),
                title: topic.to_string(),
                year: "2026".to_string(),
                journal_or_publisher: "Wikipedia".to_string(),
                ..BibSource::default()
            };
            tab.bibliography.push(src.clone());
            let ord = tab.bibliography.len();
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                insert_citation_mid_paragraph(p, 0, &src, tab.citation_style, ord);
            }
            Ok(Some(CmdResult::success(
                cmd_id,
                "Inserted reference citation",
            )))
        }
        "insert.hyperlink" => {
            let url = args
                .get("url")
                .and_then(CmdVal::as_str)
                .unwrap_or("https://example.org");
            let display = args.get("text").and_then(CmdVal::as_str).unwrap_or(url);
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.inlines
                    .push(InlineNode::Opaque(make_hyperlink_element(url, display)));
                p.recompute_summary_mask();
            }
            Ok(Some(CmdResult::success(cmd_id, "Inserted hyperlink")))
        }
        "insert.bookmark" => {
            let name = args
                .get("name")
                .and_then(CmdVal::as_str)
                .unwrap_or("Bookmark1")
                .to_string();
            let bid = tab.state.next_bookmark_id.to_string();
            tab.state.next_bookmark_id += 1;
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.inlines.insert(
                    0,
                    InlineNode::BookmarkStart {
                        id: bid.clone(),
                        name: name.clone(),
                        extra_attrs: Vec::new(),
                    },
                );
                p.inlines.push(InlineNode::BookmarkEnd {
                    id: bid.clone(),
                    extra_attrs: Vec::new(),
                });
                p.recompute_summary_mask();
            }
            Ok(Some(
                CmdResult::success(cmd_id, "Inserted bookmark").with_kv("name", CmdVal::Str(name)),
            ))
        }
        "insert.crossReference" => {
            let target = args
                .get("target")
                .and_then(CmdVal::as_str)
                .unwrap_or("Bookmark1");
            let instr = format!("REF {} \\h", target);
            insert_tracked_field(tab, p_idx, &instr, target);
            Ok(Some(CmdResult::success(cmd_id, "Inserted cross-reference")))
        }
        "insert.comment" => {
            let text = args
                .get("text")
                .and_then(CmdVal::as_str)
                .unwrap_or("Review note");
            let cid = tab.state.alloc_id().to_string();
            tab.state.comments.push(CommentEntry {
                id: cid.clone(),
                author: tab.session.author.clone(),
                text: text.to_string(),
                block_index: p_idx,
                resolved: false,
                date_iso: "2026-12-23T00:00:00Z".to_string(),
            });
            if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
                p.inlines.insert(
                    0,
                    InlineNode::CommentRangeStart {
                        id: cid.clone(),
                        extra_attrs: Vec::new(),
                    },
                );
                p.inlines.push(InlineNode::CommentRangeEnd {
                    id: cid.clone(),
                    extra_attrs: Vec::new(),
                });
                p.recompute_summary_mask();
            }
            Ok(Some(
                CmdResult::success(cmd_id, "Inserted comment")
                    .with_kv("comment_id", CmdVal::Str(cid)),
            ))
        }
        "insert.headerDefault" | "insert.headerFirst" | "insert.headerEven" => {
            let slot = cmd_id
                .trim_start_matches("insert.header")
                .to_ascii_lowercase();
            let text = args
                .get("text")
                .and_then(CmdVal::as_str)
                .unwrap_or("Header")
                .to_string();
            tab.state.headers.insert(slot.clone(), text);
            if slot == "first" {
                let mut sect = tab
                    .session
                    .doc
                    .body
                    .final_sect_pr
                    .clone()
                    .unwrap_or_default();
                sect.title_pg = true;
                tab.session.doc.body.final_sect_pr = Some(sect);
            }
            Ok(Some(CmdResult::success(cmd_id, "Updated header")))
        }
        "insert.footerDefault" | "insert.footerFirst" | "insert.footerEven" => {
            let slot = cmd_id
                .trim_start_matches("insert.footer")
                .to_ascii_lowercase();
            let text = args
                .get("text")
                .and_then(CmdVal::as_str)
                .unwrap_or("Footer")
                .to_string();
            tab.state.footers.insert(slot, text);
            Ok(Some(CmdResult::success(cmd_id, "Updated footer")))
        }
        "insert.pageNumberTop"
        | "insert.pageNumberBottom"
        | "insert.pageNumberMargins"
        | "insert.pageNumberCurrent" => {
            let pos = cmd_id
                .trim_start_matches("insert.pageNumber")
                .to_ascii_lowercase();
            tab.state.page_number_position = Some(pos.clone());
            if pos == "current" {
                insert_tracked_field(tab, p_idx, "PAGE", "1");
            }
            Ok(Some(CmdResult::success(cmd_id, "Inserted page number")))
        }
        "insert.pageNumberFormat" => {
            let fmt = args
                .get("format")
                .and_then(CmdVal::as_str)
                .unwrap_or("lowerRoman");
            tab.state.page_number_format = fmt.to_string();
            Ok(Some(CmdResult::success(
                cmd_id,
                "Updated page number format",
            )))
        }
        "insert.pageNumberRemove" => {
            tab.state.page_number_position = None;
            Ok(Some(CmdResult::success(cmd_id, "Removed page numbers")))
        }
        "insert.quickPartAutoText" => {
            let key = args
                .get("key")
                .and_then(CmdVal::as_str)
                .unwrap_or("confidential");
            let text = if key == "signature" {
                "Sincerely,\nDocx4 Core Engine"
            } else {
                "CONFIDENTIAL - INTERNAL USE ONLY"
            };
            tab.session.insert_text(text, "2026-12-23T00:00:00Z");
            Ok(Some(CmdResult::success(
                cmd_id,
                "Inserted AutoText quick part",
            )))
        }
        "insert.quickPartProperty" => {
            let prop = args
                .get("property")
                .and_then(CmdVal::as_str)
                .unwrap_or("title");
            let val = tab
                .state
                .doc_properties
                .get(prop)
                .cloned()
                .unwrap_or_else(|| tab.title.clone());
            insert_tracked_field(tab, p_idx, &format!("DOCPROPERTY {}", prop), &val);
            Ok(Some(CmdResult::success(
                cmd_id,
                "Inserted document property field",
            )))
        }
        "insert.quickPartField" => {
            let instr = args
                .get("instruction")
                .and_then(CmdVal::as_str)
                .unwrap_or("NUMPAGES");
            insert_tracked_field(tab, p_idx, instr, "1");
            Ok(Some(CmdResult::success(
                cmd_id,
                "Inserted quick part field",
            )))
        }
        "insert.dateTime" => {
            let fmt = args
                .get("format")
                .and_then(CmdVal::as_str)
                .unwrap_or("yyyy-MM-dd");
            insert_tracked_field(tab, p_idx, &format!("DATE \\@ \"{}\"", fmt), "2026-12-23");
            Ok(Some(CmdResult::success(cmd_id, "Inserted date/time field")))
        }
        "insert.textFromFile" => {
            let txt = args.get("text").and_then(CmdVal::as_str).unwrap_or("");
            if !txt.is_empty() {
                tab.session.insert_text(txt, "2026-12-23T00:00:00Z");
            }
            Ok(Some(CmdResult::success(cmd_id, "Inserted external text")))
        }
        _ => Ok(None),
    }
}

fn insert_tracked_field(tab: &mut ManagedDocumentTab, p_idx: usize, instr: &str, cached: &str) {
    let id = tab.state.alloc_id();
    tab.state.fields.push(FieldEntry {
        id,
        block_index: p_idx,
        instruction: instr.to_string(),
        cached_result: cached.to_string(),
        locked: false,
        show_code: tab.state.ext_view.show_field_codes,
    });
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        p.inlines
            .push(InlineNode::Opaque(make_simple_field_element(instr, cached)));
        p.recompute_summary_mask();
    }
}

fn dispatch_object(
    tab: &mut ManagedDocumentTab,
    cmd_id: &str,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    match cmd_id {
        "object.insertOlePackage" => {
            tab.push_structural_undo(cmd_id);
            let id = tab.state.alloc_id();
            let name = args
                .get("name")
                .and_then(CmdVal::as_str)
                .unwrap_or("package.bin");
            let payload = args
                .get("payload")
                .and_then(CmdVal::as_str)
                .unwrap_or("OLE-DATA");
            let mut obj = DrawingObject::new(id, DrawingObjectKind::OlePackage, name, blk_idx);
            obj.payload_bytes = payload.as_bytes().to_vec();
            tab.state.objects.push(obj);
            tab.state.active_object_id = Some(id);
            Ok(CmdResult::success(cmd_id, "Inserted OLE package")
                .with_kv("object_id", CmdVal::Int(id as i64))
                .with_kv("bytes", CmdVal::Int(payload.len() as i64)))
        }
        "object.extractEmbeddedPayload" => {
            let bytes_len = tab
                .state
                .objects
                .iter()
                .rev()
                .find(|o| o.kind == DrawingObjectKind::OlePackage)
                .map(|o| o.payload_bytes.len())
                .unwrap_or(0);
            Ok(CmdResult::success(cmd_id, "Extracted OLE payload")
                .with_kv("bytes", CmdVal::Int(bytes_len as i64)))
        }
        _ => Err(EngineCommandError::UnsupportedCommand(cmd_id.to_string())),
    }
}

fn edit_or_remove_hyperlink(
    tab: &mut ManagedDocumentTab,
    args: &BTreeMap<String, CmdVal>,
) -> Result<CmdResult, EngineCommandError> {
    let blk_idx = resolve_block_index(tab, args);
    let p_idx = ensure_paragraph_at(&mut tab.session.doc, blk_idx);
    let remove = args
        .get("remove")
        .and_then(CmdVal::as_bool)
        .unwrap_or(false);
    let new_url = args.get("url").and_then(CmdVal::as_str);
    tab.push_structural_undo("link.editOrRemoveHyperlink");
    let mut updated = 0usize;
    if let Some(Block::Paragraph(p)) = tab.session.doc.body.blocks.get_mut(p_idx) {
        if remove {
            let before = p.inlines.len();
            p.inlines
                .retain(|n| !matches!(n, InlineNode::Opaque(el) if el.qname == "w:hyperlink"));
            updated = before.saturating_sub(p.inlines.len());
        } else if let Some(u) = new_url {
            for n in &mut p.inlines {
                if let InlineNode::Opaque(el) = n {
                    if el.qname == "w:hyperlink" {
                        el.set_attr("w:tooltip", u);
                        updated += 1;
                    }
                }
            }
        }
        p.recompute_summary_mask();
    }
    Ok(
        CmdResult::success("link.editOrRemoveHyperlink", "Processed hyperlink")
            .with_kv("updated", CmdVal::Int(updated as i64)),
    )
}
