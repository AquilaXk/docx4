// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 Part 1 §22.1 Office Math (`m:oMath` / `m:oMathPara`) XML AST parser.

use crate::*;
use docx4_xml::XmlElement;

/// Parses `<m:oMathPara>` into a display equation paragraph.
pub fn parse_omath_para(el: &XmlElement) -> Option<MathPara> {
    if el.local_name() != "oMathPara" {
        return None;
    }
    let mut justification = MathJustification::Center;
    let mut expressions = Vec::new();

    for c in el.child_elements() {
        match c.local_name() {
            "oMathParaPr" => {
                for pc in c.child_elements() {
                    if pc.local_name() == "jc" {
                        justification = match pc.attr_by_local("val") {
                            Some("left") => MathJustification::Left,
                            Some("right") => MathJustification::Right,
                            Some("centerGroup") => MathJustification::CenterGroup,
                            _ => MathJustification::Center,
                        };
                    }
                }
            }
            "oMath" => {
                if let Some(expr) = parse_omath_expr(c) {
                    expressions.push(expr);
                }
            }
            _ => {}
        }
    }

    if expressions.is_empty() {
        return None;
    }
    Some(MathPara {
        justification,
        expressions,
    })
}

/// Parses `<m:oMath>` into a structured `MathExpr` AST.
pub fn parse_omath_expr(el: &XmlElement) -> Option<MathExpr> {
    if el.local_name() != "oMath" {
        return None;
    }
    let nodes = parse_math_children(el);
    Some(MathExpr { nodes })
}

/// Extracts searchable plain text + canonical operator tokens from an `<m:oMath>` or `<m:oMathPara>` XML subtree
/// so `BlockSummaryMask` Bloom signatures and `InvertedBitmapIndex` index mathematical variables & operators.
pub fn extract_omml_plain_tokens(el: &XmlElement) -> String {
    let mut out = String::new();
    let mut stack = vec![el];
    while let Some(cur) = stack.pop() {
        match cur.local_name() {
            "t" => {
                let txt = cur.text_concat();
                if !txt.is_empty() {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(&txt);
                }
            }
            "f" => out.push_str(" frac "),
            "rad" => out.push_str(" sqrt "),
            "nary" => {
                out.push_str(" nary ");
                if let Some(pr) = cur.child_elements().find(|c| c.local_name() == "naryPr") {
                    if let Some(ch_el) = pr.child_elements().find(|c| c.local_name() == "chr") {
                        if let Some(v) = ch_el.attr_by_local("val") {
                            out.push_str(v);
                            out.push(' ');
                        }
                    } else {
                        out.push_str("∑ ");
                    }
                }
            }
            "m" => out.push_str(" matrix "),
            _ => {}
        }
        let ch: Vec<&XmlElement> = cur.child_elements().collect();
        for sub in ch.into_iter().rev() {
            stack.push(sub);
        }
    }
    out
}

pub const MAX_OMML_DEPTH: u8 = 64;

fn parse_math_children(container: &XmlElement) -> Vec<MathNode> {
    parse_math_children_bounded(container, 0)
}

fn parse_math_children_bounded(container: &XmlElement, depth: u8) -> Vec<MathNode> {
    if depth >= MAX_OMML_DEPTH {
        return Vec::new();
    }
    let mut out = Vec::new();
    for c in container.child_elements() {
        if let Some(n) = parse_math_node_bounded(c, depth.saturating_add(1)) {
            out.push(n);
        }
    }
    out
}

fn parse_arg_slot_bounded(parent: &XmlElement, local_tag: &str, depth: u8) -> Vec<MathNode> {
    if depth >= MAX_OMML_DEPTH {
        return Vec::new();
    }
    parent
        .child_elements()
        .find(|c| c.local_name() == local_tag)
        .map(|c| parse_math_children_bounded(c, depth.saturating_add(1)))
        .unwrap_or_default()
}

