// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_drawing::{parse_drawing_scene, DrawingScene};
use docx4_units::Twip;
use docx4_xml::{parse_xml_bytes, XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyFormKind {
    TextInput {
        default_text: String,
        max_length: Option<u32>,
        format_pattern: Option<String>,
    },
    CheckBox {
        checked: bool,
        default_checked: bool,
        size_hps: Option<u32>,
    },
    DropDown {
        selected_index: usize,
        entries: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyFormField {
    pub name: Option<String>,
    pub enabled: bool,
    pub calc_on_exit: bool,
    pub help_text: Option<String>,
    pub status_text: Option<String>,
    pub entry_macro: Option<String>,
    pub exit_macro: Option<String>,
    pub kind: LegacyFormKind,
}

fn local_attr<'a>(el: &'a XmlElement, key: &str) -> Option<&'a str> {
    for (k, v) in &el.attrs {
        let al = k.split_once(':').map(|x| x.1).unwrap_or(k.as_str());
        if al == key {
            return Some(v.as_str());
        }
    }
    None
}

fn flag_on(el: &XmlElement) -> bool {
    !matches!(local_attr(el, "val"), Some("0" | "false" | "off"))
}

pub fn parse_ffdata_element(ff: &XmlElement) -> Option<LegacyFormField> {
    if ff.local_name() != "ffData" {
        return None;
    }
    let mut name = None;
    let mut enabled = true;
    let mut calc_on_exit = false;
    let mut help_text = None;
    let mut status_text = None;
    let mut entry_macro = None;
    let mut exit_macro = None;
    let mut kind = LegacyFormKind::TextInput {
        default_text: String::new(),
        max_length: None,
        format_pattern: None,
    };

    for ch in ff.child_elements() {
        match ch.local_name() {
            "name" => name = local_attr(ch, "val").map(str::to_string),
            "enabled" => enabled = flag_on(ch),
            "calcOnExit" => calc_on_exit = flag_on(ch),
            "helpText" => help_text = local_attr(ch, "val").map(str::to_string),
            "statusText" => status_text = local_attr(ch, "val").map(str::to_string),
            "entryMacro" => entry_macro = local_attr(ch, "val").map(str::to_string),
            "exitMacro" => exit_macro = local_attr(ch, "val").map(str::to_string),
            "textInput" => {
                let mut def = String::new();
                let mut ml = None;
                let mut fmt = None;
                for sub in ch.child_elements() {
                    match sub.local_name() {
                        "default" => def = local_attr(sub, "val").unwrap_or("").to_string(),
                        "maxLength" => ml = local_attr(sub, "val").and_then(|s| s.parse().ok()),
                        "format" => fmt = local_attr(sub, "val").map(str::to_string),
                        _ => {}
                    }
                }
                kind = LegacyFormKind::TextInput {
                    default_text: def,
                    max_length: ml,
                    format_pattern: fmt,
                };
            }
            "checkBox" => {
                let mut chk = None;
                let mut def_chk = false;
                let mut sz = None;
                for sub in ch.child_elements() {
                    match sub.local_name() {
                        "checked" => chk = Some(flag_on(sub)),
                        "default" => def_chk = flag_on(sub),
                        "size" => sz = local_attr(sub, "val").and_then(|s| s.parse().ok()),
                        _ => {}
                    }
                }
                kind = LegacyFormKind::CheckBox {
                    checked: chk.unwrap_or(def_chk),
                    default_checked: def_chk,
                    size_hps: sz,
                };
            }
            "ddList" => {
                let mut sel = 0usize;
                let mut entries = Vec::new();
                for sub in ch.child_elements() {
                    match sub.local_name() {
                        "result" | "default" => {
                            if let Some(v) =
                                local_attr(sub, "val").and_then(|s| s.parse::<usize>().ok())
                            {
                                sel = v;
                            }
                        }
                        "listEntry" => {
                            if let Some(v) = local_attr(sub, "val") {
                                entries.push(v.to_string());
                            }
                        }
                        _ => {}
                    }
                }
                kind = LegacyFormKind::DropDown {
                    selected_index: sel,
                    entries,
                };
            }
            _ => {}
        }
    }

    Some(LegacyFormField {
        name,
        enabled,
        calc_on_exit,
        help_text,
        status_text,
        entry_macro,
        exit_macro,
        kind,
    })
}

pub fn serialize_ffdata_element(field: &LegacyFormField) -> XmlElement {
    let mut ff = XmlElement::new("w:ffData");
    if let Some(nm) = &field.name {
        let mut el = XmlElement::new("w:name");
        el.attrs.push(("w:val".to_string(), nm.clone()));
        ff.children.push(XmlNode::Element(el));
    }
    let mut en = XmlElement::new("w:enabled");
    if !field.enabled {
        en.attrs.push(("w:val".to_string(), "0".to_string()));
    }
    ff.children.push(XmlNode::Element(en));
    if field.calc_on_exit {
        ff.children
            .push(XmlNode::Element(XmlElement::new("w:calcOnExit")));
    }
    if let Some(ht) = &field.help_text {
        let mut el = XmlElement::new("w:helpText");
        el.attrs.push(("w:type".to_string(), "text".to_string()));
        el.attrs.push(("w:val".to_string(), ht.clone()));
        ff.children.push(XmlNode::Element(el));
    }
    if let Some(st) = &field.status_text {
        let mut el = XmlElement::new("w:statusText");
        el.attrs.push(("w:type".to_string(), "text".to_string()));
        el.attrs.push(("w:val".to_string(), st.clone()));
        ff.children.push(XmlNode::Element(el));
    }
    if let Some(em) = &field.entry_macro {
        let mut el = XmlElement::new("w:entryMacro");
        el.attrs.push(("w:val".to_string(), em.clone()));
        ff.children.push(XmlNode::Element(el));
    }
    if let Some(xm) = &field.exit_macro {
        let mut el = XmlElement::new("w:exitMacro");
        el.attrs.push(("w:val".to_string(), xm.clone()));
        ff.children.push(XmlNode::Element(el));
    }
    match &field.kind {
        LegacyFormKind::TextInput {
            default_text,
            max_length,
            format_pattern,
        } => {
            let mut ti = XmlElement::new("w:textInput");
            if !default_text.is_empty() {
                let mut d = XmlElement::new("w:default");
                d.attrs.push(("w:val".to_string(), default_text.clone()));
                ti.children.push(XmlNode::Element(d));
            }
            if let Some(ml) = max_length {
                let mut m = XmlElement::new("w:maxLength");
                m.attrs.push(("w:val".to_string(), ml.to_string()));
                ti.children.push(XmlNode::Element(m));
            }
            if let Some(fp) = format_pattern {
                let mut f = XmlElement::new("w:format");
                f.attrs.push(("w:val".to_string(), fp.clone()));
                ti.children.push(XmlNode::Element(f));
            }
            ff.children.push(XmlNode::Element(ti));
        }
        LegacyFormKind::CheckBox {
            checked,
            default_checked,
            size_hps,
        } => {
            let mut cb = XmlElement::new("w:checkBox");
            match size_hps {
                Some(sz) => {
                    let mut s = XmlElement::new("w:size");
                    s.attrs.push(("w:val".to_string(), sz.to_string()));
                    cb.children.push(XmlNode::Element(s));
                }
                None => cb
                    .children
                    .push(XmlNode::Element(XmlElement::new("w:sizeAuto"))),
            }
            let mut d = XmlElement::new("w:default");
            d.attrs.push((
                "w:val".to_string(),
                if *default_checked { "1" } else { "0" }.to_string(),
            ));
            cb.children.push(XmlNode::Element(d));
            let mut c = XmlElement::new("w:checked");
            c.attrs.push((
                "w:val".to_string(),
                if *checked { "1" } else { "0" }.to_string(),
            ));
            cb.children.push(XmlNode::Element(c));
            ff.children.push(XmlNode::Element(cb));
        }
        LegacyFormKind::DropDown {
            selected_index,
            entries,
        } => {
            let mut dd = XmlElement::new("w:ddList");
            let mut r = XmlElement::new("w:result");
            r.attrs
                .push(("w:val".to_string(), selected_index.to_string()));
            dd.children.push(XmlNode::Element(r));
            for e in entries {
                let mut le = XmlElement::new("w:listEntry");
                le.attrs.push(("w:val".to_string(), e.clone()));
                dd.children.push(XmlNode::Element(le));
            }
            ff.children.push(XmlNode::Element(dd));
        }
    }
    ff
}

pub fn extract_all_legacy_form_fields(root: &XmlElement) -> Vec<LegacyFormField> {
    let mut out = Vec::new();
    collect_ff_rec(root, &mut out);
    out
}

fn collect_ff_rec(el: &XmlElement, out: &mut Vec<LegacyFormField>) {
    if let Some(f) = parse_ffdata_element(el) {
        out.push(f);
    }
    for ch in el.child_elements() {
        collect_ff_rec(ch, out);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmlPrimitiveKind {
    Rect,
    RoundRect,
    Oval,
    Line,
    Polyline,
    GenericShape,
    WordArtTextPath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmlShapeModel {
    pub id: String,
    pub primitive: VmlPrimitiveKind,
    pub left_twip: Twip,
    pub top_twip: Twip,
    pub width_twip: Twip,
    pub height_twip: Twip,
    pub rotation_deg_x60k: i32,
    pub is_floating: bool,
    pub z_index: i32,
    pub fill_hex: Option<String>,
    pub stroke_hex: Option<String>,
    pub stroke_width_twip: Twip,
    pub image_rel_id: Option<String>,
    pub wordart_string: Option<String>,
    pub textbox_paragraphs: Vec<String>,
}

pub fn parse_css_length_to_twip(raw: &str) -> Option<Twip> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s == "auto" {
        return None;
    }
    let (num_str, factor) = if let Some(n) = s.strip_suffix("pt") {
        (n, 20.0)
    } else if let Some(n) = s.strip_suffix("in") {
        (n, 1440.0)
    } else if let Some(n) = s.strip_suffix("cm") {
        (n, 566.929133858)
    } else if let Some(n) = s.strip_suffix("mm") {
        (n, 56.6929133858)
    } else if let Some(n) = s.strip_suffix("px") {
        (n, 15.0)
    } else if let Some(n) = s.strip_suffix("pc") {
        (n, 240.0)
    } else {
        (s.as_str(), 15.0)
    };
    let val = num_str.trim().parse::<f64>().ok()?;
    Some(Twip((val * factor).round() as i32))
}

fn normalize_vml_color(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("none") || s.is_empty() {
        return None;
    }
    let bare = s.split_whitespace().next().unwrap_or(s);
    if let Some(hex) = bare.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hex.to_ascii_uppercase());
        }
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let mut out = String::with_capacity(6);
            for ch in hex.chars() {
                out.push(ch.to_ascii_uppercase());
                out.push(ch.to_ascii_uppercase());
            }
            return Some(out);
        }
    }
    match bare.to_ascii_lowercase().as_str() {
        "black" => Some("000000".to_string()),
        "white" => Some("FFFFFF".to_string()),
        "red" => Some("FF0000".to_string()),
        "green" => Some("008000".to_string()),
        "blue" => Some("0000FF".to_string()),
        "yellow" => Some("FFFF00".to_string()),
        "gray" | "grey" => Some("808080".to_string()),
        "silver" => Some("C0C0C0".to_string()),
        "navy" => Some("000080".to_string()),
        _ => None,
    }
}

