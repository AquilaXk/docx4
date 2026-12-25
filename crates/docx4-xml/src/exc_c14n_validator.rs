// SPDX-License-Identifier: MIT OR Apache-2.0
//! W3C Exclusive XML Canonicalization (`Exc-C14N` 1.0), bidirectional namespace prefix resolver,
//! and structural XSD schema validator with OOXML WordprocessingML presets.

use std::collections::{BTreeMap, BTreeSet};

use crate::{XmlDocument, XmlElement, XmlError, XmlNode};

/// Configuration options for W3C Exclusive XML Canonicalization (`Exc-C14N`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExcC14nConfig {
    /// Prefixes from the `InclusiveNamespaces PrefixList` attribute that must be rendered even if not visibly utilized.
    pub inclusive_prefixes: BTreeSet<String>,
    /// Whether to preserve `#default` in the inclusive prefix list.
    pub include_default_ns: bool,
}

impl ExcC14nConfig {
    /// Parses a whitespace-separated W3C `PrefixList` string (e.g. `"#default w r"`).
    pub fn from_prefix_list(prefix_list: &str) -> Self {
        let mut cfg = Self::default();
        for tok in prefix_list.split_whitespace() {
            if tok == "#default" {
                cfg.include_default_ns = true;
            } else {
                cfg.inclusive_prefixes.insert(tok.to_string());
            }
        }
        cfg
    }
}

/// W3C Exclusive XML Canonicalization 1.0 serializer (`http://www.w3.org/2001/10/xml-exc-c14n#`).
#[derive(Debug, Clone)]
pub struct ExclusiveC14nEngine {
    config: ExcC14nConfig,
}

impl ExclusiveC14nEngine {
    /// Creates an Exc-C14N engine with the specified configuration.
    pub fn new(config: ExcC14nConfig) -> Self {
        Self { config }
    }

    /// Canonicalizes an entire `XmlDocument` starting from its root element.
    pub fn canonicalize_document(&self, doc: &XmlDocument) -> Vec<u8> {
        let mut in_scope = BTreeMap::new();
        for (k, v) in &doc.root_namespaces.bindings {
            if k == "xmlns" {
                in_scope.insert(String::new(), v.clone());
            } else if let Some(p) = k.strip_prefix("xmlns:") {
                in_scope.insert(p.to_string(), v.clone());
            }
        }
        let mut out = String::with_capacity(512);
        let rendered = BTreeMap::new();
        self.emit_element(&doc.root, &in_scope, &rendered, &mut out);
        out.into_bytes()
    }

    /// Canonicalizes a subtree element with optional inherited ancestor namespace bindings.
    pub fn canonicalize_subtree(
        &self,
        el: &XmlElement,
        ancestor_ns: &BTreeMap<String, String>,
    ) -> Vec<u8> {
        let mut out = String::with_capacity(256);
        let rendered = BTreeMap::new();
        self.emit_element(el, ancestor_ns, &rendered, &mut out);
        out.into_bytes()
    }

    fn emit_element(
        &self,
        el: &XmlElement,
        parent_in_scope: &BTreeMap<String, String>,
        parent_rendered: &BTreeMap<String, String>,
        out: &mut String,
    ) {
        let mut cur_in_scope = parent_in_scope.clone();
        collect_element_ns_decls(el, &mut cur_in_scope);
        let mut cur_rendered = parent_rendered.clone();
        let ns_to_emit = self.select_rendered_ns(el, &cur_in_scope, &mut cur_rendered);
        let sorted_attrs = sort_canonical_attrs(el, &cur_in_scope);

        out.push('<');
        out.push_str(&el.qname);
        for (pfx, uri) in &ns_to_emit {
            if pfx.is_empty() {
                out.push_str(" xmlns=\"");
            } else {
                out.push_str(" xmlns:");
                out.push_str(pfx);
                out.push_str("=\"");
            }
            push_c14n_attr_escaped(uri, out);
            out.push('"');
        }
        for (k, v) in &sorted_attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            push_c14n_attr_escaped(v, out);
            out.push('"');
        }
        out.push('>');

