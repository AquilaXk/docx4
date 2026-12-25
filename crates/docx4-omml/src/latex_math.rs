// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::symbols::{
    lookup_accent_char, lookup_math_control_word, lookup_nary_operator, reverse_accent_macro,
    reverse_lookup_latex_macro, reverse_nary_macro,
};
use crate::{FractionKind, LimitLocation, MathExpr, MathNode, MathRun, MathStyleVariant};

pub fn parse_latex_math_to_omml(input: &str) -> MathExpr {
    let mut trimmed = input.trim();
    if let Some(inner) = trimmed
        .strip_prefix("$$")
        .and_then(|s| s.strip_suffix("$$"))
    {
        trimmed = inner.trim();
    } else if let Some(inner) = trimmed.strip_prefix('$').and_then(|s| s.strip_suffix('$')) {
        trimmed = inner.trim();
    } else if let Some(inner) = trimmed
        .strip_prefix("\\[")
        .and_then(|s| s.strip_suffix("\\]"))
    {
        trimmed = inner.trim();
    } else if let Some(inner) = trimmed
        .strip_prefix("\\(")
        .and_then(|s| s.strip_suffix("\\)"))
    {
        trimmed = inner.trim();
    }
    let mut parser = LatexParser::new(trimmed);
    MathExpr {
        nodes: parser.parse_sequence(None),
    }
}

struct LatexParser<'a> {
    chars: Vec<char>,
    pos: usize,
    _marker: &'a str,
}

