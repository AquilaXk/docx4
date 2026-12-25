// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{FractionKind, LimitLocation, MathExpr, MathNode, MathRun, MathStyleVariant};
use docx4_xml::{parse_xml_bytes, XmlElement, XmlLimits, XmlNode};

/// Error returned when parsing Presentation MathML into Office Math (`m:oMath`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MathMlError {
    Parse(String),
}

impl std::fmt::Display for MathMlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for MathMlError {}

impl From<MathMlError> for String {
    fn from(e: MathMlError) -> Self {
        e.to_string()
    }
}

pub fn parse_mathml_to_omml(mathml_xml: &str) -> Result<MathExpr, MathMlError> {
    let doc = parse_xml_bytes(mathml_xml.as_bytes(), &XmlLimits::default())
        .map_err(|e| MathMlError::Parse(format!("MathML parse error: {:?}", e)))?;
    Ok(parse_mathml_element(&doc.root))
}

pub fn parse_mathml_element(root: &XmlElement) -> MathExpr {
    let nodes = convert_mml_children(root);
    MathExpr { nodes }
}

fn convert_mml_children(parent: &XmlElement) -> Vec<MathNode> {
    let mut out = Vec::new();
    for ch in parent.child_elements() {
        out.extend(convert_mml_node(ch));
    }
    out
}

fn collect_xml_text(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        match ch {
            XmlNode::Text(t) => s.push_str(t),
            XmlNode::Element(sub) => s.push_str(&collect_xml_text(sub)),
        }
    }
    s
}