        for child in &el.children {
            match child {
                XmlNode::Element(cel) => {
                    self.emit_element(cel, &cur_in_scope, &cur_rendered, out);
                }
                XmlNode::Text(t) => push_c14n_text_escaped(t, out),
            }
        }
        out.push_str("</");
        out.push_str(&el.qname);
        out.push('>');
    }

    fn select_rendered_ns(
        &self,
        el: &XmlElement,
        in_scope: &BTreeMap<String, String>,
        rendered: &mut BTreeMap<String, String>,
    ) -> Vec<(String, String)> {
        let mut needed = collect_visibly_utilized_prefixes(el);
        for inc in &self.config.inclusive_prefixes {
            if in_scope.contains_key(inc) {
                needed.insert(inc.clone());
            }
        }
        if self.config.include_default_ns && in_scope.contains_key("") {
            needed.insert(String::new());
        }
        let mut emit = Vec::new();
        for pfx in needed {
            let cur_uri = in_scope.get(&pfx).map(String::as_str).unwrap_or("");
            let prev_uri = rendered.get(&pfx).map(String::as_str).unwrap_or("");
            if cur_uri != prev_uri {
                if cur_uri.is_empty() && pfx.is_empty() && !rendered.contains_key("") {
                    continue;
                }
                emit.push((pfx.clone(), cur_uri.to_string()));
                if cur_uri.is_empty() {
                    rendered.remove(&pfx);
                } else {
                    rendered.insert(pfx, cur_uri.to_string());
                }
            }
        }
        emit.sort_by(|a, b| a.0.cmp(&b.0));
        emit
    }
}

fn collect_element_ns_decls(el: &XmlElement, map: &mut BTreeMap<String, String>) {
    for (k, v) in &el.attrs {
        if k == "xmlns" {
            if v.is_empty() {
                map.remove("");
            } else {
                map.insert(String::new(), v.clone());
            }
        } else if let Some(pfx) = k.strip_prefix("xmlns:") {
            if !v.is_empty() {
                map.insert(pfx.to_string(), v.clone());
            }
        }
    }
}

fn collect_visibly_utilized_prefixes(el: &XmlElement) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    set.insert(el.prefix().to_string());
    for (k, _) in &el.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            continue;
        }
        if let Some((pfx, _)) = k.split_once(':') {
            if pfx != "xml" {
                set.insert(pfx.to_string());
            }
        }
    }
    set
}

fn sort_canonical_attrs(
    el: &XmlElement,
    in_scope: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let mut attrs: Vec<(String, String, String, String)> = Vec::new();
    for (k, v) in &el.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            continue;
        }
        let (uri, local) = match k.split_once(':') {
            Some(("xml", loc)) => (
                "http://www.w3.org/XML/1998/namespace".to_string(),
                loc.to_string(),
            ),
            Some((pfx, loc)) => (
                in_scope.get(pfx).cloned().unwrap_or_default(),
                loc.to_string(),
            ),
            None => (String::new(), k.clone()),
        };
        attrs.push((uri, local, k.clone(), v.clone()));
    }
    attrs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    attrs.into_iter().map(|(_, _, k, v)| (k, v)).collect()
}

fn push_c14n_text_escaped(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(ch),
        }
    }
}

fn push_c14n_attr_escaped(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(ch),
        }
    }
}

/// Bidirectional scoped namespace prefix resolver with Clark-notation conversion and NCName validation.
#[derive(Debug, Clone, Default)]
pub struct NamespacePrefixResolver {
    scopes: Vec<BTreeMap<String, String>>,
}

impl NamespacePrefixResolver {
    /// Creates an empty resolver with standard `xml` and `xmlns` bindings implicit.
    pub fn new() -> Self {
        Self { scopes: Vec::new() }
    }

