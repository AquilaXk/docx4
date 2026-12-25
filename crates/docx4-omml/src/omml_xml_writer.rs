// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{
    FractionKind, LimitLocation, MathExpr, MathJustification, MathNode, MathPara, MathRun,
    MathStyleVariant,
};
use docx4_xml::{XmlElement, XmlNode};

pub fn serialize_omath_para_xml(para: &MathPara) -> XmlElement {
    let mut el = XmlElement::new("m:oMathPara");
    let mut pr = XmlElement::new("m:oMathParaPr");
    let mut jc = XmlElement::new("m:jc");
    let jc_str = match para.justification {
        MathJustification::CenterGroup => "centerGroup",
        MathJustification::Center => "center",
        MathJustification::Left => "left",
        MathJustification::Right => "right",
    };
    jc.attrs.push(("m:val".to_string(), jc_str.to_string()));
    pr.children.push(XmlNode::Element(jc));
    el.children.push(XmlNode::Element(pr));
    for expr in &para.expressions {
        el.children
            .push(XmlNode::Element(serialize_omath_expr_xml(expr)));
    }
    el
}

pub fn serialize_omath_expr_xml(expr: &MathExpr) -> XmlElement {
    let mut el = XmlElement::new("m:oMath");
    for n in &expr.nodes {
        el.children
            .push(XmlNode::Element(serialize_math_node_xml(n)));
    }
    el
}

pub fn serialize_omath_expr_xml_string(expr: &MathExpr) -> String {
    let mut el = serialize_omath_expr_xml(expr);
    el.attrs.push((
        "xmlns:m".to_string(),
        "http://schemas.openxmlformats.org/officeDocument/2006/math".to_string(),
    ));
    let mut out = String::new();
    docx4_xml::serialize_element(&el, &mut out);
    out
}

fn wrap_arg(tag: &str, nodes: &[MathNode]) -> XmlElement {
    let mut el = XmlElement::new(tag);
    for n in nodes {
        el.children
            .push(XmlNode::Element(serialize_math_node_xml(n)));
    }
    el
}