pub fn parse_vml_shape_element(el: &XmlElement) -> Option<VmlShapeModel> {
    let pfx = el.qname.split_once(':').map(|x| x.0).unwrap_or("");
    let local = el.local_name();
    if pfx != "v"
        || !matches!(
            local,
            "shape" | "rect" | "roundrect" | "oval" | "line" | "polyline"
        )
    {
        return None;
    }

    let mut primitive = match local {
        "rect" => VmlPrimitiveKind::Rect,
        "roundrect" => VmlPrimitiveKind::RoundRect,
        "oval" => VmlPrimitiveKind::Oval,
        "line" => VmlPrimitiveKind::Line,
        "polyline" => VmlPrimitiveKind::Polyline,
        _ => VmlPrimitiveKind::GenericShape,
    };

    let id = el.attr("id").unwrap_or("vml_shape").to_string();
    let mut left_twip = Twip(0);
    let mut top_twip = Twip(0);
    let mut width_twip = Twip(1440);
    let mut height_twip = Twip(720);
    let mut rotation_deg_x60k = 0i32;
    let mut is_floating = false;
    let mut z_index = 0i32;

    if let Some(style) = el.attr("style") {
        for decl in style.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                match key.as_str() {
                    "position" => is_floating = val.eq_ignore_ascii_case("absolute"),
                    "left" | "margin-left" => {
                        if let Some(t) = parse_css_length_to_twip(val) {
                            left_twip = t;
                        }
                    }
                    "top" | "margin-top" => {
                        if let Some(t) = parse_css_length_to_twip(val) {
                            top_twip = t;
                        }
                    }
                    "width" => {
                        if let Some(t) = parse_css_length_to_twip(val) {
                            width_twip = t;
                        }
                    }
                    "height" => {
                        if let Some(t) = parse_css_length_to_twip(val) {
                            height_twip = t;
                        }
                    }
                    "rotation" => {
                        let clean = val.trim_end_matches("fd").trim_end_matches("deg");
                        if let Ok(deg) = clean.parse::<f64>() {
                            rotation_deg_x60k = (deg * 60_000.0).round() as i32;
                        }
                    }
                    "z-index" => {
                        z_index = val.parse::<i32>().unwrap_or(0);
                    }
                    _ => {}
                }
            }
        }
    }

    if local == "line" {
        if let (Some(from_s), Some(to_s)) = (el.attr("from"), el.attr("to")) {
            let fp: Vec<&str> = from_s.split(',').collect();
            let tp: Vec<&str> = to_s.split(',').collect();
            if fp.len() == 2 && tp.len() == 2 {
                let x0 = parse_css_length_to_twip(fp[0]).unwrap_or(Twip(0));
                let y0 = parse_css_length_to_twip(fp[1]).unwrap_or(Twip(0));
                let x1 = parse_css_length_to_twip(tp[0]).unwrap_or(Twip(1440));
                let y1 = parse_css_length_to_twip(tp[1]).unwrap_or(Twip(0));
                left_twip = Twip(x0.0.min(x1.0));
                top_twip = Twip(y0.0.min(y1.0));
                width_twip = Twip((x1.0 - x0.0).abs().max(20));
                height_twip = Twip((y1.0 - y0.0).abs().max(20));
            }
        }
    }

    let filled = !matches!(el.attr("filled"), Some("f" | "false" | "0"));
    let mut fill_hex = if filled {
        el.attr("fillcolor")
            .and_then(normalize_vml_color)
            .or_else(|| Some("FFFFFF".to_string()))
    } else {
        None
    };
    let stroked = !matches!(el.attr("stroked"), Some("f" | "false" | "0"));
    let stroke_hex = if stroked {
        el.attr("strokecolor")
            .and_then(normalize_vml_color)
            .or_else(|| Some("000000".to_string()))
    } else {
        None
    };
    let stroke_width_twip = el
        .attr("strokeweight")
        .and_then(parse_css_length_to_twip)
        .unwrap_or(Twip(15));

    let mut image_rel_id = None;
    let mut wordart_string = None;
    let mut textbox_paragraphs = Vec::new();

    for ch in el.child_elements() {
        match ch.local_name() {
            "fill" => {
                if matches!(ch.attr("on"), Some("f" | "false")) {
                    fill_hex = None;
                } else if let Some(c) = ch.attr("color").and_then(normalize_vml_color) {
                    fill_hex = Some(c);
                }
            }
            "imagedata" => {
                image_rel_id = local_attr(ch, "id").map(str::to_string);
            }
            "textpath" => {
                primitive = VmlPrimitiveKind::WordArtTextPath;
                wordart_string = ch.attr("string").map(str::to_string);
            }
            "textbox" => {
                collect_vml_txbx_paragraphs(ch, &mut textbox_paragraphs);
            }
            _ => {}
        }
    }

    Some(VmlShapeModel {
        id,
        primitive,
        left_twip,
        top_twip,
        width_twip,
        height_twip,
        rotation_deg_x60k,
        is_floating,
        z_index,
        fill_hex,
        stroke_hex,
        stroke_width_twip,
        image_rel_id,
        wordart_string,
        textbox_paragraphs,
    })
}