impl<'a> LatexParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            _marker: src,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn starts_with_str(&self, s: &str) -> bool {
        let target: Vec<char> = s.chars().collect();
        self.chars.get(self.pos..self.pos + target.len()) == Some(target.as_slice())
    }

    fn parse_sequence(&mut self, stop_cmd: Option<&str>) -> Vec<MathNode> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            let c = match self.peek() {
                Some(ch) => ch,
                None => break,
            };
            if c == '}' {
                break;
            }
            if let Some(sc) = stop_cmd {
                if self.starts_with_str(sc) {
                    break;
                }
            }
            if let Some(node) = self.parse_scripted_atom() {
                out.push(node);
            } else {
                break;
            }
        }
        coalesce_adjacent_runs(out)
    }

    fn parse_braced_group(&mut self) -> Vec<MathNode> {
        self.skip_ws();
        if self.peek() == Some('{') {
            self.pos += 1;
            let nodes = self.parse_sequence(None);
            if self.peek() == Some('}') {
                self.pos += 1;
            }
            nodes
        } else {
            match self.parse_primary_atom() {
                Some(n) => vec![n],
                None => Vec::new(),
            }
        }
    }

    fn parse_bracket_opt(&mut self) -> Option<Vec<MathNode>> {
        self.skip_ws();
        if self.peek() == Some('[') {
            self.pos += 1;
            let mut inner = String::new();
            let mut depth = 1i32;
            while let Some(ch) = self.peek() {
                self.pos += 1;
                if ch == '[' {
                    depth += 1;
                } else if ch == ']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                inner.push(ch);
            }
            Some(parse_latex_math_to_omml(&inner).nodes)
        } else {
            None
        }
    }

    fn parse_scripted_atom(&mut self) -> Option<MathNode> {
        let base = self.parse_primary_atom()?;
        let mut sub_opt: Option<Vec<MathNode>> = None;
        let mut sup_opt: Option<Vec<MathNode>> = None;

        loop {
            self.skip_ws();
            match self.peek() {
                Some('_') if sub_opt.is_none() => {
                    self.pos += 1;
                    sub_opt = Some(self.parse_braced_group());
                }
                Some('^') if sup_opt.is_none() => {
                    self.pos += 1;
                    sup_opt = Some(self.parse_braced_group());
                }
                _ => break,
            }
        }

        if let MathNode::Nary {
            chr, lim_loc, body, ..
        } = &base
        {
            if sub_opt.is_some() || sup_opt.is_some() || body.is_empty() {
                let sub = sub_opt.unwrap_or_default();
                let sup = sup_opt.unwrap_or_default();
                let next_body = if body.is_empty() {
                    self.parse_nary_integrand()
                } else {
                    body.clone()
                };
                return Some(MathNode::Nary {
                    chr: *chr,
                    lim_loc: *lim_loc,
                    hide_sub: sub.is_empty(),
                    hide_sup: sup.is_empty(),
                    sub,
                    sup,
                    body: next_body,
                });
            }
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

    fn parse_nary_integrand(&mut self) -> Vec<MathNode> {
        let mut body = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None | Some('}') | Some('+') | Some('-') | Some('=') => {
                    if !body.is_empty() {
                        break;
                    }
                    if matches!(self.peek(), None | Some('}')) {
                        break;
                    }
                }
                _ => {}
            }
            if self.starts_with_str("\\right") || self.starts_with_str("\\end") {
                break;
            }
            match self.parse_scripted_atom() {
                Some(n) => body.push(n),
                None => break,
            }
        }
        coalesce_adjacent_runs(body)
    }

    fn read_command_name(&mut self) -> String {
        let mut cmd = String::new();
        if let Some(ch) = self.peek() {
            if !ch.is_ascii_alphabetic() {
                self.pos += 1;
                cmd.push(ch);
                return cmd;
            }
        }
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphabetic() {
                cmd.push(ch);
                self.pos += 1;
            } else {
                break;
            }
        }
        cmd
    }

    fn parse_primary_atom(&mut self) -> Option<MathNode> {
        self.skip_ws();
        let ch = self.peek()?;
        if ch == '{' {
            let grp = self.parse_braced_group();
            if grp.len() == 1 {
                return grp.into_iter().next();
            }
            return Some(MathNode::GroupBox { body: grp });
        }
        if ch == '\\' {
            self.pos += 1;
            let cmd = self.read_command_name();
            return self.dispatch_command(&cmd);
        }
        self.pos += 1;
        Some(MathNode::Run(MathRun {
            text: ch.to_string(),
            ..MathRun::default()
        }))
    }

    fn dispatch_command(&mut self, cmd: &str) -> Option<MathNode> {
        match cmd {
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let num = self.parse_braced_group();
                let den = self.parse_braced_group();
                Some(MathNode::Fraction {
                    kind: FractionKind::Bar,
                    num,
                    den,
                })
            }
            "binom" => {
                let num = self.parse_braced_group();
                let den = self.parse_braced_group();
                Some(MathNode::Delimiter {
                    beg_chr: Some('('),
                    end_chr: Some(')'),
                    sep_chr: '|',
                    elements: vec![vec![MathNode::Fraction {
                        kind: FractionKind::NoBar,
                        num,
                        den,
                    }]],
                })
            }
            "sqrt" => {
                let deg = self.parse_bracket_opt().unwrap_or_default();
                let rad = self.parse_braced_group();
                Some(MathNode::Radical {
                    hide_degree: deg.is_empty(),
                    degree: deg,
                    radicand: rad,
                })
            }
            "overline" => Some(MathNode::Bar {
                pos_top: true,
                base: self.parse_braced_group(),
            }),
            "underline" => Some(MathNode::Bar {
                pos_top: false,
                base: self.parse_braced_group(),
            }),
            "text" | "textrm" | "mbox" => {
                let txt = extract_plain_group_text(&self.parse_braced_group());
                Some(MathNode::Run(MathRun {
                    text: txt,
                    normal_text: true,
                    style_variant: MathStyleVariant::Plain,
                    ..MathRun::default()
                }))
            }
            "mathrm" | "operatorname" => {
                let txt = extract_plain_group_text(&self.parse_braced_group());
                Some(MathNode::Run(MathRun {
                    text: txt,
                    normal_text: false,
                    style_variant: MathStyleVariant::Plain,
                    ..MathRun::default()
                }))
            }
            "mathbf" | "boldsymbol" => {
                let txt = extract_plain_group_text(&self.parse_braced_group());
                Some(MathNode::Run(MathRun {
                    text: txt,
                    normal_text: false,
                    style_variant: MathStyleVariant::Bold,
                    ..MathRun::default()
                }))
            }
            "left" => {
                self.skip_ws();
                let beg = self.read_delim_char();
                let body = self.parse_sequence(Some("\\right"));
                if self.starts_with_str("\\right") {
                    self.pos += 6;
                }
                self.skip_ws();
                let end = self.read_delim_char();
                Some(MathNode::Delimiter {
                    beg_chr: beg,
                    end_chr: end,
                    sep_chr: '|',
                    elements: vec![body],
                })
            }
            "begin" => {
                let env_name = extract_plain_group_text(&self.parse_braced_group());
                self.parse_environment(&env_name)
            }
            "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan"
            | "sinh" | "cosh" | "tanh" | "ln" | "log" | "exp" | "det" | "gcd" | "max" | "min"
            | "sup" | "inf" | "lim" => {
                let fname = vec![MathNode::Run(MathRun {
                    text: cmd.to_string(),
                    style_variant: MathStyleVariant::Plain,
                    ..MathRun::default()
                })];
                self.skip_ws();
                if matches!(self.peek(), Some('_') | Some('^')) {
                    return fname.into_iter().next();
                }
                let arg = match self.parse_scripted_atom() {
                    Some(a) => vec![a],
                    None => Vec::new(),
                };
                Some(MathNode::FunctionApply {
                    func_name: fname,
                    arg,
                })
            }
            "{" | "}" | "|" | "%" | "&" | "#" | "_" => Some(MathNode::Run(MathRun {
                text: cmd.to_string(),
                ..MathRun::default()
            })),
            "," | ";" | ":" | "!" | "quad" | "qquad" => Some(MathNode::Run(MathRun {
                text: " ".to_string(),
                normal_text: true,
                ..MathRun::default()
            })),
            other => {
                if let Some(nary_ch) = lookup_nary_operator(other) {
                    let lim_loc =
                        if matches!(other, "sum" | "prod" | "coprod" | "bigcup" | "bigcap") {
                            LimitLocation::UnderOver
                        } else {
                            LimitLocation::SubSup
                        };
                    return Some(MathNode::Nary {
                        chr: nary_ch,
                        lim_loc,
                        hide_sub: true,
                        hide_sup: true,
                        sub: Vec::new(),
                        sup: Vec::new(),
                        body: Vec::new(),
                    });
                }
                if let Some(acc_ch) = lookup_accent_char(other) {
                    let base = self.parse_braced_group();
                    return Some(MathNode::Accent { chr: acc_ch, base });
                }
                if let Some(sym_ch) = lookup_math_control_word(other) {
                    return Some(MathNode::Run(MathRun {
                        text: sym_ch.to_string(),
                        ..MathRun::default()
                    }));
                }
                Some(MathNode::Run(MathRun {
                    text: other.to_string(),
                    style_variant: MathStyleVariant::Plain,
                    ..MathRun::default()
                }))
            }
        }
    }

    fn read_delim_char(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        if c == '.' {
            return None;
        }
        if c == '\\' {
            let cmd = self.read_command_name();
            return match cmd.as_str() {
                "{" | "lbrace" => Some('{'),
                "}" | "rbrace" => Some('}'),
                "|" | "Vert" => Some('\u{2016}'),
                "langle" => Some('\u{27E8}'),
                "rangle" => Some('\u{27E9}'),
                "lfloor" => Some('\u{230A}'),
                "rfloor" => Some('\u{230B}'),
                "lceil" => Some('\u{2308}'),
                "rceil" => Some('\u{2309}'),
                _ => None,
            };
        }
        Some(c)
    }

    fn parse_environment(&mut self, env: &str) -> Option<MathNode> {
        let end_tag = format!("\\end{{{}}}", env);
        let mut raw_body = String::new();
        while !self.starts_with_str(&end_tag) {
            match self.peek() {
                Some(c) => {
                    raw_body.push(c);
                    self.pos += 1;
                }
                None => break,
            }
        }
        if self.starts_with_str(&end_tag) {
            self.pos += end_tag.chars().count();
        }

        if matches!(env, "aligned" | "align" | "align*" | "eqnarray") {
            let rows: Vec<Vec<MathNode>> = raw_body
                .split("\\\\")
                .map(str::trim)
                .filter(|r| !r.is_empty())
                .map(|r| parse_latex_math_to_omml(&r.replace('&', "")).nodes)
                .collect();
            return Some(MathNode::EqArray { rows });
        }

        let rows: Vec<Vec<Vec<MathNode>>> = raw_body
            .split("\\\\")
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(|row_str| {
                row_str
                    .split('&')
                    .map(|cell| parse_latex_math_to_omml(cell.trim()).nodes)
                    .collect()
            })
            .collect();
        let mat = MathNode::Matrix { rows };
        let (beg, end) = match env {
            "pmatrix" => (Some('('), Some(')')),
            "bmatrix" => (Some('['), Some(']')),
            "Bmatrix" => (Some('{'), Some('}')),
            "vmatrix" => (Some('|'), Some('|')),
            "Vmatrix" => (Some('\u{2016}'), Some('\u{2016}')),
            "cases" => (Some('{'), None),
            _ => return Some(mat),
        };
        Some(MathNode::Delimiter {
            beg_chr: beg,
            end_chr: end,
            sep_chr: '|',
            elements: vec![vec![mat]],
        })
    }
}

