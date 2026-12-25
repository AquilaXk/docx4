// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::symbols::{lookup_accent_char, lookup_math_control_word, lookup_nary_operator};
use crate::{FractionKind, LimitLocation, MathExpr, MathNode, MathRun, MathStyleVariant};

pub fn parse_unicodemath_to_omml(input: &str) -> MathExpr {
    let mut p = UnicodeMathParser::new(input.trim());
    MathExpr {
        nodes: p.parse_expr_until(None),
    }
}

struct UnicodeMathParser {
    chars: Vec<char>,
    pos: usize,
}

impl UnicodeMathParser {
    fn new(src: &str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_spaces(&mut self) {
        while self.peek() == Some(' ') {
            self.pos += 1;
        }
    }

    fn parse_expr_until(&mut self, stop: Option<char>) -> Vec<MathNode> {
        let mut items: Vec<MathNode> = Vec::new();
        while let Some(c) = self.peek() {
            if Some(c) == stop || (stop.is_some() && matches!(c, '&' | '@')) {
                break;
            }
            if c == ' ' {
                self.pos += 1;
                continue;
            }
            if c == '/' && !items.is_empty() {
                self.pos += 1;
                let num_atom = match items.pop() {
                    Some(a) => a,
                    None => continue,
                };
                let num = unwrap_parens_if_delim(num_atom);
                let den = match self.parse_scripted_term() {
                    Some(d) => unwrap_parens_if_delim(d),
                    None => Vec::new(),
                };
                items.push(MathNode::Fraction {
                    kind: FractionKind::Bar,
                    num,
                    den,
                });
                continue;
            }
            match self.parse_scripted_term() {
                Some(t) => items.push(t),
                None => break,
            }
        }
        items
    }

    fn parse_scripted_term(&mut self) -> Option<MathNode> {
        let base = self.parse_atom()?;
        let mut sub_opt: Option<Vec<MathNode>> = None;
        let mut sup_opt: Option<Vec<MathNode>> = None;

        loop {
            match self.peek() {
                Some('_') if sub_opt.is_none() => {
                    self.pos += 1;
                    sub_opt = Some(self.parse_operand_unwrapped());
                }
                Some('^') if sup_opt.is_none() => {
                    self.pos += 1;
                    sup_opt = Some(self.parse_operand_unwrapped());
                }
                _ => break,
            }
        }

        if let MathNode::Nary { chr, lim_loc, .. } = &base {
            let nch = *chr;
            let ll = *lim_loc;
            if self.peek() == Some('\u{2592}') {
                self.pos += 1;
            }
            self.skip_spaces();
            let body = match self.parse_scripted_term() {
                Some(b) => vec![b],
                None => Vec::new(),
            };
            let sub = sub_opt.unwrap_or_default();
            let sup = sup_opt.unwrap_or_default();
            return Some(MathNode::Nary {
                chr: nch,
                lim_loc: ll,
                hide_sub: sub.is_empty(),
                hide_sup: sup.is_empty(),
                sub,
                sup,
                body,
            });
        }

        match (sub_opt, sup_opt) {
            (None, None) => Some(base),
            (Some(sub), None) => Some(MathNode::Subscript {
                base: vec![base],
                sub,
            }),
            (None, Some(sup)) => Some(MathNode::Superscript {
                base: vec![base],
                sup,
            }),
            (Some(sub), Some(sup)) => Some(MathNode::SubSuperscript {
                base: vec![base],
                sub,
                sup,
            }),
        }
    }

    fn parse_operand_unwrapped(&mut self) -> Vec<MathNode> {
        match self.parse_atom() {
            Some(a) => unwrap_parens_if_delim(a),
            None => Vec::new(),
        }
    }

    fn parse_atom(&mut self) -> Option<MathNode> {
        self.skip_spaces();
        let c = self.peek()?;
        match c {
            '(' | '[' | '{' => {
                let close = match c {
                    '(' => ')',
                    '[' => ']',
                    _ => '}',
                };
                self.pos += 1;
                let inner = self.parse_expr_until(Some(close));
                if self.peek() == Some(close) {
                    self.pos += 1;
                }
                Some(MathNode::Delimiter {
                    beg_chr: Some(c),
                    end_chr: Some(close),
                    sep_chr: '|',
                    elements: vec![inner],
                })
            }
            '"' => {
                self.pos += 1;
                let mut txt = String::new();
                while let Some(ch) = self.peek() {
                    self.pos += 1;
                    if ch == '"' {
                        break;
                    }
                    txt.push(ch);
                }
                Some(MathNode::Run(MathRun {
                    text: txt,
                    normal_text: true,
                    style_variant: MathStyleVariant::Plain,
                    ..MathRun::default()
                }))
            }
            '\u{221A}' | '\u{221B}' | '\u{221C}' => {
                self.pos += 1;
                let deg = match c {
                    '\u{221B}' => vec![MathNode::Run(MathRun {
                        text: "3".to_string(),
                        ..MathRun::default()
                    })],
                    '\u{221C}' => vec![MathNode::Run(MathRun {
                        text: "4".to_string(),
                        ..MathRun::default()
                    })],
                    _ => Vec::new(),
                };
                let rad = self.parse_radical_arg(deg);
                Some(rad)
            }
            '\u{222B}' | '\u{2211}' | '\u{220F}' => {
                self.pos += 1;
                let ll = if c == '\u{222B}' {
                    LimitLocation::SubSup
                } else {
                    LimitLocation::UnderOver
                };
                Some(MathNode::Nary {
                    chr: c,
                    lim_loc: ll,
                    hide_sub: true,
                    hide_sup: true,
                    sub: Vec::new(),
                    sup: Vec::new(),
                    body: Vec::new(),
                })
            }
            '\\' => {
                self.pos += 1;
                let mut cmd = String::new();
                while let Some(ch) = self.peek() {
                    if ch.is_ascii_alphabetic() {
                        cmd.push(ch);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                self.dispatch_unicodemath_control(&cmd)
            }
            _ => {
                if c.is_alphanumeric() {
                    let mut tok = String::new();
                    while let Some(ch) = self.peek() {
                        if ch.is_alphanumeric() || ch == '.' {
                            tok.push(ch);
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    if matches!(
                        tok.as_str(),
                        "sin" | "cos" | "tan" | "log" | "ln" | "exp" | "lim"
                    ) && self.peek() == Some('(')
                    {
                        let arg = self.parse_atom().map(|a| vec![a]).unwrap_or_default();
                        return Some(MathNode::FunctionApply {
                            func_name: vec![MathNode::Run(MathRun {
                                text: tok,
                                style_variant: MathStyleVariant::Plain,
                                ..MathRun::default()
                            })],
                            arg,
                        });
                    }
                    Some(MathNode::Run(MathRun {
                        text: tok,
                        ..MathRun::default()
                    }))
                } else {
                    self.pos += 1;
                    Some(MathNode::Run(MathRun {
                        text: c.to_string(),
                        ..MathRun::default()
                    }))
                }
            }
        }
    }

    fn parse_radical_arg(&mut self, default_deg: Vec<MathNode>) -> MathNode {
        if self.peek() == Some('(') {
            self.pos += 1;
            let first = self.parse_expr_until(Some(')'));
            if self.peek() == Some('&') {
                self.pos += 1;
                let rad = self.parse_expr_until(Some(')'));
                if self.peek() == Some(')') {
                    self.pos += 1;
                }
                return MathNode::Radical {
                    hide_degree: first.is_empty(),
                    degree: first,
                    radicand: rad,
                };
            }
            if self.peek() == Some(')') {
                self.pos += 1;
            }
            return MathNode::Radical {
                hide_degree: default_deg.is_empty(),
                degree: default_deg,
                radicand: first,
            };
        }
        let rad = self.parse_operand_unwrapped();
        MathNode::Radical {
            hide_degree: default_deg.is_empty(),
            degree: default_deg,
            radicand: rad,
        }
    }

    fn dispatch_unicodemath_control(&mut self, cmd: &str) -> Option<MathNode> {
        match cmd {
            "sqrt" => Some(self.parse_radical_arg(Vec::new())),
            "cbrt" => Some(self.parse_radical_arg(vec![MathNode::Run(MathRun {
                text: "3".to_string(),
                ..MathRun::default()
            })])),
            "matrix" => {
                if self.peek() == Some('(') {
                    self.pos += 1;
                }
                let mut rows = Vec::new();
                let mut current_row = Vec::new();
                loop {
                    let cell = self.parse_expr_until(Some(')'));
                    current_row.push(cell);
                    match self.peek() {
                        Some('&') => {
                            self.pos += 1;
                        }
                        Some('@') => {
                            self.pos += 1;
                            rows.push(current_row);
                            current_row = Vec::new();
                        }
                        Some(')') => {
                            self.pos += 1;
                            rows.push(current_row);
                            break;
                        }
                        _ => {
                            rows.push(current_row);
                            break;
                        }
                    }
                }
                Some(MathNode::Matrix { rows })
            }
            "eqarray" => {
                if self.peek() == Some('(') {
                    self.pos += 1;
                }
                let mut rows = Vec::new();
                loop {
                    let mut row_nodes = self.parse_expr_until(Some(')'));
                    while self.peek() == Some('&') {
                        self.pos += 1;
                        row_nodes.extend(self.parse_expr_until(Some(')')));
                    }
                    rows.push(row_nodes);
                    if self.peek() == Some('@') {
                        self.pos += 1;
                    } else {
                        if self.peek() == Some(')') {
                            self.pos += 1;
                        }
                        break;
                    }
                }
                Some(MathNode::EqArray { rows })
            }
            "overbar" => Some(MathNode::Bar {
                pos_top: true,
                base: self.parse_operand_unwrapped(),
            }),
            "underbar" => Some(MathNode::Bar {
                pos_top: false,
                base: self.parse_operand_unwrapped(),
            }),
            other => {
                if let Some(nch) = lookup_nary_operator(other) {
                    let ll = if matches!(other, "sum" | "prod" | "coprod" | "bigcup" | "bigcap") {
                        LimitLocation::UnderOver
                    } else {
                        LimitLocation::SubSup
                    };
                    return Some(MathNode::Nary {
                        chr: nch,
                        lim_loc: ll,
                        hide_sub: true,
                        hide_sup: true,
                        sub: Vec::new(),
                        sup: Vec::new(),
                        body: Vec::new(),
                    });
                }
                if let Some(ach) = lookup_accent_char(other) {
                    let base = self.parse_operand_unwrapped();
                    return Some(MathNode::Accent { chr: ach, base });
                }
                if let Some(sch) = lookup_math_control_word(other) {
                    return Some(MathNode::Run(MathRun {
                        text: sch.to_string(),
                        ..MathRun::default()
                    }));
                }
                Some(MathNode::Run(MathRun {
                    text: other.to_string(),
                    ..MathRun::default()
                }))
            }
        }
    }
}

fn unwrap_parens_if_delim(node: MathNode) -> Vec<MathNode> {
    match node {
        MathNode::Delimiter {
            beg_chr: Some('('),
            end_chr: Some(')'),
            mut elements,
            ..
        } if elements.len() == 1 => elements.remove(0),
        other => vec![other],
    }
}

pub fn format_omml_to_unicodemath(expr: &MathExpr) -> String {
    format_nodes_um(&expr.nodes)
}

fn wrap_if_compound(nodes: &[MathNode]) -> String {
    let s = format_nodes_um(nodes);
    let is_simple = nodes.len() == 1
        && matches!(&nodes[0], MathNode::Run(r) if r.text.chars().all(|c| c.is_alphanumeric()));
    if is_simple {
        s
    } else {
        format!("({})", s)
    }
}

fn format_nodes_um(nodes: &[MathNode]) -> String {
    let mut out = String::new();
    for n in nodes {
        out.push_str(&format_single_um(n));
    }
    out
}

fn format_single_um(node: &MathNode) -> String {
    match node {
        MathNode::Run(r) => {
            if r.normal_text {
                format!("\"{}\"", r.text)
            } else {
                r.text.clone()
            }
        }
        MathNode::Fraction { num, den, .. } => {
            format!("{}/{}", wrap_if_compound(num), wrap_if_compound(den))
        }
        MathNode::Radical {
            hide_degree,
            degree,
            radicand,
        } => {
            if *hide_degree || degree.is_empty() {
                format!("\u{221A}({})", format_nodes_um(radicand))
            } else {
                format!(
                    "\u{221A}({}&{})",
                    format_nodes_um(degree),
                    format_nodes_um(radicand)
                )
            }
        }
        MathNode::Superscript { base, sup } => {
            format!("{}^{}", wrap_if_compound(base), wrap_if_compound(sup))
        }
        MathNode::Subscript { base, sub } => {
            format!("{}_{}", wrap_if_compound(base), wrap_if_compound(sub))
        }
        MathNode::SubSuperscript { base, sub, sup } => {
            format!(
                "{}_{}^{}",
                wrap_if_compound(base),
                wrap_if_compound(sub),
                wrap_if_compound(sup)
            )
        }
        MathNode::PreSubSuperscript { sub, sup, base } => {
            format!(
                "_{}^{}{}",
                wrap_if_compound(sub),
                wrap_if_compound(sup),
                wrap_if_compound(base)
            )
        }
        MathNode::Nary {
            chr,
            hide_sub,
            hide_sup,
            sub,
            sup,
            body,
            ..
        } => {
            let mut s = chr.to_string();
            if !*hide_sub && !sub.is_empty() {
                s.push('_');
                s.push_str(&wrap_if_compound(sub));
            }
            if !*hide_sup && !sup.is_empty() {
                s.push('^');
                s.push_str(&wrap_if_compound(sup));
            }
            if !body.is_empty() {
                s.push('\u{2592}');
                s.push_str(&format_nodes_um(body));
            }
            s
        }
        MathNode::Delimiter {
            beg_chr,
            end_chr,
            sep_chr,
            elements,
        } => {
            let b = beg_chr.map(|c| c.to_string()).unwrap_or_default();
            let e = end_chr.map(|c| c.to_string()).unwrap_or_default();
            let sep = sep_chr.to_string();
            let parts: Vec<String> = elements.iter().map(|el| format_nodes_um(el)).collect();
            format!("{}{}{}", b, parts.join(&sep), e)
        }
        MathNode::Matrix { rows } | MathNode::MatrixStyled { rows, .. } => {
            let r_strs: Vec<String> = rows
                .iter()
                .map(|r| {
                    let cells: Vec<String> = r.iter().map(|c| format_nodes_um(c)).collect();
                    cells.join("&")
                })
                .collect();
            format!("\\matrix({})", r_strs.join("@"))
        }
        MathNode::Accent { chr, base } => {
            let cmd = match chr {
                '\u{0304}' => "\\bar",
                '\u{20D7}' => "\\vec",
                '\u{0303}' => "\\tilde",
                '\u{0307}' => "\\dot",
                '\u{0308}' => "\\ddot",
                _ => "\\hat",
            };
            format!("{}({})", cmd, format_nodes_um(base))
        }
        MathNode::Bar { pos_top, base } => {
            let cmd = if *pos_top { "\\overbar" } else { "\\underbar" };
            format!("{}({})", cmd, format_nodes_um(base))
        }
        MathNode::FunctionApply { func_name, arg } => {
            format!("{}({})", format_nodes_um(func_name), format_nodes_um(arg))
        }
        MathNode::EqArray { rows } | MathNode::EqArrayStyled { rows, .. } => {
            let r_strs: Vec<String> = rows.iter().map(|r| format_nodes_um(r)).collect();
            format!("\\eqarray({})", r_strs.join("@"))
        }
        MathNode::Phantom { body, .. } => format!("\\phantom({})", format_nodes_um(body)),
        MathNode::BorderBox { body, .. } => format!("\\rect({})", format_nodes_um(body)),
        MathNode::GroupChr { props, base } => {
            format!("{}({})", props.chr, format_nodes_um(base))
        }
        MathNode::LimitLower { base, lim } => {
            format!("{}↙({})", format_nodes_um(base), format_nodes_um(lim))
        }
        MathNode::LimitUpper { base, lim } => {
            format!("{}↖({})", format_nodes_um(base), format_nodes_um(lim))
        }
        MathNode::GroupBox { body } => format!("({})", format_nodes_um(body)),
    }
}