fn convert_mml_node(el: &XmlElement) -> Vec<MathNode> {
    match el.local_name() {
        "math" | "mrow" | "mstyle" | "mpadded" | "semantics" => convert_mml_children(el),
        "annotation" | "annotation-xml" => Vec::new(),
        "mi" | "mn" | "mo" => {
            let txt = collect_xml_text(el).trim().to_string();
            if txt.is_empty() {
                return Vec::new();
            }
            let variant = match el.attr("mathvariant") {
                Some("normal") => MathStyleVariant::Plain,
                Some("bold") => MathStyleVariant::Bold,
                Some("bold-italic") => MathStyleVariant::BoldItalic,
                _ => MathStyleVariant::AutoMathItalic,
            };
            vec![MathNode::Run(MathRun {
                text: txt,
                normal_text: false,
                style_variant: variant,
                ..MathRun::default()
            })]
        }
        "mtext" => vec![MathNode::Run(MathRun {
            text: collect_xml_text(el),
            normal_text: true,
            style_variant: MathStyleVariant::Plain,
            ..MathRun::default()
        })],
        "mfrac" => {
            let args: Vec<&XmlElement> = el.child_elements().collect();
            let num = args
                .first()
                .map(|e| convert_mml_node(e))
                .unwrap_or_default();
            let den = args.get(1).map(|e| convert_mml_node(e)).unwrap_or_default();
            let kind = if el.attr("linethickness") == Some("0") {
                FractionKind::NoBar
            } else {
                FractionKind::Bar
            };
            vec![MathNode::Fraction { kind, num, den }]
        }
        "msqrt" => vec![MathNode::Radical {
            hide_degree: true,
            degree: Vec::new(),
            radicand: convert_mml_children(el),
        }],
        "mroot" => {
            let args: Vec<&XmlElement> = el.child_elements().collect();
            let rad = args
                .first()
                .map(|e| convert_mml_node(e))
                .unwrap_or_default();
            let deg = args.get(1).map(|e| convert_mml_node(e)).unwrap_or_default();
            vec![MathNode::Radical {
                hide_degree: deg.is_empty(),
                degree: deg,
                radicand: rad,
            }]
        }
        "msup" => {
            let args: Vec<&XmlElement> = el.child_elements().collect();
            let base = args
                .first()
                .map(|e| convert_mml_node(e))
                .unwrap_or_default();
            let sup = args.get(1).map(|e| convert_mml_node(e)).unwrap_or_default();
            vec![MathNode::Superscript { base, sup }]
        }
        "msub" => {
            let args: Vec<&XmlElement> = el.child_elements().collect();
            let base = args
                .first()
                .map(|e| convert_mml_node(e))
                .unwrap_or_default();
            let sub = args.get(1).map(|e| convert_mml_node(e)).unwrap_or_default();
            vec![MathNode::Subscript { base, sub }]
        }
        "msubsup" | "munderover" => {
            let args: Vec<&XmlElement> = el.child_elements().collect();
            let base = args
                .first()
                .map(|e| convert_mml_node(e))
                .unwrap_or_default();
            let sub = args.get(1).map(|e| convert_mml_node(e)).unwrap_or_default();
            let sup = args.get(2).map(|e| convert_mml_node(e)).unwrap_or_default();
            if base.len() == 1 {
                if let MathNode::Run(r) = &base[0] {
                    let mut chars = r.text.chars();
                    if let (Some(ch), None) = (chars.next(), chars.next()) {
                        if matches!(
                            ch,
                            '\u{222B}'
                                | '\u{222E}'
                                | '\u{2211}'
                                | '\u{220F}'
                                | '\u{22C3}'
                                | '\u{22C2}'
                        ) {
                            let lim_loc = if el.local_name() == "munderover" {
                                LimitLocation::UnderOver
                            } else {
                                LimitLocation::SubSup
                            };
                            return vec![MathNode::Nary {
                                chr: ch,
                                lim_loc,
                                hide_sub: sub.is_empty(),
                                hide_sup: sup.is_empty(),
                                sub,
                                sup,
                                body: Vec::new(),
                            }];
                        }
                    }
                }
            }
            vec![MathNode::SubSuperscript { base, sub, sup }]
        }
        "mover" => {
            let args: Vec<&XmlElement> = el.child_elements().collect();
            let base = args
                .first()
                .map(|e| convert_mml_node(e))
                .unwrap_or_default();
            let over_txt = args
                .get(1)
                .map(|e| collect_xml_text(e).trim().to_string())
                .unwrap_or_default();
            if over_txt == "\u{00AF}" || over_txt == "_" || over_txt == "\u{203E}" {
                vec![MathNode::Bar {
                    pos_top: true,
                    base,
                }]
            } else {
                let chr = over_txt.chars().next().unwrap_or('^');
                vec![MathNode::Accent { chr, base }]
            }
        }
        "munder" => {
            let args: Vec<&XmlElement> = el.child_elements().collect();
            let base = args
                .first()
                .map(|e| convert_mml_node(e))
                .unwrap_or_default();
            let sub = args.get(1).map(|e| convert_mml_node(e)).unwrap_or_default();
            vec![MathNode::Subscript { base, sub }]
        }
        "mfenced" => {
            let beg = el.attr("open").unwrap_or("(").chars().next();
            let end = el.attr("close").unwrap_or(")").chars().next();
            let sep = el
                .attr("separators")
                .and_then(|s| s.chars().next())
                .unwrap_or(',');
            let elems: Vec<Vec<MathNode>> = el.child_elements().map(convert_mml_node).collect();
            vec![MathNode::Delimiter {
                beg_chr: beg,
                end_chr: end,
                sep_chr: sep,
                elements: if elems.is_empty() {
                    vec![Vec::new()]
                } else {
                    elems
                },
            }]
        }
        "mtable" => {
            let mut rows = Vec::new();
            for tr in el.child_elements() {
                if matches!(tr.local_name(), "mtr" | "mlabeledtr") {
                    let mut r = Vec::new();
                    for td in tr.child_elements() {
                        if td.local_name() == "mtd" {
                            r.push(convert_mml_children(td));
                        }
                    }
                    rows.push(r);
                }
            }
            vec![MathNode::Matrix { rows }]
        }
        "menclose" => vec![MathNode::GroupBox {
            body: convert_mml_children(el),
        }],
        _ => convert_mml_children(el),
    }
}

pub fn format_omml_to_mathml(expr: &MathExpr, display_block: bool) -> String {
    let mut math = XmlElement::new("math");
    math.attrs.push((
        "xmlns".to_string(),
        "http://www.w3.org/1998/Math/MathML".to_string(),
    ));
    if display_block {
        math.attrs
            .push(("display".to_string(), "block".to_string()));
    }
    for n in &expr.nodes {
        math.children.push(XmlNode::Element(node_to_mml(n)));
    }
    let mut out = String::new();
    docx4_xml::serialize_element(&math, &mut out);
    out
}

fn wrap_mrow(nodes: &[MathNode]) -> XmlElement {
    if nodes.len() == 1 {
        return node_to_mml(&nodes[0]);
    }
    let mut row = XmlElement::new("mrow");
    for n in nodes {
        row.children.push(XmlNode::Element(node_to_mml(n)));
    }
    row
}