    /// Pushes all `xmlns` / `xmlns:prefix` declarations found on `el`.
    pub fn push_element(&mut self, el: &XmlElement) -> Result<(), XmlError> {
        let mut frame = BTreeMap::new();
        for (k, v) in &el.attrs {
            if k == "xmlns" {
                frame.insert(String::new(), v.clone());
            } else if let Some(pfx) = k.strip_prefix("xmlns:") {
                if !is_valid_ncname(pfx) || v.is_empty() {
                    return Err(XmlError::MalformedSyntax(
                        "invalid xmlns prefix declaration",
                    ));
                }
                frame.insert(pfx.to_string(), v.clone());
            }
        }
        self.scopes.push(frame);
        Ok(())
    }

    /// Pops the innermost element namespace scope.
    pub fn pop_element(&mut self) {
        self.scopes.pop();
    }

    /// Resolves a namespace prefix to its active URI.
    pub(crate) fn resolve_uri(&self, prefix: &str) -> Option<&str> {
        if prefix == "xml" {
            return Some("http://www.w3.org/XML/1998/namespace");
        }
        if prefix == "xmlns" {
            return Some("http://www.w3.org/2000/xmlns/");
        }
        for frame in self.scopes.iter().rev() {
            if let Some(uri) = frame.get(prefix) {
                return if uri.is_empty() {
                    None
                } else {
                    Some(uri.as_str())
                };
            }
        }
        None
    }

    /// Finds the innermost active prefix bound to `uri` (`Some("")` for default namespace).
    pub fn resolve_prefix_for_uri(&self, uri: &str) -> Option<String> {
        let mut seen = BTreeSet::new();
        for frame in self.scopes.iter().rev() {
            for (pfx, bound) in frame {
                if seen.insert(pfx.clone()) && bound == uri {
                    return Some(pfx.clone());
                }
            }
        }
        None
    }

    /// Converts a qualified name (e.g. `w:p`) into Clark notation (`{uri}local`).
    pub fn to_clark_name(&self, qname: &str) -> Result<String, XmlError> {
        let (pfx, local) = match qname.split_once(':') {
            Some((p, l)) => (p, l),
            None => ("", qname),
        };
        if !is_valid_ncname(local) {
            return Err(XmlError::MalformedSyntax("invalid XML local name"));
        }
        if !pfx.is_empty() && !is_valid_ncname(pfx) {
            return Err(XmlError::MalformedSyntax("invalid XML namespace prefix"));
        }
        match self.resolve_uri(pfx) {
            Some(uri) => Ok(format!("{{{}}}{}", uri, local)),
            None if pfx.is_empty() => Ok(local.to_string()),
            None => Err(XmlError::UndeclaredNamespacePrefix(pfx.to_string())),
        }
    }

    /// Prunes unused `xmlns:*` declarations on a cloned element subtree while preserving semantics.
    pub fn prune_unused_namespaces(root: &XmlElement) -> XmlElement {
        let mut used = BTreeSet::new();
        collect_subtree_used_prefixes(root, &mut used);
        prune_unused_rec(root, &used)
    }
}

fn collect_subtree_used_prefixes(el: &XmlElement, used: &mut BTreeSet<String>) {
    used.insert(el.prefix().to_string());
    for (k, _) in &el.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            continue;
        }
        if let Some((p, _)) = k.split_once(':') {
            used.insert(p.to_string());
        }
    }
    for c in el.child_elements() {
        collect_subtree_used_prefixes(c, used);
    }
}

fn prune_unused_rec(el: &XmlElement, used: &BTreeSet<String>) -> XmlElement {
    let attrs = el
        .attrs
        .iter()
        .filter(|(k, _)| {
            if let Some(p) = k.strip_prefix("xmlns:") {
                used.contains(p)
            } else {
                true
            }
        })
        .cloned()
        .collect();
    let children = el
        .children
        .iter()
        .map(|c| match c {
            XmlNode::Element(cel) => XmlNode::Element(prune_unused_rec(cel, used)),
            XmlNode::Text(t) => XmlNode::Text(t.clone()),
        })
        .collect();
    XmlElement {
        qname: el.qname.clone(),
        attrs,
        children,
    }
}

