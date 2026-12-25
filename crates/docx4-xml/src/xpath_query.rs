// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use crate::{XmlElement, XmlError, XmlNode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XPathAxis {
    Child,
    DescendantOrSelf,
    Attribute,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XPathPredicate {
    Index1Based(usize),
    AttrEquals {
        attr_name: String,
        expected: String,
    },
    HasAttr(String),
    ChildTextEquals {
        child_name: String,
        expected: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XPathStep {
    pub axis: XPathAxis,
    pub prefix: Option<String>,
    pub local_name: String,
    pub predicates: Vec<XPathPredicate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledXPath {
    pub absolute: bool,
    pub steps: Vec<XPathStep>,
}

pub fn parse_prefix_mappings(mapping_str: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut rest = mapping_str.trim();
    while !rest.is_empty() {
        if let Some(after_xmlns) = rest.strip_prefix("xmlns:") {
            if let Some(eq_idx) = after_xmlns.find('=') {
                let pfx = after_xmlns[..eq_idx].trim();
                let val_rest = after_xmlns[eq_idx + 1..].trim_start();
                if let Some(q) = val_rest.chars().next() {
                    if q == '\'' || q == '"' {
                        if let Some(end_q) = val_rest[1..].find(q) {
                            let uri = &val_rest[1..1 + end_q];
                            map.insert(pfx.to_string(), uri.to_string());
                            rest = val_rest[2 + end_q..].trim_start();
                            continue;
                        }
                    }
                }
            }
        }
        match rest.find(char::is_whitespace) {
            Some(ws) => rest = rest[ws..].trim_start(),
            None => break,
        }
    }
    map
}

pub fn compile_xpath(expr: &str) -> Result<CompiledXPath, XmlError> {
    let s = expr.trim();
    if s.is_empty() {
        return Err(XmlError::MalformedSyntax("empty XPath expression"));
    }
    let absolute = s.starts_with('/');
    let mut i = 0usize;
    let bytes = s.as_bytes();
    let mut steps = Vec::new();

    while i < bytes.len() {
        let mut axis = XPathAxis::Child;
        if s[i..].starts_with("//") {
            axis = XPathAxis::DescendantOrSelf;
            i += 2;
        } else if bytes[i] == b'/' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'@' {
            axis = XPathAxis::Attribute;
            i += 1;
        }
        let name_start = i;
        while i < bytes.len() && bytes[i] != b'/' && bytes[i] != b'[' {
            i += 1;
        }
        let raw_name = s[name_start..i].trim();
        if raw_name.is_empty() {
            return Err(XmlError::MalformedSyntax("empty XPath step name"));
        }
        let (prefix, local_name) = match raw_name.split_once(':') {
            Some((p, l)) => (Some(p.to_string()), l.to_string()),
            None => (None, raw_name.to_string()),
        };

        let mut predicates = Vec::new();
        while i < bytes.len() && bytes[i] == b'[' {
            i += 1;
            let close_rel = s[i..]
                .find(']')
                .ok_or(XmlError::MalformedSyntax("unterminated XPath predicate"))?;
            let pred_body = s[i..i + close_rel].trim();
            predicates.push(parse_xpath_predicate(pred_body)?);
            i += close_rel + 1;
        }

        steps.push(XPathStep {
            axis,
            prefix,
            local_name,
            predicates,
        });
    }

    if steps.is_empty() {
        return Err(XmlError::MalformedSyntax("XPath contains no steps"));
    }
    Ok(CompiledXPath { absolute, steps })
}

fn parse_xpath_predicate(body: &str) -> Result<XPathPredicate, XmlError> {
    if let Ok(idx) = body.parse::<usize>() {
        if idx == 0 {
            return Err(XmlError::MalformedSyntax(
                "XPath positional index is 1-based",
            ));
        }
        return Ok(XPathPredicate::Index1Based(idx));
    }
    if let Some(attr_expr) = body.strip_prefix('@') {
        if let Some((aname, rhs)) = attr_expr.split_once('=') {
            let unquoted = unquote_xpath_literal(rhs.trim())?;
            return Ok(XPathPredicate::AttrEquals {
                attr_name: aname.trim().to_string(),
                expected: unquoted,
            });
        }
        return Ok(XPathPredicate::HasAttr(attr_expr.trim().to_string()));
    }
    if let Some((cname, rhs)) = body.split_once('=') {
        let unquoted = unquote_xpath_literal(rhs.trim())?;
        return Ok(XPathPredicate::ChildTextEquals {
            child_name: cname.trim().to_string(),
            expected: unquoted,
        });
    }
    Err(XmlError::MalformedSyntax(
        "unsupported XPath predicate syntax",
    ))
}

fn unquote_xpath_literal(lit: &str) -> Result<String, XmlError> {
    if lit.len() >= 2
        && ((lit.starts_with('\'') && lit.ends_with('\''))
            || (lit.starts_with('"') && lit.ends_with('"')))
    {
        Ok(lit[1..lit.len() - 1].to_string())
    } else {
        Err(XmlError::MalformedSyntax(
            "expected quoted XPath string literal",
        ))
    }
}

pub fn evaluate_xpath_text(
    root: &XmlElement,
    xpath_str: &str,
    prefix_mappings: &BTreeMap<String, String>,
) -> Result<Option<String>, XmlError> {
    let compiled = compile_xpath(xpath_str)?;
    let doc_ns = collect_element_xmlns(root);
    let mut current: Vec<&XmlElement> = Vec::new();

    let first = &compiled.steps[0];
    let mut step_start = 0usize;
    if compiled.absolute && first.axis == XPathAxis::Child {
        if element_matches_step_name(root, first, prefix_mappings, &doc_ns)
            && check_non_index_predicates(root, &first.predicates)
            && check_index_predicate(0, &first.predicates)
        {
            current.push(root);
            step_start = 1;
        } else {
            return Ok(None);
        }
    } else {
        current.push(root);
    }

    for (s_idx, step) in compiled.steps.iter().enumerate().skip(step_start) {
        if step.axis == XPathAxis::Attribute {
            if s_idx + 1 != compiled.steps.len() {
                return Err(XmlError::MalformedSyntax("attribute step must be terminal"));
            }
            for el in &current {
                if let Some(val) = lookup_matching_attr(el, &step.local_name) {
                    return Ok(Some(val.to_string()));
                }
            }
            return Ok(None);
        }

        let mut next_nodes: Vec<&XmlElement> = Vec::new();
        for el in &current {
            let candidates: Vec<&XmlElement> = match step.axis {
                XPathAxis::Child => el
                    .child_elements()
                    .filter(|c| element_matches_step_name(c, step, prefix_mappings, &doc_ns))
                    .collect(),
                XPathAxis::DescendantOrSelf => {
                    let mut all = Vec::new();
                    collect_descendants_matching(el, step, prefix_mappings, &doc_ns, &mut all);
                    all
                }
                XPathAxis::Attribute => Vec::new(),
            };
            let filtered: Vec<&XmlElement> = candidates
                .into_iter()
                .filter(|c| check_non_index_predicates(c, &step.predicates))
                .collect();
            for (pos0, cand) in filtered.into_iter().enumerate() {
                if check_index_predicate(pos0, &step.predicates) {
                    next_nodes.push(cand);
                }
            }
        }
        current = next_nodes;
        if current.is_empty() {
            return Ok(None);
        }
    }

    Ok(current.first().map(|el| el.text_concat()))
}

pub fn mutate_xpath_value(
    root: &mut XmlElement,
    xpath_str: &str,
    prefix_mappings: &BTreeMap<String, String>,
    new_value: &str,
) -> Result<bool, XmlError> {
    let compiled = compile_xpath(xpath_str)?;
    let doc_ns = collect_element_xmlns(root);
    let mut step_idx = 0usize;
    if compiled.absolute && compiled.steps[0].axis == XPathAxis::Child {
        if !element_matches_step_name(root, &compiled.steps[0], prefix_mappings, &doc_ns) {
            return Ok(false);
        }
        step_idx = 1;
    }
    Ok(mutate_step_recursive(
        root,
        &compiled.steps[step_idx..],
        prefix_mappings,
        &doc_ns,
        new_value,
    ))
}

fn mutate_step_recursive(
    el: &mut XmlElement,
    rem_steps: &[XPathStep],
    prefix_mappings: &BTreeMap<String, String>,
    doc_ns: &BTreeMap<String, String>,
    new_value: &str,
) -> bool {
    if rem_steps.is_empty() {
        el.children.clear();
        if !new_value.is_empty() {
            el.children.push(XmlNode::Text(new_value.to_string()));
        }
        return true;
    }
    let step = &rem_steps[0];
    if step.axis == XPathAxis::Attribute {
        for (k, v) in &mut el.attrs {
            let loc = k.split_once(':').map(|x| x.1).unwrap_or(k.as_str());
            if loc == step.local_name || step.local_name == "*" {
                *v = new_value.to_string();
                return true;
            }
        }
        el.set_attr(step.local_name.clone(), new_value.to_string());
        return true;
    }

    let mut match_ordinal = 0usize;
    for child in &mut el.children {
        if let XmlNode::Element(ce) = child {
            if element_matches_step_name(ce, step, prefix_mappings, doc_ns)
                && check_non_index_predicates(ce, &step.predicates)
            {
                let ok_idx = check_index_predicate(match_ordinal, &step.predicates);
                match_ordinal += 1;
                if ok_idx
                    && mutate_step_recursive(
                        ce,
                        &rem_steps[1..],
                        prefix_mappings,
                        doc_ns,
                        new_value,
                    )
                {
                    return true;
                }
            }
            if step.axis == XPathAxis::DescendantOrSelf
                && mutate_step_recursive(ce, rem_steps, prefix_mappings, doc_ns, new_value)
            {
                return true;
            }
        }
    }
    false
}

fn collect_element_xmlns(root: &XmlElement) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    walk_xmlns(root, &mut map);
    map
}

fn walk_xmlns(el: &XmlElement, out: &mut BTreeMap<String, String>) {
    for (k, v) in &el.attrs {
        if k == "xmlns" {
            out.entry(String::new()).or_insert_with(|| v.clone());
        } else if let Some(p) = k.strip_prefix("xmlns:") {
            out.entry(p.to_string()).or_insert_with(|| v.clone());
        }
    }
    for ch in el.child_elements() {
        walk_xmlns(ch, out);
    }
}

fn collect_descendants_matching<'a>(
    el: &'a XmlElement,
    step: &XPathStep,
    prefix_mappings: &BTreeMap<String, String>,
    doc_ns: &BTreeMap<String, String>,
    out: &mut Vec<&'a XmlElement>,
) {
    if element_matches_step_name(el, step, prefix_mappings, doc_ns) {
        out.push(el);
    }
    for ch in el.child_elements() {
        collect_descendants_matching(ch, step, prefix_mappings, doc_ns, out);
    }
}

fn element_matches_step_name(
    el: &XmlElement,
    step: &XPathStep,
    prefix_mappings: &BTreeMap<String, String>,
    doc_ns: &BTreeMap<String, String>,
) -> bool {
    if step.local_name != "*" && el.local_name() != step.local_name {
        return false;
    }
    if let Some(sp) = &step.prefix {
        if let Some(want_uri) = prefix_mappings.get(sp) {
            if let Some(el_uri) = doc_ns.get(el.prefix()) {
                return el_uri == want_uri;
            }
        }
        return el.prefix() == sp;
    }
    true
}

fn lookup_matching_attr<'a>(el: &'a XmlElement, want: &str) -> Option<&'a str> {
    if want == "*" {
        return el
            .attrs
            .iter()
            .find(|(k, _)| *k != "xmlns" && !k.starts_with("xmlns:"))
            .map(|(_, v)| v.as_str());
    }
    el.attr(want).or_else(|| el.attr_by_local(want))
}

fn check_non_index_predicates(el: &XmlElement, preds: &[XPathPredicate]) -> bool {
    for p in preds {
        match p {
            XPathPredicate::Index1Based(_) => {}
            XPathPredicate::HasAttr(a) => {
                if lookup_matching_attr(el, a).is_none() {
                    return false;
                }
            }
            XPathPredicate::AttrEquals {
                attr_name,
                expected,
            } => {
                if lookup_matching_attr(el, attr_name) != Some(expected.as_str()) {
                    return false;
                }
            }
            XPathPredicate::ChildTextEquals {
                child_name,
                expected,
            } => {
                let hit = el
                    .child_elements()
                    .find(|c| c.qname == *child_name || c.local_name() == child_name)
                    .map(|c| c.text_concat());
                if hit.as_deref() != Some(expected.as_str()) {
                    return false;
                }
            }
        }
    }
    true
}

fn check_index_predicate(zero_based_ordinal: usize, preds: &[XPathPredicate]) -> bool {
    for p in preds {
        if let XPathPredicate::Index1Based(want1) = p {
            if zero_based_ordinal + 1 != *want1 {
                return false;
            }
        }
    }
    true
}