fn collect_vml_txbx_paragraphs(el: &XmlElement, out: &mut Vec<String>) {
    if el.local_name() == "p" {
        let mut buf = String::new();
        collect_wt_only(el, &mut buf);
        out.push(buf);
        return;
    }
    for ch in el.child_elements() {
        collect_vml_txbx_paragraphs(ch, out);
    }
}

fn collect_wt_only(el: &XmlElement, buf: &mut String) {
    if el.local_name() == "t" {
        for n in &el.children {
            if let XmlNode::Text(t) = n {
                buf.push_str(t);
            }
        }
    }
    for ch in el.child_elements() {
        collect_wt_only(ch, buf);
    }
}

pub fn extract_all_vml_shapes(root: &XmlElement) -> Vec<VmlShapeModel> {
    let mut out = Vec::new();
    collect_vml_rec(root, &mut out);
    out
}

fn collect_vml_rec(el: &XmlElement, out: &mut Vec<VmlShapeModel>) {
    if let Some(s) = parse_vml_shape_element(el) {
        out.push(s);
    }
    for ch in el.child_elements() {
        collect_vml_rec(ch, out);
    }
}

pub fn convert_vml_shape_to_drawing_scene(vml: &VmlShapeModel, numeric_id: u32) -> DrawingScene {
    let prst = match vml.primitive {
        VmlPrimitiveKind::RoundRect => "roundRect",
        VmlPrimitiveKind::Oval => "ellipse",
        VmlPrimitiveKind::Line => "line",
        _ => "rect",
    };
    let cx_emu = (vml.width_twip.0.max(20) as i64) * 635;
    let cy_emu = (vml.height_twip.0.max(20) as i64) * 635;
    let fill_xml = match &vml.fill_hex {
        Some(hex) => format!("<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>", hex),
        None => "<a:noFill/>".to_string(),
    };
    let ln_w_emu = (vml.stroke_width_twip.0.max(1) as i64) * 635;
    let stroke_xml = match &vml.stroke_hex {
        Some(hex) => format!(
            "<a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></a:ln>",
            ln_w_emu, hex
        ),
        None => String::new(),
    };
    let mut txbx_paras = String::new();
    if let Some(wa) = &vml.wordart_string {
        txbx_paras.push_str(&format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", xml_esc(wa)));
    }
    for pt in &vml.textbox_paragraphs {
        txbx_paras.push_str(&format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", xml_esc(pt)));
    }
    let txbx_xml = if txbx_paras.is_empty() {
        String::new()
    } else {
        format!(
            "<wps:txbx><w:txbxContent>{}</w:txbxContent></wps:txbx>",
            txbx_paras
        )
    };
    let xml = format!(
        "<w:drawing xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"><wp:inline><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"{nm}\"/><a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"><wps:wsp><wps:spPr><a:xfrm rot=\"{rot}\"><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"{prst}\"><a:avLst/></a:prstGeom>{fill}{stroke}</wps:spPr>{txbx}<wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing>",
        cx = cx_emu,
        cy = cy_emu,
        id = numeric_id,
        nm = xml_esc(&vml.id),
        rot = vml.rotation_deg_x60k,
        prst = prst,
        fill = fill_xml,
        stroke = stroke_xml,
        txbx = txbx_xml,
    );
    let fallback_scene = || {
        let w_tw = docx4_units::Emu(cx_emu).round_to_twip().max(Twip(20));
        let h_tw = docx4_units::Emu(cy_emu).round_to_twip().max(Twip(20));
        DrawingScene {
            extent_width: w_tw,
            extent_height: h_tw,
            domain_bounds: docx4_units::AabbTwip::from_xywh(Twip::ZERO, Twip::ZERO, w_tw, h_tw),
            summary_flags: 0,
            shapes: Vec::new(),
        }
    };
    match parse_xml_bytes(xml.as_bytes(), &XmlLimits::default()) {
        Ok(doc) => parse_drawing_scene(&doc.root).unwrap_or_else(fallback_scene),
        Err(_) => fallback_scene(),
    }
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildingBlockEntry {
    pub name: String,
    pub gallery: Option<String>,
    pub category: Option<String>,
    pub description: Option<String>,
    pub guid: Option<String>,
    pub plain_text: String,
    pub body_xml: Vec<XmlElement>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlossaryCatalog {
    pub entries: Vec<BuildingBlockEntry>,
}

pub fn parse_glossary_document_xml(bytes: &[u8], limits: &XmlLimits) -> Option<GlossaryCatalog> {
    let doc = parse_xml_bytes(bytes, limits).ok()?;
    let mut entries = Vec::new();
    for ch in doc.root.child_elements() {
        if ch.local_name() == "docParts" {
            for dp in ch.child_elements() {
                if dp.local_name() != "docPart" {
                    continue;
                }
                let mut name = String::new();
                let mut gallery = None;
                let mut category = None;
                let mut description = None;
                let mut guid = None;
                let mut body_xml = Vec::new();
                let mut plain_text = String::new();

                for sub in dp.child_elements() {
                    if sub.local_name() == "docPartPr" {
                        for p in sub.child_elements() {
                            match p.local_name() {
                                "name" => name = local_attr(p, "val").unwrap_or("").to_string(),
                                "description" => {
                                    description = local_attr(p, "val").map(str::to_string)
                                }
                                "guid" => guid = local_attr(p, "val").map(str::to_string),
                                "category" => {
                                    for csub in p.child_elements() {
                                        if csub.local_name() == "name" {
                                            category = local_attr(csub, "val").map(str::to_string);
                                        } else if csub.local_name() == "gallery" {
                                            gallery = local_attr(csub, "val").map(str::to_string);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    } else if sub.local_name() == "docPartBody" {
                        let mut buf = String::new();
                        collect_wt_only(sub, &mut buf);
                        plain_text = buf;
                        for blk in sub.child_elements() {
                            body_xml.push(blk.clone());
                        }
                    }
                }
                entries.push(BuildingBlockEntry {
                    name,
                    gallery,
                    category,
                    description,
                    guid,
                    plain_text,
                    body_xml,
                });
            }
        }
    }
    Some(GlossaryCatalog { entries })
}

#[derive(Debug, Clone)]
pub struct CustomXmlItem {
    pub part_path: String,
    pub item_id_guid: Option<String>,
    pub schema_uris: Vec<String>,
    pub root: XmlElement,
}

pub fn parse_custom_xml_entries<'a, I>(entries: I, limits: &XmlLimits) -> Vec<CustomXmlItem>
where
    I: IntoIterator<Item = (&'a str, &'a [u8])> + Clone,
{
    let mut props_by_num: BTreeMap<String, (Option<String>, Vec<String>)> = BTreeMap::new();
    for (name, payload_bytes) in entries.clone() {
        if let Some(rest) = name.strip_prefix("customXml/itemProps") {
            if let Some(num) = rest.strip_suffix(".xml") {
                if let Ok(pdoc) = parse_xml_bytes(payload_bytes, limits) {
                    let guid = local_attr(&pdoc.root, "itemID")
                        .or_else(|| local_attr(&pdoc.root, "itemId"))
                        .map(|s| s.trim().to_ascii_uppercase());
                    let mut schemas = Vec::new();
                    for ch in pdoc.root.child_elements() {
                        if ch.local_name() == "schemaRefs" {
                            for sr in ch.child_elements() {
                                if let Some(u) = local_attr(sr, "uri") {
                                    schemas.push(u.to_string());
                                }
                            }
                        }
                    }
                    props_by_num.insert(num.to_string(), (guid, schemas));
                }
            }
        }
    }

    let mut out = Vec::new();
    for (name, payload_bytes) in entries {
        if let Some(rest) = name.strip_prefix("customXml/item") {
            if rest.starts_with("Props") {
                continue;
            }
            if let Some(num) = rest.strip_suffix(".xml") {
                if let Ok(idoc) = parse_xml_bytes(payload_bytes, limits) {
                    let (guid, schemas) = props_by_num.remove(num).unwrap_or((None, Vec::new()));
                    out.push(CustomXmlItem {
                        part_path: name.to_string(),
                        item_id_guid: guid,
                        schema_uris: schemas,
                        root: idoc.root,
                    });
                }
            }
        }
    }
    out
}