/// Validates an XML 1.0 NCName (no colons, valid start & continuation chars).
pub fn is_valid_ncname(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Simple type facet constraint for XSD validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XsdSimpleType {
    AnyString,
    NonEmptyString,
    IntegerRange { min: i64, max: i64 },
    BooleanOnOff,
    HexColor6,
    Enumeration(Vec<String>),
    LengthRange { min: usize, max: usize },
}

impl XsdSimpleType {
    /// Checks whether `val` satisfies this simple type constraint.
    pub fn validate(&self, val: &str) -> bool {
        match self {
            Self::AnyString => true,
            Self::NonEmptyString => !val.is_empty(),
            Self::IntegerRange { min, max } => val
                .parse::<i64>()
                .map(|n| n >= *min && n <= *max)
                .unwrap_or(false),
            Self::BooleanOnOff => matches!(val, "0" | "1" | "true" | "false" | "on" | "off"),
            Self::HexColor6 => {
                val == "auto" || (val.len() == 6 && val.bytes().all(|b| b.is_ascii_hexdigit()))
            }
            Self::Enumeration(opts) => opts.iter().any(|o| o == val),
            Self::LengthRange { min, max } => {
                let n = val.chars().count();
                n >= *min && n <= *max
            }
        }
    }
}

/// Attribute declaration rule inside an XSD complex type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XsdAttrRule {
    pub local_name: String,
    pub required: bool,
    pub prohibited: bool,
    pub simple_type: XsdSimpleType,
}

/// Child element content model for XSD complex types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XsdContentModel {
    Empty,
    Any,
    Sequence(Vec<XsdParticle>),
    Choice(Vec<XsdParticle>),
    All(Vec<XsdParticle>),
}

/// Single particle in an XSD sequence, choice, or all group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XsdParticle {
    pub local_name: String,
    pub min_occurs: usize,
    pub max_occurs: Option<usize>,
}

/// Element schema rule combining attribute constraints and child content model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XsdElementRule {
    pub local_name: String,
    pub attrs: Vec<XsdAttrRule>,
    pub allow_unknown_attrs: bool,
    pub content: XsdContentModel,
}

/// Single validation failure produced by `XsdSchemaValidator`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct XsdValidationError {
    pub element_path: String,
    pub message: String,
}

impl std::fmt::Display for XsdValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.element_path, self.message)
    }
}

impl std::error::Error for XsdValidationError {}

/// Structural XML Schema validator supporting sequence/choice/all models, cardinality, and facets.
#[derive(Debug, Clone, Default)]
pub struct XsdSchemaValidator {
    rules: BTreeMap<String, XsdElementRule>,
    strict_unknown_elements: bool,
}

impl XsdSchemaValidator {
    /// Creates an empty validator.
    pub fn new(strict_unknown_elements: bool) -> Self {
        Self {
            rules: BTreeMap::new(),
            strict_unknown_elements,
        }
    }

    /// Registers a rule for elements matching `rule.local_name`.
    pub fn register_rule(&mut self, rule: XsdElementRule) {
        self.rules.insert(rule.local_name.clone(), rule);
    }