fn parse_math_node_bounded(el: &XmlElement, depth: u8) -> Option<MathNode> {
    if depth > MAX_OMML_DEPTH {
        return None;
    }
    match el.local_name() {
        "r" => {
            let mut text = String::new();
            let mut normal_text = false;
            let mut style_variant = MathStyleVariant::AutoMathItalic;
            let mut color_hex = None;
            let mut size_hps = None;

            for c in el.child_elements() {
                match c.local_name() {
                    "t" => text.push_str(&c.text_concat()),
                    "rPr" if c.prefix() == "m" || c.prefix().is_empty() => {
                        for mc in c.child_elements() {
                            match mc.local_name() {
                                "nor" => {
                                    normal_text = mc.attr_by_local("val") != Some("0")
                                        && mc.attr_by_local("val") != Some("off");
                                }
                                "sty" => {
                                    style_variant = match mc.attr_by_local("val") {
                                        Some("p") => MathStyleVariant::Plain,
                                        Some("b") => MathStyleVariant::Bold,
                                        Some("i") => MathStyleVariant::Italic,
                                        Some("bi") => MathStyleVariant::BoldItalic,
                                        _ => MathStyleVariant::AutoMathItalic,
                                    };
                                }
                                _ => {}
                            }
                        }
                    }
                    "rPr" if c.prefix() == "w" => {
                        for wc in c.child_elements() {
                            match wc.local_name() {
                                "color" => {
                                    if let Some(v) = wc.attr_by_local("val") {
                                        if v != "auto" && v.len() == 6 {
                                            color_hex = Some(v.to_string());
                                        }
                                    }
                                }
                                "sz" => {
                                    size_hps = wc
                                        .attr_by_local("val")
                                        .and_then(|v| v.parse::<i32>().ok())
                                        .map(HalfPt);
                                }
                                "b" if style_variant == MathStyleVariant::AutoMathItalic => {
                                    style_variant = MathStyleVariant::BoldItalic;
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            Some(MathNode::Run(MathRun {
                text,
                normal_text,
                style_variant,
                color_hex,
                size_hps,
            }))
        }
        "f" => {
            let mut kind = FractionKind::Bar;
            if let Some(fpr) = el.child_elements().find(|c| c.local_name() == "fPr") {
                if let Some(tp) = fpr.child_elements().find(|c| c.local_name() == "type") {
                    kind = match tp.attr_by_local("val") {
                        Some("skw") => FractionKind::Skewed,
                        Some("lin") => FractionKind::Linear,
                        Some("noBar") => FractionKind::NoBar,
                        _ => FractionKind::Bar,
                    };
                }
            }
            Some(MathNode::Fraction {
                kind,
                num: parse_arg_slot_bounded(el, "num", depth),
                den: parse_arg_slot_bounded(el, "den", depth),
            })
        }
        "rad" => {
            let mut hide_degree = false;
            if let Some(rpr) = el.child_elements().find(|c| c.local_name() == "radPr") {
                if let Some(dh) = rpr.child_elements().find(|c| c.local_name() == "degHide") {
                    hide_degree = dh.attr_by_local("val") != Some("0")
                        && dh.attr_by_local("val") != Some("off");
                }
            }
            let degree = parse_arg_slot_bounded(el, "deg", depth);
            if degree.is_empty() {
                hide_degree = true;
            }
            Some(MathNode::Radical {
                hide_degree,
                degree,
                radicand: parse_arg_slot_bounded(el, "e", depth),
            })
        }
        "sSup" => Some(MathNode::Superscript {
            base: parse_arg_slot_bounded(el, "e", depth),
            sup: parse_arg_slot_bounded(el, "sup", depth),
        }),
        "sSub" => Some(MathNode::Subscript {
            base: parse_arg_slot_bounded(el, "e", depth),
            sub: parse_arg_slot_bounded(el, "sub", depth),
        }),
        "sSubSup" => Some(MathNode::SubSuperscript {
            base: parse_arg_slot_bounded(el, "e", depth),
            sub: parse_arg_slot_bounded(el, "sub", depth),
            sup: parse_arg_slot_bounded(el, "sup", depth),
        }),
        "sPre" => Some(MathNode::PreSubSuperscript {
            sub: parse_arg_slot_bounded(el, "sub", depth),
            sup: parse_arg_slot_bounded(el, "sup", depth),
            base: parse_arg_slot_bounded(el, "e", depth),
        }),
        "nary" => {
            let mut chr = '∑';
            let mut lim_loc: Option<LimitLocation> = None;
            let mut hide_sub = false;
            let mut hide_sup = false;
            if let Some(npr) = el.child_elements().find(|c| c.local_name() == "naryPr") {
                for nc in npr.child_elements() {
                    match nc.local_name() {
                        "chr" => {
                            if let Some(v) = nc.attr_by_local("val") {
                                if let Some(ch) = v.chars().next() {
                                    chr = ch;
                                }
                            }
                        }
                        "limLoc" => {
                            lim_loc = match nc.attr_by_local("val") {
                                Some("subSup") => Some(LimitLocation::SubSup),
                                _ => Some(LimitLocation::UnderOver),
                            };
                        }
                        "subHide" => {
                            hide_sub = nc.attr_by_local("val") != Some("0")
                                && nc.attr_by_local("val") != Some("off");
                        }
                        "supHide" => {
                            hide_sup = nc.attr_by_local("val") != Some("0")
                                && nc.attr_by_local("val") != Some("off");
                        }
                        _ => {}
                    }
                }
            }
            let resolved_loc = lim_loc.unwrap_or({
                if matches!(chr, '∫' | '∬' | '∭' | '∮') {
                    LimitLocation::SubSup
                } else {
                    LimitLocation::UnderOver
                }
            });
            Some(MathNode::Nary {
                chr,
                lim_loc: resolved_loc,
                hide_sub,
                hide_sup,
                sub: parse_arg_slot_bounded(el, "sub", depth),
                sup: parse_arg_slot_bounded(el, "sup", depth),
                body: parse_arg_slot_bounded(el, "e", depth),
            })
        }
        "d" => {
            let mut beg_chr = Some('(');
            let mut end_chr = Some(')');
            let mut sep_chr = '|';
            if let Some(dpr) = el.child_elements().find(|c| c.local_name() == "dPr") {
                for dc in dpr.child_elements() {
                    match dc.local_name() {
                        "begChr" => {
                            beg_chr = match dc.attr_by_local("val") {
                                Some("") => None,
                                Some(s) => s.chars().next(),
                                None => Some('('),
                            };
                        }
                        "endChr" => {
                            end_chr = match dc.attr_by_local("val") {
                                Some("") => None,
                                Some(s) => s.chars().next(),
                                None => Some(')'),
                            };
                        }
                        "sepChr" => {
                            if let Some(c) = dc.attr_by_local("val").and_then(|s| s.chars().next())
                            {
                                sep_chr = c;
                            }
                        }
                        _ => {}
                    }
                }
            }
            let elements: Vec<Vec<MathNode>> = el
                .child_elements()
                .filter(|c| c.local_name() == "e")
                .map(|c| parse_math_children_bounded(c, depth.saturating_add(1)))
                .collect();
            Some(MathNode::Delimiter {
                beg_chr,
                end_chr,
                sep_chr,
                elements,
            })
        }
        "m" => {
            let props = matrix_eqarr::parse_matrix_properties(el);
            let mut rows = Vec::new();
            for mr in el.child_elements().filter(|c| c.local_name() == "mr") {
                let cells: Vec<Vec<MathNode>> = mr
                    .child_elements()
                    .filter(|c| c.local_name() == "e")
                    .map(|c| parse_math_children_bounded(c, depth.saturating_add(1)))
                    .collect();
                if !cells.is_empty() {
                    rows.push(cells);
                }
            }
            if props == MatrixProperties::default() {
                Some(MathNode::Matrix { rows })
            } else {
                Some(MathNode::MatrixStyled { props, rows })
            }
        }
        "acc" => {
            let mut chr = '^';
            if let Some(apr) = el.child_elements().find(|c| c.local_name() == "accPr") {
                if let Some(ce) = apr.child_elements().find(|c| c.local_name() == "chr") {
                    if let Some(c) = ce.attr_by_local("val").and_then(|s| s.chars().next()) {
                        chr = c;
                    }
                }
            }
            Some(MathNode::Accent {
                chr,
                base: parse_arg_slot_bounded(el, "e", depth),
            })
        }
        "bar" => {
            let mut pos_top = true;
            if let Some(bpr) = el.child_elements().find(|c| c.local_name() == "barPr") {
                if let Some(pe) = bpr.child_elements().find(|c| c.local_name() == "pos") {
                    pos_top = pe.attr_by_local("val") != Some("bot");
                }
            }
            Some(MathNode::Bar {
                pos_top,
                base: parse_arg_slot_bounded(el, "e", depth),
            })
        }
        "func" => Some(MathNode::FunctionApply {
            func_name: parse_arg_slot_bounded(el, "fName", depth),
            arg: parse_arg_slot_bounded(el, "e", depth),
        }),
        "eqArr" => {
            let props = matrix_eqarr::parse_eqarr_properties(el);
            let rows: Vec<Vec<MathNode>> = el
                .child_elements()
                .filter(|c| c.local_name() == "e")
                .map(|c| parse_math_children_bounded(c, depth.saturating_add(1)))
                .collect();
            if props == EqArrayProperties::default() {
                Some(MathNode::EqArray { rows })
            } else {
                Some(MathNode::EqArrayStyled { props, rows })
            }
        }
        "phant" => Some(MathNode::Phantom {
            props: matrix_eqarr::parse_phantom_properties(el),
            body: parse_arg_slot_bounded(el, "e", depth),
        }),
        "borderBox" => Some(MathNode::BorderBox {
            props: matrix_eqarr::parse_border_box_properties(el),
            body: parse_arg_slot_bounded(el, "e", depth),
        }),
        "groupChr" => Some(MathNode::GroupChr {
            props: matrix_eqarr::parse_group_chr_properties(el),
            base: parse_arg_slot_bounded(el, "e", depth),
        }),
        "limLow" => Some(MathNode::LimitLower {
            base: parse_arg_slot_bounded(el, "e", depth),
            lim: parse_arg_slot_bounded(el, "lim", depth),
        }),
        "limUpp" => Some(MathNode::LimitUpper {
            base: parse_arg_slot_bounded(el, "e", depth),
            lim: parse_arg_slot_bounded(el, "lim", depth),
        }),
        "box" => Some(MathNode::GroupBox {
            body: parse_arg_slot_bounded(el, "e", depth),
        }),
        _ => None,
    }
}