fn node_to_mml(node: &MathNode) -> XmlElement {
    match node {
        MathNode::Run(r) => {
            let tag = if r.normal_text {
                "mtext"
            } else if r.text.chars().all(|c| c.is_ascii_digit() || c == '.') {
                "mn"
            } else if r.text.chars().all(|c| !c.is_alphanumeric()) {
                "mo"
            } else {
                "mi"
            };
            let mut el = XmlElement::new(tag);
            match r.style_variant {
                MathStyleVariant::Plain if tag == "mi" => {
                    el.attrs
                        .push(("mathvariant".to_string(), "normal".to_string()));
                }
                MathStyleVariant::Bold => {
                    el.attrs
                        .push(("mathvariant".to_string(), "bold".to_string()));
                }
                MathStyleVariant::BoldItalic => {
                    el.attrs
                        .push(("mathvariant".to_string(), "bold-italic".to_string()));
                }
                _ => {}
            }
            el.children.push(XmlNode::Text(r.text.clone()));
            el
        }
        MathNode::Fraction { kind, num, den } => {
            let mut f = XmlElement::new("mfrac");
            if *kind == FractionKind::NoBar {
                f.attrs.push(("linethickness".to_string(), "0".to_string()));
            }
            f.children.push(XmlNode::Element(wrap_mrow(num)));
            f.children.push(XmlNode::Element(wrap_mrow(den)));
            f
        }
        MathNode::Radical {
            hide_degree,
            degree,
            radicand,
        } => {
            if *hide_degree || degree.is_empty() {
                let mut sq = XmlElement::new("msqrt");
                for n in radicand {
                    sq.children.push(XmlNode::Element(node_to_mml(n)));
                }
                sq
            } else {
                let mut rt = XmlElement::new("mroot");
                rt.children.push(XmlNode::Element(wrap_mrow(radicand)));
                rt.children.push(XmlNode::Element(wrap_mrow(degree)));
                rt
            }
        }
        MathNode::Superscript { base, sup } => {
            let mut el = XmlElement::new("msup");
            el.children.push(XmlNode::Element(wrap_mrow(base)));
            el.children.push(XmlNode::Element(wrap_mrow(sup)));
            el
        }
        MathNode::Subscript { base, sub } => {
            let mut el = XmlElement::new("msub");
            el.children.push(XmlNode::Element(wrap_mrow(base)));
            el.children.push(XmlNode::Element(wrap_mrow(sub)));
            el
        }
        MathNode::SubSuperscript { base, sub, sup } => {
            let mut el = XmlElement::new("msubsup");
            el.children.push(XmlNode::Element(wrap_mrow(base)));
            el.children.push(XmlNode::Element(wrap_mrow(sub)));
            el.children.push(XmlNode::Element(wrap_mrow(sup)));
            el
        }
        MathNode::PreSubSuperscript { sub, sup, base } => {
            let mut el = XmlElement::new("mmultiscripts");
            el.children.push(XmlNode::Element(wrap_mrow(base)));
            el.children
                .push(XmlNode::Element(XmlElement::new("mprescripts")));
            el.children.push(XmlNode::Element(wrap_mrow(sub)));
            el.children.push(XmlNode::Element(wrap_mrow(sup)));
            el
        }
        MathNode::Nary {
            chr,
            lim_loc,
            sub,
            sup,
            body,
            ..
        } => {
            let mut row = XmlElement::new("mrow");
            let tag = match lim_loc {
                LimitLocation::UnderOver => "munderover",
                LimitLocation::SubSup => "msubsup",
            };
            let mut op_wrap = XmlElement::new(tag);
            let mut mo = XmlElement::new("mo");
            mo.children.push(XmlNode::Text(chr.to_string()));
            op_wrap.children.push(XmlNode::Element(mo));
            op_wrap.children.push(XmlNode::Element(wrap_mrow(sub)));
            op_wrap.children.push(XmlNode::Element(wrap_mrow(sup)));
            row.children.push(XmlNode::Element(op_wrap));
            if !body.is_empty() {
                row.children.push(XmlNode::Element(wrap_mrow(body)));
            }
            row
        }
        MathNode::Delimiter {
            beg_chr,
            end_chr,
            sep_chr,
            elements,
        } => {
            let mut row = XmlElement::new("mrow");
            if let Some(b) = beg_chr {
                let mut mo = XmlElement::new("mo");
                mo.children.push(XmlNode::Text(b.to_string()));
                row.children.push(XmlNode::Element(mo));
            }
            for (idx, elem) in elements.iter().enumerate() {
                if idx > 0 {
                    let mut sep = XmlElement::new("mo");
                    sep.children.push(XmlNode::Text(sep_chr.to_string()));
                    row.children.push(XmlNode::Element(sep));
                }
                row.children.push(XmlNode::Element(wrap_mrow(elem)));
            }
            if let Some(e) = end_chr {
                let mut mo = XmlElement::new("mo");
                mo.children.push(XmlNode::Text(e.to_string()));
                row.children.push(XmlNode::Element(mo));
            }
            row
        }
        MathNode::Matrix { rows } | MathNode::MatrixStyled { rows, .. } => {
            let mut tbl = XmlElement::new("mtable");
            for r in rows {
                let mut tr = XmlElement::new("mtr");
                for c in r {
                    let mut td = XmlElement::new("mtd");
                    td.children.push(XmlNode::Element(wrap_mrow(c)));
                    tr.children.push(XmlNode::Element(td));
                }
                tbl.children.push(XmlNode::Element(tr));
            }
            tbl
        }
        MathNode::Accent { chr, base } => {
            let mut ov = XmlElement::new("mover");
            ov.attrs.push(("accent".to_string(), "true".to_string()));
            ov.children.push(XmlNode::Element(wrap_mrow(base)));
            let mut mo = XmlElement::new("mo");
            mo.children.push(XmlNode::Text(chr.to_string()));
            ov.children.push(XmlNode::Element(mo));
            ov
        }
        MathNode::Bar { pos_top, base } => {
            let tag = if *pos_top { "mover" } else { "munder" };
            let mut el = XmlElement::new(tag);
            el.children.push(XmlNode::Element(wrap_mrow(base)));
            let mut mo = XmlElement::new("mo");
            mo.children.push(XmlNode::Text("\u{00AF}".to_string()));
            el.children.push(XmlNode::Element(mo));
            el
        }
        MathNode::FunctionApply { func_name, arg } => {
            let mut row = XmlElement::new("mrow");
            row.children.push(XmlNode::Element(wrap_mrow(func_name)));
            row.children.push(XmlNode::Element(wrap_mrow(arg)));
            row
        }
        MathNode::EqArray { rows } | MathNode::EqArrayStyled { rows, .. } => {
            let mut tbl = XmlElement::new("mtable");
            for r in rows {
                let mut tr = XmlElement::new("mtr");
                let mut td = XmlElement::new("mtd");
                td.children.push(XmlNode::Element(wrap_mrow(r)));
                tr.children.push(XmlNode::Element(td));
                tbl.children.push(XmlNode::Element(tr));
            }
            tbl
        }
        MathNode::Phantom { body, .. } => {
            let mut el = XmlElement::new("mphantom");
            el.children.push(XmlNode::Element(wrap_mrow(body)));
            el
        }
        MathNode::BorderBox { body, .. } => {
            let mut el = XmlElement::new("menclose");
            el.attrs.push(("notation".to_string(), "box".to_string()));
            el.children.push(XmlNode::Element(wrap_mrow(body)));
            el
        }
        MathNode::GroupChr { props, base } => {
            let tag = if props.pos_top { "mover" } else { "munder" };
            let mut el = XmlElement::new(tag);
            el.children.push(XmlNode::Element(wrap_mrow(base)));
            let mut mo = XmlElement::new("mo");
            mo.children.push(XmlNode::Text(props.chr.to_string()));
            el.children.push(XmlNode::Element(mo));
            el
        }
        MathNode::LimitLower { base, lim } => {
            let mut el = XmlElement::new("munder");
            el.children.push(XmlNode::Element(wrap_mrow(base)));
            el.children.push(XmlNode::Element(wrap_mrow(lim)));
            el
        }
        MathNode::LimitUpper { base, lim } => {
            let mut el = XmlElement::new("mover");
            el.children.push(XmlNode::Element(wrap_mrow(base)));
            el.children.push(XmlNode::Element(wrap_mrow(lim)));
            el
        }
        MathNode::GroupBox { body } => wrap_mrow(body),
    }
}
