// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use crate::{XmlDocument, XmlElement, XmlError, XmlNode};

pub const NS_MC_2006: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

#[derive(Debug, Clone)]
pub struct McCapabilityProfile {
    pub understood_uris: BTreeSet<String>,
    pub understood_prefixes_fallback: BTreeSet<String>,
    pub strip_ignorable_attributes: bool,
}

impl Default for McCapabilityProfile {
    fn default() -> Self {
        Self::word_2024_desktop()
    }
}

impl McCapabilityProfile {
    pub fn word_2007_baseline() -> Self {
        let mut uris = BTreeSet::new();
        for u in [
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            "http://schemas.openxmlformats.org/drawingml/2006/main",
            "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
            "http://schemas.openxmlformats.org/drawingml/2006/picture",
            "http://schemas.openxmlformats.org/drawingml/2006/chart",
            "http://schemas.openxmlformats.org/officeDocument/2006/math",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            "urn:schemas-microsoft-com:vml",
            "urn:schemas-microsoft-com:office:office",
            "urn:schemas-microsoft-com:office:word",
        ] {
            uris.insert(u.to_string());
        }
        let mut pfxs = BTreeSet::new();
        for p in ["w", "a", "wp", "pic", "c", "m", "r", "v", "o", "w10"] {
            pfxs.insert(p.to_string());
        }
        Self {
            understood_uris: uris,
            understood_prefixes_fallback: pfxs,
            strip_ignorable_attributes: false,
        }
    }

    pub fn word_2024_desktop() -> Self {
        let mut base = Self::word_2007_baseline();
        for u in [
            "http://schemas.microsoft.com/office/word/2010/wordml",
            "http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing",
            "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
            "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup",
            "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas",
            "http://schemas.microsoft.com/office/word/2012/wordml",
            "http://schemas.microsoft.com/office/word/2015/wordml/symex",
            "http://schemas.microsoft.com/office/word/2016/wordml/cid",
            "http://schemas.microsoft.com/office/word/2018/wordml/cex",
            "http://schemas.microsoft.com/office/drawing/2010/main",
            "http://schemas.microsoft.com/office/drawing/2014/chartex",
        ] {
            base.understood_uris.insert(u.to_string());
        }
        for p in [
            "w14", "wp14", "wps", "wpg", "wpc", "w15", "w16se", "w16cid", "w16", "w16cex",
            "w16sdtdh", "a14", "cx",
        ] {
            base.understood_prefixes_fallback.insert(p.to_string());
        }
        base
    }

    pub fn understands_prefix(&self, prefix: &str, scope_ns: &BTreeMap<String, String>) -> bool {
        if let Some(uri) = scope_ns.get(prefix) {
            if self.understood_uris.contains(uri) {
                return true;
            }
        }
        self.understood_prefixes_fallback.contains(prefix)
    }
}

#[derive(Debug, Clone, Default)]
struct McScopeFrame {
    ns_map: BTreeMap<String, String>,
    ignorable_prefixes: BTreeSet<String>,
    process_content_specs: Vec<(String, String)>,
}

impl McScopeFrame {
    fn child_frame(&self, el: &XmlElement) -> Result<Self, XmlError> {
        let mut next = self.clone();
        for (k, v) in &el.attrs {
            if k == "xmlns" {
                next.ns_map.insert(String::new(), v.clone());
            } else if let Some(pfx) = k.strip_prefix("xmlns:") {
                next.ns_map.insert(pfx.to_string(), v.clone());
            }
        }
        for (k, v) in &el.attrs {
            if is_mc_attr(k, "Ignorable", &next.ns_map) {
                for tok in v.split_whitespace() {
                    next.ignorable_prefixes.insert(tok.to_string());
                }
            } else if is_mc_attr(k, "ProcessContent", &next.ns_map) {
                for tok in v.split_whitespace() {
                    if let Some((p, loc)) = tok.split_once(':') {
                        next.process_content_specs
                            .push((p.to_string(), loc.to_string()));
                    }
                }
            }
        }
        Ok(next)
    }
}

fn is_mc_attr(qname: &str, want_local: &str, ns_map: &BTreeMap<String, String>) -> bool {
    if let Some((pfx, loc)) = qname.split_once(':') {
        if loc != want_local {
            return false;
        }
        if pfx == "mc" {
            return ns_map.get("mc").is_none_or(|u| u == NS_MC_2006);
        }
        ns_map.get(pfx).is_some_and(|u| u == NS_MC_2006)
    } else {
        false
    }
}

fn is_mc_element(el: &XmlElement, want_local: &str, ns_map: &BTreeMap<String, String>) -> bool {
    let pfx = el.prefix();
    let loc = el.local_name();
    if loc != want_local {
        return false;
    }
    if pfx == "mc" {
        return ns_map.get("mc").is_none_or(|u| u == NS_MC_2006);
    }
    ns_map.get(pfx).is_some_and(|u| u == NS_MC_2006)
}