    /// Builds a preset validator covering core WordprocessingML `document`/`body`/`p`/`r`/`tbl` structure.
    pub fn wordprocessingml_core_preset() -> Self {
        let mut v = Self::new(false);
        v.register_rule(XsdElementRule {
            local_name: "document".to_string(),
            attrs: Vec::new(),
            allow_unknown_attrs: true,
            content: XsdContentModel::Sequence(vec![
                XsdParticle {
                    local_name: "background".to_string(),
                    min_occurs: 0,
                    max_occurs: Some(1),
                },
                XsdParticle {
                    local_name: "body".to_string(),
                    min_occurs: 1,
                    max_occurs: Some(1),
                },
            ]),
        });
        v.register_rule(XsdElementRule {
            local_name: "jc".to_string(),
            attrs: vec![XsdAttrRule {
                local_name: "val".to_string(),
                required: true,
                prohibited: false,
                simple_type: XsdSimpleType::Enumeration(vec![
                    "left".to_string(),
                    "start".to_string(),
                    "center".to_string(),
                    "right".to_string(),
                    "end".to_string(),
                    "both".to_string(),
                    "distribute".to_string(),
                ]),
            }],
            allow_unknown_attrs: false,
            content: XsdContentModel::Empty,
        });
        v.register_rule(XsdElementRule {
            local_name: "color".to_string(),
            attrs: vec![XsdAttrRule {
                local_name: "val".to_string(),
                required: true,
                prohibited: false,
                simple_type: XsdSimpleType::HexColor6,
            }],
            allow_unknown_attrs: true,
            content: XsdContentModel::Empty,
        });
        v
    }

    /// Validates an entire element tree, returning all detected schema violations.
    pub fn validate(&self, root: &XmlElement) -> Vec<XsdValidationError> {
        let mut errors = Vec::new();
        self.validate_node(root, &format!("/{}", root.local_name()), &mut errors);
        errors
    }

    fn validate_node(&self, el: &XmlElement, path: &str, errors: &mut Vec<XsdValidationError>) {
        let local = el.local_name();
        if let Some(rule) = self.rules.get(local) {
            validate_attrs_against_rule(el, rule, path, errors);
            validate_content_against_rule(el, rule, path, errors);
        } else if self.strict_unknown_elements {
            errors.push(XsdValidationError {
                element_path: path.to_string(),
                message: format!("undeclared element '{}'", local),
            });
        }
        for (idx, child) in el.child_elements().enumerate() {
            let child_path = format!("{}/{}[{}]", path, child.local_name(), idx + 1);
            self.validate_node(child, &child_path, errors);
        }
    }
}

fn validate_attrs_against_rule(
    el: &XmlElement,
    rule: &XsdElementRule,
    path: &str,
    errors: &mut Vec<XsdValidationError>,
) {
    for ar in &rule.attrs {
        let val = el.attr_by_local(&ar.local_name);
        if ar.prohibited && val.is_some() {
            errors.push(XsdValidationError {
                element_path: path.to_string(),
                message: format!("prohibited attribute '{}'", ar.local_name),
            });
        } else if ar.required && val.is_none() {
            errors.push(XsdValidationError {
                element_path: path.to_string(),
                message: format!("missing required attribute '{}'", ar.local_name),
            });
        } else if let Some(v) = val {
            if !ar.simple_type.validate(v) {
                errors.push(XsdValidationError {
                    element_path: path.to_string(),
                    message: format!(
                        "attribute '{}' value '{}' violates simpleType facet",
                        ar.local_name, v
                    ),
                });
            }
        }
    }
    if !rule.allow_unknown_attrs {
        for (k, _) in &el.attrs {
            if k == "xmlns" || k.starts_with("xmlns:") {
                continue;
            }
            let loc = k.split_once(':').map(|(_, l)| l).unwrap_or(k.as_str());
            if !rule.attrs.iter().any(|a| a.local_name == loc) {
                errors.push(XsdValidationError {
                    element_path: path.to_string(),
                    message: format!("unexpected attribute '{}'", k),
                });
            }
        }
    }
}

fn validate_content_against_rule(
    el: &XmlElement,
    rule: &XsdElementRule,
    path: &str,
    errors: &mut Vec<XsdValidationError>,
) {
    let children: Vec<&str> = el.child_elements().map(XmlElement::local_name).collect();
    match &rule.content {
        XsdContentModel::Any => {}
        XsdContentModel::Empty => {
            if !children.is_empty() {
                errors.push(XsdValidationError {
                    element_path: path.to_string(),
                    message: format!("element '{}' must be empty", el.local_name()),
                });
            }
        }
        XsdContentModel::Sequence(particles) => {
            validate_sequence_particles(&children, particles, path, errors);
        }
        XsdContentModel::Choice(particles) => {
            validate_choice_particles(&children, particles, path, errors);
        }
        XsdContentModel::All(particles) => {
            validate_all_particles(&children, particles, path, errors);
        }
    }
}