pub fn serialize_math_node_xml(node: &MathNode) -> XmlElement {
    match node {
        MathNode::Run(r) => serialize_math_run(r),
        MathNode::Fraction { kind, num, den } => {
            let mut f = XmlElement::new("m:f");
            if *kind != FractionKind::Bar {
                let mut fpr = XmlElement::new("m:fPr");
                let mut tp = XmlElement::new("m:type");
                let v = match kind {
                    FractionKind::Bar => "bar",
                    FractionKind::Linear => "lin",
                    FractionKind::Skewed => "skw",
                    FractionKind::NoBar => "noBar",
                };
                tp.attrs.push(("m:val".to_string(), v.to_string()));
                fpr.children.push(XmlNode::Element(tp));
                f.children.push(XmlNode::Element(fpr));
            }
            f.children.push(XmlNode::Element(wrap_arg("m:num", num)));
            f.children.push(XmlNode::Element(wrap_arg("m:den", den)));
            f
        }
        MathNode::Radical {
            hide_degree,
            degree,
            radicand,
        } => {
            let mut rad = XmlElement::new("m:rad");
            let mut rpr = XmlElement::new("m:radPr");
            if *hide_degree || degree.is_empty() {
                let mut dh = XmlElement::new("m:degHide");
                dh.attrs.push(("m:val".to_string(), "1".to_string()));
                rpr.children.push(XmlNode::Element(dh));
            }
            rad.children.push(XmlNode::Element(rpr));
            rad.children
                .push(XmlNode::Element(wrap_arg("m:deg", degree)));
            rad.children
                .push(XmlNode::Element(wrap_arg("m:e", radicand)));
            rad
        }
        MathNode::Superscript { base, sup } => {
            let mut s = XmlElement::new("m:sSup");
            s.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            s.children.push(XmlNode::Element(wrap_arg("m:sup", sup)));
            s
        }
        MathNode::Subscript { base, sub } => {
            let mut s = XmlElement::new("m:sSub");
            s.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            s.children.push(XmlNode::Element(wrap_arg("m:sub", sub)));
            s
        }
        MathNode::SubSuperscript { base, sub, sup } => {
            let mut s = XmlElement::new("m:sSubSup");
            s.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            s.children.push(XmlNode::Element(wrap_arg("m:sub", sub)));
            s.children.push(XmlNode::Element(wrap_arg("m:sup", sup)));
            s
        }
        MathNode::PreSubSuperscript { sub, sup, base } => {
            let mut s = XmlElement::new("m:sPre");
            s.children.push(XmlNode::Element(wrap_arg("m:sub", sub)));
            s.children.push(XmlNode::Element(wrap_arg("m:sup", sup)));
            s.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            s
        }
        MathNode::Nary {
            chr,
            lim_loc,
            hide_sub,
            hide_sup,
            sub,
            sup,
            body,
        } => {
            let mut n = XmlElement::new("m:nary");
            let mut npr = XmlElement::new("m:naryPr");
            let mut c = XmlElement::new("m:chr");
            c.attrs.push(("m:val".to_string(), chr.to_string()));
            npr.children.push(XmlNode::Element(c));
            let mut ll = XmlElement::new("m:limLoc");
            let lv = match lim_loc {
                LimitLocation::SubSup => "subSup",
                LimitLocation::UnderOver => "undOvr",
            };
            ll.attrs.push(("m:val".to_string(), lv.to_string()));
            npr.children.push(XmlNode::Element(ll));
            if *hide_sub || sub.is_empty() {
                let mut hs = XmlElement::new("m:subHide");
                hs.attrs.push(("m:val".to_string(), "1".to_string()));
                npr.children.push(XmlNode::Element(hs));
            }
            if *hide_sup || sup.is_empty() {
                let mut hp = XmlElement::new("m:supHide");
                hp.attrs.push(("m:val".to_string(), "1".to_string()));
                npr.children.push(XmlNode::Element(hp));
            }
            n.children.push(XmlNode::Element(npr));
            n.children.push(XmlNode::Element(wrap_arg("m:sub", sub)));
            n.children.push(XmlNode::Element(wrap_arg("m:sup", sup)));
            n.children.push(XmlNode::Element(wrap_arg("m:e", body)));
            n
        }
        MathNode::Delimiter {
            beg_chr,
            end_chr,
            sep_chr,
            elements,
        } => {
            let mut d = XmlElement::new("m:d");
            let mut dpr = XmlElement::new("m:dPr");
            let mut bc = XmlElement::new("m:begChr");
            bc.attrs.push((
                "m:val".to_string(),
                beg_chr.map(|x| x.to_string()).unwrap_or_default(),
            ));
            dpr.children.push(XmlNode::Element(bc));
            if *sep_chr != '|' {
                let mut sc = XmlElement::new("m:sepChr");
                sc.attrs.push(("m:val".to_string(), sep_chr.to_string()));
                dpr.children.push(XmlNode::Element(sc));
            }
            let mut ec = XmlElement::new("m:endChr");
            ec.attrs.push((
                "m:val".to_string(),
                end_chr.map(|x| x.to_string()).unwrap_or_default(),
            ));
            dpr.children.push(XmlNode::Element(ec));
            d.children.push(XmlNode::Element(dpr));
            for elem in elements {
                d.children.push(XmlNode::Element(wrap_arg("m:e", elem)));
            }
            d
        }
        MathNode::Matrix { rows } => {
            let mut m = XmlElement::new("m:m");
            for row in rows {
                let mut mr = XmlElement::new("m:mr");
                for cell in row {
                    mr.children.push(XmlNode::Element(wrap_arg("m:e", cell)));
                }
                m.children.push(XmlNode::Element(mr));
            }
            m
        }
        MathNode::Accent { chr, base } => {
            let mut a = XmlElement::new("m:acc");
            let mut apr = XmlElement::new("m:accPr");
            let mut c = XmlElement::new("m:chr");
            c.attrs.push(("m:val".to_string(), chr.to_string()));
            apr.children.push(XmlNode::Element(c));
            a.children.push(XmlNode::Element(apr));
            a.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            a
        }
        MathNode::Bar { pos_top, base } => {
            let mut b = XmlElement::new("m:bar");
            let mut bpr = XmlElement::new("m:barPr");
            let mut pos = XmlElement::new("m:pos");
            pos.attrs.push((
                "m:val".to_string(),
                if *pos_top { "top" } else { "bot" }.to_string(),
            ));
            bpr.children.push(XmlNode::Element(pos));
            b.children.push(XmlNode::Element(bpr));
            b.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            b
        }
        MathNode::FunctionApply { func_name, arg } => {
            let mut fn_el = XmlElement::new("m:func");
            fn_el
                .children
                .push(XmlNode::Element(wrap_arg("m:fName", func_name)));
            fn_el.children.push(XmlNode::Element(wrap_arg("m:e", arg)));
            fn_el
        }
        MathNode::EqArray { rows } => {
            let mut eq = XmlElement::new("m:eqArr");
            for r in rows {
                eq.children.push(XmlNode::Element(wrap_arg("m:e", r)));
            }
            eq
        }
        MathNode::EqArrayStyled { rows, .. } => {
            let mut eq = XmlElement::new("m:eqArr");
            for r in rows {
                eq.children.push(XmlNode::Element(wrap_arg("m:e", r)));
            }
            eq
        }
        MathNode::MatrixStyled { rows, .. } => {
            let mut m = XmlElement::new("m:m");
            for row in rows {
                let mut mr = XmlElement::new("m:mr");
                for cell in row {
                    mr.children.push(XmlNode::Element(wrap_arg("m:e", cell)));
                }
                m.children.push(XmlNode::Element(mr));
            }
            m
        }
        MathNode::Phantom { props, body } => {
            let mut ph = XmlElement::new("m:phant");
            let mut pr = XmlElement::new("m:phantPr");
            if !props.show {
                let mut s = XmlElement::new("m:show");
                s.attrs.push(("m:val".to_string(), "0".to_string()));
                pr.children.push(XmlNode::Element(s));
            }
            if props.zero_wid {
                pr.children
                    .push(XmlNode::Element(XmlElement::new("m:zeroWid")));
            }
            if props.zero_asc {
                pr.children
                    .push(XmlNode::Element(XmlElement::new("m:zeroAsc")));
            }
            if props.zero_desc {
                pr.children
                    .push(XmlNode::Element(XmlElement::new("m:zeroDesc")));
            }
            ph.children.push(XmlNode::Element(pr));
            ph.children.push(XmlNode::Element(wrap_arg("m:e", body)));
            ph
        }
        MathNode::BorderBox { props, body } => {
            let mut bb = XmlElement::new("m:borderBox");
            let mut pr = XmlElement::new("m:borderBoxPr");
            for (flag, tag) in [
                (props.hide_top, "m:hideTop"),
                (props.hide_bot, "m:hideBot"),
                (props.hide_left, "m:hideLeft"),
                (props.hide_right, "m:hideRight"),
                (props.strike_h, "m:strikeH"),
                (props.strike_v, "m:strikeV"),
                (props.strike_bltr, "m:strikeBLTR"),
                (props.strike_tlbr, "m:strikeTLBR"),
            ] {
                if flag {
                    pr.children.push(XmlNode::Element(XmlElement::new(tag)));
                }
            }
            bb.children.push(XmlNode::Element(pr));
            bb.children.push(XmlNode::Element(wrap_arg("m:e", body)));
            bb
        }
        MathNode::GroupChr { props, base } => {
            let mut gc = XmlElement::new("m:groupChr");
            let mut pr = XmlElement::new("m:groupChrPr");
            let mut c = XmlElement::new("m:chr");
            c.attrs.push(("m:val".to_string(), props.chr.to_string()));
            pr.children.push(XmlNode::Element(c));
            let mut pos = XmlElement::new("m:pos");
            pos.attrs.push((
                "m:val".to_string(),
                if props.pos_top { "top" } else { "bot" }.to_string(),
            ));
            pr.children.push(XmlNode::Element(pos));
            gc.children.push(XmlNode::Element(pr));
            gc.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            gc
        }
        MathNode::LimitLower { base, lim } => {
            let mut el = XmlElement::new("m:limLow");
            el.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            el.children.push(XmlNode::Element(wrap_arg("m:lim", lim)));
            el
        }
        MathNode::LimitUpper { base, lim } => {
            let mut el = XmlElement::new("m:limUpp");
            el.children.push(XmlNode::Element(wrap_arg("m:e", base)));
            el.children.push(XmlNode::Element(wrap_arg("m:lim", lim)));
            el
        }
        MathNode::GroupBox { body } => {
            let mut bx = XmlElement::new("m:box");
            bx.children.push(XmlNode::Element(wrap_arg("m:e", body)));
            bx
        }
    }
}

fn serialize_math_run(r: &MathRun) -> XmlElement {
    let mut run = XmlElement::new("m:r");
    if r.normal_text || r.style_variant != MathStyleVariant::AutoMathItalic {
        let mut rpr = XmlElement::new("m:rPr");
        if r.normal_text {
            rpr.children
                .push(XmlNode::Element(XmlElement::new("m:nor")));
        }
        if r.style_variant != MathStyleVariant::AutoMathItalic {
            let mut sty = XmlElement::new("m:sty");
            let v = match r.style_variant {
                MathStyleVariant::Plain => "p",
                MathStyleVariant::Bold => "b",
                MathStyleVariant::Italic => "i",
                MathStyleVariant::BoldItalic => "bi",
                MathStyleVariant::AutoMathItalic => "i",
            };
            sty.attrs.push(("m:val".to_string(), v.to_string()));
            rpr.children.push(XmlNode::Element(sty));
        }
        run.children.push(XmlNode::Element(rpr));
    }
    let mut t = XmlElement::new("m:t");
    t.children.push(XmlNode::Text(r.text.clone()));
    run.children.push(XmlNode::Element(t));
    run
}