pub fn preprocess_markup_compatibility(
    doc: &XmlDocument,
    profile: &McCapabilityProfile,
) -> Result<XmlDocument, XmlError> {
    let init_frame = McScopeFrame::default();
    let mut transformed = transform_element_mc(&doc.root, &init_frame, profile)?;
    let root = if transformed.len() == 1 {
        match transformed.remove(0) {
            XmlNode::Element(e) => e,
            XmlNode::Text(_) => return Err(XmlError::MalformedSyntax("MC produced text root")),
        }
    } else {
        return Err(XmlError::MalformedSyntax("MC collapsed root element"));
    };
    Ok(XmlDocument {
        declaration: doc.declaration.clone(),
        root_namespaces: doc.root_namespaces.clone(),
        root,
    })
}

fn transform_element_mc(
    el: &XmlElement,
    parent_scope: &McScopeFrame,
    profile: &McCapabilityProfile,
) -> Result<Vec<XmlNode>, XmlError> {
    let scope = parent_scope.child_frame(el)?;

    for (k, v) in &el.attrs {
        if is_mc_attr(k, "MustUnderstand", &scope.ns_map) {
            for pfx in v.split_whitespace() {
                if !profile.understands_prefix(pfx, &scope.ns_map) {
                    return Err(XmlError::MalformedSyntax(
                        "mc:MustUnderstand namespace unsupported",
                    ));
                }
            }
        }
    }

    if is_mc_element(el, "AlternateContent", &scope.ns_map) {
        return resolve_alternate_content(el, &scope, profile);
    }

    let pfx = el.prefix();
    if !pfx.is_empty()
        && scope.ignorable_prefixes.contains(pfx)
        && !profile.understands_prefix(pfx, &scope.ns_map)
    {
        let unwrap_children = scope
            .process_content_specs
            .iter()
            .any(|(sp, sl)| sp == pfx && (sl == "*" || sl == el.local_name()));
        if unwrap_children {
            let mut lifted = Vec::new();
            for ch in &el.children {
                match ch {
                    XmlNode::Element(ce) => {
                        lifted.extend(transform_element_mc(ce, &scope, profile)?);
                    }
                    XmlNode::Text(t) => lifted.push(XmlNode::Text(t.clone())),
                }
            }
            return Ok(lifted);
        }
        return Ok(Vec::new());
    }

    let mut out_el = XmlElement::new(el.qname.clone());
    for (k, v) in &el.attrs {
        if profile.strip_ignorable_attributes {
            if let Some((apfx, _)) = k.split_once(':') {
                if apfx != "xmlns"
                    && scope.ignorable_prefixes.contains(apfx)
                    && !profile.understands_prefix(apfx, &scope.ns_map)
                {
                    continue;
                }
            }
        }
        out_el.attrs.push((k.clone(), v.clone()));
    }
    for ch in &el.children {
        match ch {
            XmlNode::Element(ce) => {
                let mapped = transform_element_mc(ce, &scope, profile)?;
                out_el.children.extend(mapped);
            }
            XmlNode::Text(t) => out_el.children.push(XmlNode::Text(t.clone())),
        }
    }
    Ok(vec![XmlNode::Element(out_el)])
}

fn resolve_alternate_content(
    alt_el: &XmlElement,
    parent_scope: &McScopeFrame,
    profile: &McCapabilityProfile,
) -> Result<Vec<XmlNode>, XmlError> {
    let mut fallback_branch: Option<&XmlElement> = None;
    for ch in alt_el.child_elements() {
        let branch_scope = parent_scope.child_frame(ch)?;
        if is_mc_element(ch, "Choice", &branch_scope.ns_map) {
            let req = ch
                .attr("Requires")
                .or_else(|| ch.attr_by_local("Requires"))
                .ok_or(XmlError::MalformedSyntax(
                    "mc:Choice missing Requires attribute",
                ))?;
            let all_ok = !req.trim().is_empty()
                && req
                    .split_whitespace()
                    .all(|pfx| profile.understands_prefix(pfx, &branch_scope.ns_map));
            if all_ok {
                return expand_branch_children(ch, &branch_scope, profile);
            }
        } else if is_mc_element(ch, "Fallback", &branch_scope.ns_map) {
            if fallback_branch.is_some() {
                return Err(XmlError::MalformedSyntax("multiple mc:Fallback elements"));
            }
            fallback_branch = Some(ch);
        }
    }
    if let Some(fb) = fallback_branch {
        let fb_scope = parent_scope.child_frame(fb)?;
        return expand_branch_children(fb, &fb_scope, profile);
    }
    Ok(Vec::new())
}

fn expand_branch_children(
    branch: &XmlElement,
    scope: &McScopeFrame,
    profile: &McCapabilityProfile,
) -> Result<Vec<XmlNode>, XmlError> {
    let mut out = Vec::new();
    for ch in &branch.children {
        match ch {
            XmlNode::Element(ce) => {
                out.extend(transform_element_mc(ce, scope, profile)?);
            }
            XmlNode::Text(t) => {
                if !t.trim().is_empty() {
                    out.push(XmlNode::Text(t.clone()));
                }
            }
        }
    }
    Ok(out)
}