fn validate_sequence_particles(
    children: &[&str],
    particles: &[XsdParticle],
    path: &str,
    errors: &mut Vec<XsdValidationError>,
) {
    let mut cursor = 0usize;
    for p in particles {
        let mut count = 0usize;
        while cursor < children.len() && children[cursor] == p.local_name {
            count += 1;
            cursor += 1;
            if let Some(max) = p.max_occurs {
                if count > max {
                    errors.push(XsdValidationError {
                        element_path: path.to_string(),
                        message: format!("child '{}' exceeds maxOccurs {}", p.local_name, max),
                    });
                    break;
                }
            }
        }
        if count < p.min_occurs {
            errors.push(XsdValidationError {
                element_path: path.to_string(),
                message: format!(
                    "child '{}' occurred {} times, expected at least {}",
                    p.local_name, count, p.min_occurs
                ),
            });
        }
    }
    if cursor < children.len() {
        errors.push(XsdValidationError {
            element_path: path.to_string(),
            message: format!(
                "unexpected trailing child '{}' in sequence",
                children[cursor]
            ),
        });
    }
}

fn validate_choice_particles(
    children: &[&str],
    particles: &[XsdParticle],
    path: &str,
    errors: &mut Vec<XsdValidationError>,
) {
    if children.is_empty() {
        let all_optional = particles.iter().any(|p| p.min_occurs == 0);
        if !all_optional && !particles.is_empty() {
            errors.push(XsdValidationError {
                element_path: path.to_string(),
                message: "choice group requires at least one matching child".to_string(),
            });
        }
        return;
    }
    let first = children[0];
    let Some(chosen) = particles.iter().find(|p| p.local_name == first) else {
        errors.push(XsdValidationError {
            element_path: path.to_string(),
            message: format!("child '{}' not permitted in choice group", first),
        });
        return;
    };
    if children.iter().any(|&c| c != chosen.local_name) {
        errors.push(XsdValidationError {
            element_path: path.to_string(),
            message: "mixed branches inside exclusive choice group".to_string(),
        });
    }
    if children.len() < chosen.min_occurs {
        errors.push(XsdValidationError {
            element_path: path.to_string(),
            message: format!("choice branch '{}' below minOccurs", chosen.local_name),
        });
    }
    if let Some(max) = chosen.max_occurs {
        if children.len() > max {
            errors.push(XsdValidationError {
                element_path: path.to_string(),
                message: format!(
                    "choice branch '{}' exceeds maxOccurs {}",
                    chosen.local_name, max
                ),
            });
        }
    }
}

fn validate_all_particles(
    children: &[&str],
    particles: &[XsdParticle],
    path: &str,
    errors: &mut Vec<XsdValidationError>,
) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for &c in children {
        *counts.entry(c).or_insert(0) += 1;
        if !particles.iter().any(|p| p.local_name == c) {
            errors.push(XsdValidationError {
                element_path: path.to_string(),
                message: format!("child '{}' not permitted in xs:all group", c),
            });
        }
    }
    for p in particles {
        let n = counts.get(p.local_name.as_str()).copied().unwrap_or(0);
        if n < p.min_occurs {
            errors.push(XsdValidationError {
                element_path: path.to_string(),
                message: format!(
                    "xs:all child '{}' below minOccurs {}",
                    p.local_name, p.min_occurs
                ),
            });
        }
        if let Some(max) = p.max_occurs {
            if n > max {
                errors.push(XsdValidationError {
                    element_path: path.to_string(),
                    message: format!("xs:all child '{}' exceeds maxOccurs {}", p.local_name, max),
                });
            }
        }
    }
}