fn coalesce_adjacent_runs(nodes: Vec<MathNode>) -> Vec<MathNode> {
    let mut out: Vec<MathNode> = Vec::with_capacity(nodes.len());
    for n in nodes {
        if let MathNode::Run(r) = n {
            if let Some(MathNode::Run(prev)) = out.last_mut() {
                if prev.normal_text == r.normal_text
                    && prev.style_variant == r.style_variant
                    && prev.color_hex == r.color_hex
                    && prev.size_hps == r.size_hps
                {
                    prev.text.push_str(&r.text);
                    continue;
                }
            }
            out.push(MathNode::Run(r));
        } else {
            out.push(n);
        }
    }
    out
}

fn extract_plain_group_text(nodes: &[MathNode]) -> String {
    let mut s = String::new();
    for n in nodes {
        if let MathNode::Run(r) = n {
            s.push_str(&r.text);
        }
    }
    s
}

pub fn format_omml_to_latex(expr: &MathExpr) -> String {
    format_nodes_latex(&expr.nodes)
}

fn format_nodes_latex(nodes: &[MathNode]) -> String {
    let mut out = String::new();
    for n in nodes {
        out.push_str(&format_single_node_latex(n));
    }
    out
}

fn format_single_node_latex(node: &MathNode) -> String {
    match node {
        MathNode::Run(r) => {
            if r.normal_text {
                return format!("\\text{{{}}}", r.text);
            }
            let mut buf = String::new();
            for ch in r.text.chars() {
                if let Some(mac) = reverse_lookup_latex_macro(ch) {
                    buf.push_str(mac);
                    buf.push(' ');
                } else {
                    buf.push(ch);
                }
            }
            let trimmed = buf.trim_end().to_string();
            match r.style_variant {
                MathStyleVariant::Bold | MathStyleVariant::BoldItalic => {
                    format!("\\mathbf{{{}}}", trimmed)
                }
                _ => trimmed,
            }
        }
        MathNode::Fraction { kind, num, den } => {
            let n = format_nodes_latex(num);
            let d = format_nodes_latex(den);
            if *kind == FractionKind::NoBar {
                format!("\\binom{{{}}}{{{}}}", n, d)
            } else {
                format!("\\frac{{{}}}{{{}}}", n, d)
            }
        }
        MathNode::Radical {
            hide_degree,
            degree,
            radicand,
        } => {
            let r = format_nodes_latex(radicand);
            if *hide_degree || degree.is_empty() {
                format!("\\sqrt{{{}}}", r)
            } else {
                format!("\\sqrt[{}]{{{}}}", format_nodes_latex(degree), r)
            }
        }
        MathNode::Superscript { base, sup } => {
            format!(
                "{{{}}}^{{{}}}",
                format_nodes_latex(base),
                format_nodes_latex(sup)
            )
        }
        MathNode::Subscript { base, sub } => {
            format!(
                "{{{}}}_{{{}}}",
                format_nodes_latex(base),
                format_nodes_latex(sub)
            )
        }
        MathNode::SubSuperscript { base, sub, sup } => {
            format!(
                "{{{}}}_{{{}}}^{{{}}}",
                format_nodes_latex(base),
                format_nodes_latex(sub),
                format_nodes_latex(sup)
            )
        }
        MathNode::PreSubSuperscript { sub, sup, base } => {
            format!(
                "{{}}_{{{}}}^{{{}}}{{{}}}",
                format_nodes_latex(sub),
                format_nodes_latex(sup),
                format_nodes_latex(base)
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
            let op = reverse_nary_macro(*chr).unwrap_or("\\int");
            let mut s = String::from(op);
            if !*hide_sub && !sub.is_empty() {
                s.push_str(&format!("_{{{}}}", format_nodes_latex(sub)));
            }
            if !*hide_sup && !sup.is_empty() {
                s.push_str(&format!("^{{{}}}", format_nodes_latex(sup)));
            }
            if !body.is_empty() {
                s.push(' ');
                s.push_str(&format_nodes_latex(body));
            }
            s
        }
        MathNode::Delimiter {
            beg_chr,
            end_chr,
            sep_chr,
            elements,
        } => {
            if elements.len() == 1 && elements[0].len() == 1 {
                if let MathNode::Matrix { rows } = &elements[0][0] {
                    let env = match (*beg_chr, *end_chr) {
                        (Some('('), Some(')')) => "pmatrix",
                        (Some('['), Some(']')) => "bmatrix",
                        (Some('{'), Some('}')) => "Bmatrix",
                        (Some('|'), Some('|')) => "vmatrix",
                        (Some('{'), None) => "cases",
                        _ => "matrix",
                    };
                    return format_matrix_env(env, rows);
                }
            }
            let b = match beg_chr {
                Some('{') => "\\{".to_string(),
                Some(c) => c.to_string(),
                None => ".".to_string(),
            };
            let e = match end_chr {
                Some('}') => "\\}".to_string(),
                Some(c) => c.to_string(),
                None => ".".to_string(),
            };
            let sep = format!(" {} ", sep_chr);
            let inner: Vec<String> = elements.iter().map(|el| format_nodes_latex(el)).collect();
            format!("\\left{}{}\\right{}", b, inner.join(&sep), e)
        }
        MathNode::Matrix { rows } | MathNode::MatrixStyled { rows, .. } => {
            format_matrix_env("matrix", rows)
        }
        MathNode::Accent { chr, base } => {
            format!(
                "{}{{{}}}",
                reverse_accent_macro(*chr),
                format_nodes_latex(base)
            )
        }
        MathNode::Bar { pos_top, base } => {
            let cmd = if *pos_top {
                "\\overline"
            } else {
                "\\underline"
            };
            format!("{}{{{}}}", cmd, format_nodes_latex(base))
        }
        MathNode::FunctionApply { func_name, arg } => {
            let fn_txt = extract_plain_group_text(func_name);
            let prefix = if matches!(
                fn_txt.as_str(),
                "sin" | "cos" | "tan" | "ln" | "log" | "exp" | "lim" | "max" | "min" | "det"
            ) {
                format!("\\{}", fn_txt)
            } else {
                format!("\\operatorname{{{}}}", fn_txt)
            };
            format!("{} {}", prefix, format_nodes_latex(arg))
        }
        MathNode::EqArray { rows } | MathNode::EqArrayStyled { rows, .. } => {
            let lines: Vec<String> = rows.iter().map(|r| format_nodes_latex(r)).collect();
            format!("\\begin{{aligned}}{}\\end{{aligned}}", lines.join(" \\\\ "))
        }
        MathNode::Phantom { body, .. } => format!("\\phantom{{{}}}", format_nodes_latex(body)),
        MathNode::BorderBox { body, .. } => format!("\\boxed{{{}}}", format_nodes_latex(body)),
        MathNode::GroupChr { props, base } => {
            let cmd = if props.pos_top {
                "\\overbrace"
            } else {
                "\\underbrace"
            };
            format!("{}{{{}}}", cmd, format_nodes_latex(base))
        }
        MathNode::LimitLower { base, lim } => {
            format!(
                "\\underset{{{}}}{{{}}}",
                format_nodes_latex(lim),
                format_nodes_latex(base)
            )
        }
        MathNode::LimitUpper { base, lim } => {
            format!(
                "\\overset{{{}}}{{{}}}",
                format_nodes_latex(lim),
                format_nodes_latex(base)
            )
        }
        MathNode::GroupBox { body } => format!("{{{}}}", format_nodes_latex(body)),
    }
}

fn format_matrix_env(env: &str, rows: &[Vec<Vec<MathNode>>]) -> String {
    let r_strs: Vec<String> = rows
        .iter()
        .map(|row| {
            let cells: Vec<String> = row.iter().map(|c| format_nodes_latex(c)).collect();
            cells.join(" & ")
        })
        .collect();
    format!(
        "\\begin{{{}}}{}\\end{{{}}}",
        env,
        r_strs.join(" \\\\ "),
        env
    )
}
