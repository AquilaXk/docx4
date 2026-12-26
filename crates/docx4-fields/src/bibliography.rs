// SPDX-License-Identifier: MIT OR Apache-2.0
//! ECMA-376 Part 1 §22.6 Bibliography (`customXml/item*.xml` `<b:Sources>`)
//! bounded parser, serializer, and APA/MLA/Chicago/IEEE citation & bibliography
//! formatter.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use docx4_xml::{parse_xml_bytes, serialize_element, XmlElement, XmlLimits, XmlNode};

/// OOXML Bibliography namespace (ECMA-376 Part 1 §22.6).
pub const BIBLIOGRAPHY_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";

/// All 17 ECMA-376 `b:SourceType` values.
pub const BIBLIOGRAPHY_SOURCE_TYPES: [&str; 17] = [
    "Book",
    "BookSection",
    "JournalArticle",
    "ArticleInAPeriodical",
    "ConferenceProceedings",
    "Report",
    "SoundRecording",
    "Performance",
    "Art",
    "DocumentFromInternetSite",
    "InternetSite",
    "Film",
    "Interview",
    "Patent",
    "ElectronicSource",
    "Case",
    "Misc",
];

/// Standard text fields carried inside `<b:Source>`.
pub const BIBLIOGRAPHY_FIELD_NAMES: [&str; 25] = [
    "Title",
    "Year",
    "Month",
    "Day",
    "Publisher",
    "City",
    "StateProvince",
    "CountryRegion",
    "Edition",
    "Volume",
    "Issue",
    "Pages",
    "URL",
    "JournalName",
    "PeriodicalTitle",
    "BookTitle",
    "ConferenceName",
    "Institution",
    "ReportType",
    "ProductionCompany",
    "InternetSiteTitle",
    "YearAccessed",
    "MonthAccessed",
    "DayAccessed",
    "Comments",
];

/// Supported built-in bibliography formatting styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum BibliographyStyle {
    #[default]
    Apa,
    Mla,
    Chicago,
    Ieee,
}

impl BibliographyStyle {
    /// Parses a style name or OOXML `SelectedStyle` path (e.g. `"APA"`, `"\\IEEE2006OfficeOnline.xsl"`).
    pub fn from_name(raw: &str) -> Option<Self> {
        let low = raw.trim().to_ascii_lowercase();
        if low.is_empty() {
            return None;
        }
        if low == "apa" || low.contains("apa") {
            Some(Self::Apa)
        } else if low == "mla" || low.contains("mla") {
            Some(Self::Mla)
        } else if low == "chicago" || low.contains("chicago") {
            Some(Self::Chicago)
        } else if low == "ieee" || low.contains("ieee") {
            Some(Self::Ieee)
        } else {
            None
        }
    }

    pub const fn style_name(self) -> &'static str {
        match self {
            Self::Apa => "APA",
            Self::Mla => "MLA",
            Self::Chicago => "Chicago",
            Self::Ieee => "IEEE",
        }
    }

    pub const fn selected_style_path(self) -> &'static str {
        match self {
            Self::Apa => "\\APA.XSL",
            Self::Mla => "\\MLA.XSL",
            Self::Chicago => "\\Chicago.XSL",
            Self::Ieee => "\\IEEE2006OfficeOnline.xsl",
        }
    }
}

/// Fail-Closed limits applied when reading untrusted `<b:Sources>` XML parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct BibliographyLimits {
    pub max_xml_bytes: usize,
    pub max_sources: usize,
    pub max_authors: usize,
    pub max_field_chars: usize,
    pub max_name_chars: usize,
    pub max_tag_chars: usize,
}

impl Default for BibliographyLimits {
    fn default() -> Self {
        Self {
            max_xml_bytes: 8 * 1024 * 1024,
            max_sources: 500,
            max_authors: 20,
            max_field_chars: 512,
            max_name_chars: 128,
            max_tag_chars: 40,
        }
    }
}

impl BibliographyLimits {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub const fn with_max_sources(mut self, n: usize) -> Self {
        self.max_sources = n;
        self
    }

    #[must_use]
    pub const fn with_max_xml_bytes(mut self, n: usize) -> Self {
        self.max_xml_bytes = n;
        self
    }
}

/// Error returned when parsing a `<b:Sources>` XML stream.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BibliographyError {
    XmlSizeExceeded { bytes: usize, limit: usize },
    InvalidXml(String),
    NotSourcesRoot(String),
}

impl fmt::Display for BibliographyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::XmlSizeExceeded { bytes, limit } => {
                write!(f, "bibliography XML size {} exceeds limit {}", bytes, limit)
            }
            Self::InvalidXml(msg) => write!(f, "invalid bibliography XML: {}", msg),
            Self::NotSourcesRoot(root) => {
                write!(f, "expected b:Sources root element, found '{}'", root)
            }
        }
    }
}

impl std::error::Error for BibliographyError {}

/// Single person author in `<b:Author><b:Author><b:NameList><b:Person>`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BibliographyPerson {
    pub last: String,
    pub first: String,
    pub middle: String,
}

/// One bibliographic source entry from `<b:Source>`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BibliographySource {
    pub tag: String,
    pub source_type: String,
    pub authors: Vec<BibliographyPerson>,
    pub corporate: Option<String>,
    pub fields: BTreeMap<String, String>,
}

impl BibliographySource {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .get(name)
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
    }

    pub fn sort_key(&self) -> (String, String, String) {
        let primary_author = if let Some(first) = self.authors.first() {
            format!("{} {}", first.last, first.first).to_ascii_lowercase()
        } else if let Some(corp) = &self.corporate {
            corp.to_ascii_lowercase()
        } else {
            self.field("Title").unwrap_or("").to_ascii_lowercase()
        };
        let year = self.field("Year").unwrap_or("").to_string();
        let title = self.field("Title").unwrap_or("").to_ascii_lowercase();
        (primary_author, year, title)
    }
}

/// Parsed `<b:Sources>` bibliography catalog.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BibliographyCatalog {
    pub style: BibliographyStyle,
    pub sources: Vec<BibliographySource>,
    pub dropped_sources: usize,
    pub dropped_fields: usize,
}

fn is_valid_tag(tag: &str, max_chars: usize) -> bool {
    !tag.is_empty()
        && tag.chars().count() <= max_chars
        && tag
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

fn clean_text(raw: &str, max_chars: usize) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_string())
}

fn normalize_source_type(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(&known) = BIBLIOGRAPHY_SOURCE_TYPES.iter().find(|&&t| t == trimmed) {
        known.to_string()
    } else {
        "Misc".to_string()
    }
}

/// Parses an ECMA-376 `<b:Sources>` XML part with Fail-Closed bounds.
pub fn parse_ooxml_sources_xml(
    xml_bytes: &[u8],
    limits: &BibliographyLimits,
) -> Result<BibliographyCatalog, BibliographyError> {
    if xml_bytes.len() > limits.max_xml_bytes {
        return Err(BibliographyError::XmlSizeExceeded {
            bytes: xml_bytes.len(),
            limit: limits.max_xml_bytes,
        });
    }
    let doc = parse_xml_bytes(xml_bytes, &XmlLimits::default())
        .map_err(|e| BibliographyError::InvalidXml(e.to_string()))?;
    if doc.root.local_name() != "Sources" {
        return Err(BibliographyError::NotSourcesRoot(
            doc.root.local_name().to_string(),
        ));
    }

    let style = doc
        .root
        .attr("StyleName")
        .and_then(BibliographyStyle::from_name)
        .or_else(|| {
            doc.root
                .attr("SelectedStyle")
                .and_then(BibliographyStyle::from_name)
        })
        .unwrap_or_default();

    let mut catalog = BibliographyCatalog {
        style,
        sources: Vec::new(),
        dropped_sources: 0,
        dropped_fields: 0,
    };
    let mut seen_tags: BTreeSet<String> = BTreeSet::new();

    for child in doc.root.child_elements() {
        if child.local_name() != "Source" {
            continue;
        }
        if catalog.sources.len() >= limits.max_sources {
            catalog.dropped_sources += 1;
            continue;
        }
        match parse_single_source(child, limits, &mut catalog.dropped_fields) {
            Some(src) if seen_tags.insert(src.tag.clone()) => catalog.sources.push(src),
            _ => catalog.dropped_sources += 1,
        }
    }

    Ok(catalog)
}

fn parse_single_source(
    el: &XmlElement,
    limits: &BibliographyLimits,
    dropped_fields: &mut usize,
) -> Option<BibliographySource> {
    let mut src = BibliographySource {
        source_type: "Misc".to_string(),
        ..BibliographySource::default()
    };
    for ch in el.child_elements() {
        match ch.local_name() {
            "Tag" => {
                let t = ch.text_concat();
                let t = t.trim();
                if is_valid_tag(t, limits.max_tag_chars) {
                    src.tag = t.to_string();
                }
            }
            "SourceType" => {
                src.source_type = normalize_source_type(&ch.text_concat());
            }
            "Author" => parse_author_container(ch, limits, &mut src, dropped_fields),
            "Guid" | "LCID" | "RefOrder" => {}
            name if BIBLIOGRAPHY_FIELD_NAMES.contains(&name) => {
                let raw = ch.text_concat();
                if !raw.trim().is_empty() {
                    if let Some(val) = clean_text(&raw, limits.max_field_chars) {
                        src.fields.entry(name.to_string()).or_insert(val);
                    } else {
                        *dropped_fields += 1;
                    }
                }
            }
            _ => {
                *dropped_fields += 1;
            }
        }
    }
    if src.tag.is_empty() {
        None
    } else {
        Some(src)
    }
}

fn parse_author_container(
    el: &XmlElement,
    limits: &BibliographyLimits,
    src: &mut BibliographySource,
    dropped_fields: &mut usize,
) {
    for role in el.child_elements() {
        if role.local_name() != "Author" {
            continue;
        }
        for sub in role.child_elements() {
            match sub.local_name() {
                "Corporate" => {
                    let raw = sub.text_concat();
                    if let Some(c) = clean_text(&raw, limits.max_field_chars) {
                        src.corporate = Some(c);
                    } else if !raw.trim().is_empty() {
                        *dropped_fields += 1;
                    }
                }
                "NameList" => {
                    for person in sub.child_elements() {
                        if person.local_name() != "Person" {
                            continue;
                        }
                        if src.authors.len() >= limits.max_authors {
                            *dropped_fields += 1;
                            continue;
                        }
                        let mut p = BibliographyPerson::default();
                        for part in person.child_elements() {
                            let raw = part.text_concat();
                            if raw.trim().is_empty() {
                                continue;
                            }
                            let Some(val) = clean_text(&raw, limits.max_name_chars) else {
                                *dropped_fields += 1;
                                continue;
                            };
                            match part.local_name() {
                                "Last" => p.last = val,
                                "First" => p.first = val,
                                "Middle" => p.middle = val,
                                _ => {}
                            }
                        }
                        if !p.last.is_empty() || !p.first.is_empty() {
                            src.authors.push(p);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// Serializes a [`BibliographyCatalog`] into valid ECMA-376 `<b:Sources>` XML bytes.
pub fn serialize_ooxml_sources_xml(catalog: &BibliographyCatalog) -> Vec<u8> {
    let mut root = XmlElement::new("b:Sources");
    root.set_attr("SelectedStyle", catalog.style.selected_style_path());
    root.set_attr("StyleName", catalog.style.style_name());
    root.set_attr("Version", "6");
    root.set_attr("xmlns:b", BIBLIOGRAPHY_NAMESPACE);
    root.set_attr("xmlns", BIBLIOGRAPHY_NAMESPACE);

    for (idx, src) in catalog.sources.iter().enumerate() {
        let mut s_el = XmlElement::new("b:Source");
        push_leaf(&mut s_el, "b:Tag", &src.tag);
        push_leaf(
            &mut s_el,
            "b:SourceType",
            &normalize_source_type(&src.source_type),
        );
        push_leaf(&mut s_el, "b:RefOrder", &(idx + 1).to_string());

        if !src.authors.is_empty() || src.corporate.is_some() {
            let mut outer_a = XmlElement::new("b:Author");
            let mut inner_a = XmlElement::new("b:Author");
            if !src.authors.is_empty() {
                let mut nl = XmlElement::new("b:NameList");
                for p in &src.authors {
                    let mut pel = XmlElement::new("b:Person");
                    if !p.last.is_empty() {
                        push_leaf(&mut pel, "b:Last", &p.last);
                    }
                    if !p.first.is_empty() {
                        push_leaf(&mut pel, "b:First", &p.first);
                    }
                    if !p.middle.is_empty() {
                        push_leaf(&mut pel, "b:Middle", &p.middle);
                    }
                    nl.children.push(XmlNode::Element(pel));
                }
                inner_a.children.push(XmlNode::Element(nl));
            } else if let Some(corp) = &src.corporate {
                push_leaf(&mut inner_a, "b:Corporate", corp);
            }
            outer_a.children.push(XmlNode::Element(inner_a));
            s_el.children.push(XmlNode::Element(outer_a));
        }

        for &fname in &BIBLIOGRAPHY_FIELD_NAMES {
            if let Some(val) = src.field(fname) {
                push_leaf(&mut s_el, &format!("b:{fname}"), val);
            }
        }
        root.children.push(XmlNode::Element(s_el));
    }

    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>");
    serialize_element(&root, &mut out);
    out.into_bytes()
}

fn push_leaf(parent: &mut XmlElement, tag: &str, text: &str) {
    let mut el = XmlElement::new(tag);
    el.children.push(XmlNode::Text(text.to_string()));
    parent.children.push(XmlNode::Element(el));
}

fn person_initials(p: &BibliographyPerson) -> String {
    let mut out = String::new();
    for part in [&p.first, &p.middle] {
        for word in part.split_whitespace() {
            if let Some(ch) = word.chars().next() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push(ch);
                out.push('.');
            }
        }
    }
    out
}

fn short_author_citation(src: &BibliographySource, style: BibliographyStyle) -> String {
    if !src.authors.is_empty() {
        fn name(p: &BibliographyPerson) -> &str {
            if !p.last.is_empty() {
                p.last.as_str()
            } else {
                p.first.as_str()
            }
        }
        match src.authors.len() {
            1 => name(&src.authors[0]).to_string(),
            2 => {
                let conj = match style {
                    BibliographyStyle::Apa => "&",
                    _ => "and",
                };
                format!(
                    "{} {} {}",
                    name(&src.authors[0]),
                    conj,
                    name(&src.authors[1])
                )
            }
            _ => format!("{} et al.", name(&src.authors[0])),
        }
    } else if let Some(corp) = &src.corporate {
        corp.clone()
    } else if let Some(title) = src.field("Title") {
        title.to_string()
    } else {
        src.tag.clone()
    }
}

fn format_authors_apa(src: &BibliographySource) -> String {
    if !src.authors.is_empty() {
        let fmt_one = |p: &BibliographyPerson| {
            let init = person_initials(p);
            if p.last.is_empty() {
                p.first.clone()
            } else if init.is_empty() {
                p.last.clone()
            } else {
                format!("{}, {}", p.last, init)
            }
        };
        let list: Vec<String> = src.authors.iter().map(fmt_one).collect();
        match list.len() {
            1 => list[0].clone(),
            2 => format!("{}, & {}", list[0], list[1]),
            n if n <= 20 => format!("{}, & {}", list[..n - 1].join(", "), list[n - 1]),
            n => format!("{}, ... {}", list[..19].join(", "), list[n - 1]),
        }
    } else {
        src.corporate.clone().unwrap_or_default()
    }
}

fn format_authors_mla_chicago(src: &BibliographySource) -> String {
    if !src.authors.is_empty() {
        let first = &src.authors[0];
        let first_fmt = if !first.last.is_empty() && !first.first.is_empty() {
            format!("{}, {}", first.last, first.first)
        } else if !first.last.is_empty() {
            first.last.clone()
        } else {
            first.first.clone()
        };
        let rest_fmt = |p: &BibliographyPerson| {
            if !p.first.is_empty() && !p.last.is_empty() {
                format!("{} {}", p.first, p.last)
            } else if !p.last.is_empty() {
                p.last.clone()
            } else {
                p.first.clone()
            }
        };
        match src.authors.len() {
            1 => first_fmt,
            2 => format!("{}, and {}", first_fmt, rest_fmt(&src.authors[1])),
            _ => format!("{}, et al.", first_fmt),
        }
    } else {
        src.corporate.clone().unwrap_or_default()
    }
}

fn format_authors_ieee(src: &BibliographySource) -> String {
    if !src.authors.is_empty() {
        let fmt_one = |p: &BibliographyPerson| {
            let init = person_initials(p);
            if !init.is_empty() && !p.last.is_empty() {
                format!("{} {}", init, p.last)
            } else if !p.last.is_empty() {
                p.last.clone()
            } else {
                p.first.clone()
            }
        };
        let list: Vec<String> = src.authors.iter().map(fmt_one).collect();
        match list.len() {
            1 => list[0].clone(),
            2 => format!("{} and {}", list[0], list[1]),
            _ => format!(
                "{}, and {}",
                list[..list.len() - 1].join(", "),
                list[list.len() - 1]
            ),
        }
    } else {
        src.corporate.clone().unwrap_or_default()
    }
}

fn container_title(src: &BibliographySource) -> Option<&str> {
    src.field("JournalName")
        .or_else(|| src.field("PeriodicalTitle"))
        .or_else(|| src.field("BookTitle"))
        .or_else(|| src.field("ConferenceName"))
        .or_else(|| src.field("InternetSiteTitle"))
}

fn publisher_or_inst(src: &BibliographySource) -> Option<&str> {
    src.field("Publisher")
        .or_else(|| src.field("Institution"))
        .or_else(|| src.field("ProductionCompany"))
}

fn append_sentence(dst: &mut String, part: &str) {
    let t = part.trim();
    if t.is_empty() {
        return;
    }
    if !dst.is_empty() {
        dst.push(' ');
    }
    dst.push_str(t);
    if !t.ends_with('.') && !t.ends_with('?') && !t.ends_with('!') {
        dst.push('.');
    }
}

impl BibliographyCatalog {
    pub fn find_source(&self, tag: &str) -> Option<&BibliographySource> {
        self.sources
            .iter()
            .find(|s| s.tag == tag || s.tag.eq_ignore_ascii_case(tag))
    }

    /// Formats an inline `CITATION` display string for `tag` in `style`.
    #[allow(clippy::too_many_arguments)]
    pub fn format_citation(
        &self,
        tag: &str,
        style: BibliographyStyle,
        cited_order: &[String],
        page: Option<&str>,
        prefix: Option<&str>,
        suffix: Option<&str>,
        suppress_author: bool,
        suppress_year: bool,
    ) -> Option<String> {
        let src = self.find_source(tag)?;
        let pre = prefix.unwrap_or("");
        let suf = suffix.unwrap_or("");
        if style == BibliographyStyle::Ieee {
            let ordinal = cited_order
                .iter()
                .position(|t| t.eq_ignore_ascii_case(&src.tag))
                .or_else(|| {
                    self.sources
                        .iter()
                        .position(|s| s.tag.eq_ignore_ascii_case(&src.tag))
                })
                .map(|i| i + 1)
                .unwrap_or(1);
            let core = match page.filter(|p| !p.trim().is_empty()) {
                Some(pg) => format!("{ordinal}, p. {}", pg.trim()),
                None => ordinal.to_string(),
            };
            return Some(format!("[{pre}{core}{suf}]"));
        }

        let author = short_author_citation(src, style);
        let year = src.field("Year").unwrap_or("n.d.");
        let mut parts: Vec<String> = Vec::new();
        match style {
            BibliographyStyle::Apa => {
                if !suppress_author && !author.is_empty() {
                    parts.push(author);
                }
                if !suppress_year {
                    parts.push(year.to_string());
                }
                if let Some(pg) = page.filter(|p| !p.trim().is_empty()) {
                    parts.push(format!("p. {}", pg.trim()));
                }
                Some(format!("({pre}{}{suf})", parts.join(", ")))
            }
            BibliographyStyle::Mla => {
                if !suppress_author && !author.is_empty() {
                    parts.push(author);
                }
                if let Some(pg) = page.filter(|p| !p.trim().is_empty()) {
                    parts.push(pg.trim().to_string());
                } else if !suppress_year && parts.is_empty() {
                    parts.push(year.to_string());
                }
                Some(format!("({pre}{}{suf})", parts.join(" ")))
            }
            BibliographyStyle::Chicago => {
                let mut head = Vec::new();
                if !suppress_author && !author.is_empty() {
                    head.push(author);
                }
                if !suppress_year {
                    head.push(year.to_string());
                }
                let mut core = head.join(" ");
                if let Some(pg) = page.filter(|p| !p.trim().is_empty()) {
                    if !core.is_empty() {
                        core.push_str(", ");
                    }
                    core.push_str(pg.trim());
                }
                Some(format!("({pre}{core}{suf})"))
            }
            BibliographyStyle::Ieee => None,
        }
    }

    /// Formats a single bibliography entry in APA, MLA, Chicago, or IEEE style.
    pub fn format_entry(
        src: &BibliographySource,
        style: BibliographyStyle,
        ordinal: usize,
    ) -> String {
        let title = src.field("Title").unwrap_or("");
        let year = src.field("Year");
        let container = container_title(src);
        let publisher = publisher_or_inst(src);
        let city = src.field("City");
        let volume = src.field("Volume");
        let issue = src.field("Issue");
        let pages = src.field("Pages");
        let url = src.field("URL");

        match style {
            BibliographyStyle::Apa => {
                let mut out = String::new();
                let auth = format_authors_apa(src);
                if !auth.is_empty() {
                    append_sentence(&mut out, &auth);
                }
                append_sentence(&mut out, &format!("({})", year.unwrap_or("n.d.")));
                if !title.is_empty() {
                    append_sentence(&mut out, title);
                }
                if let Some(c) = container {
                    let mut seg = c.to_string();
                    if let Some(v) = volume {
                        seg.push_str(", ");
                        seg.push_str(v);
                        if let Some(i) = issue {
                            seg.push('(');
                            seg.push_str(i);
                            seg.push(')');
                        }
                    }
                    if let Some(p) = pages {
                        seg.push_str(", ");
                        seg.push_str(p);
                    }
                    append_sentence(&mut out, &seg);
                } else if let Some(pub_name) = publisher {
                    append_sentence(&mut out, pub_name);
                }
                if let Some(u) = url {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(u);
                }
                out
            }
            BibliographyStyle::Mla => {
                let mut out = String::new();
                let auth = format_authors_mla_chicago(src);
                if !auth.is_empty() {
                    append_sentence(&mut out, &auth);
                }
                if !title.is_empty() {
                    if container.is_some() {
                        append_sentence(&mut out, &format!("\"{}.\"", title.trim_end_matches('.')));
                    } else {
                        append_sentence(&mut out, title);
                    }
                }
                let mut tail: Vec<String> = Vec::new();
                if let Some(c) = container {
                    tail.push(c.to_string());
                }
                if let Some(v) = volume {
                    tail.push(format!("vol. {v}"));
                }
                if let Some(i) = issue {
                    tail.push(format!("no. {i}"));
                }
                if let Some(pub_name) = publisher {
                    tail.push(pub_name.to_string());
                }
                if let Some(y) = year {
                    tail.push(y.to_string());
                }
                if let Some(p) = pages {
                    tail.push(format!("pp. {p}"));
                }
                if let Some(u) = url {
                    tail.push(u.to_string());
                }
                if !tail.is_empty() {
                    append_sentence(&mut out, &tail.join(", "));
                }
                out
            }
            BibliographyStyle::Chicago => {
                let mut out = String::new();
                let auth = format_authors_mla_chicago(src);
                if !auth.is_empty() {
                    append_sentence(&mut out, &auth);
                }
                if let Some(y) = year {
                    append_sentence(&mut out, y);
                }
                if !title.is_empty() {
                    if container.is_some() {
                        append_sentence(&mut out, &format!("\"{}.\"", title.trim_end_matches('.')));
                    } else {
                        append_sentence(&mut out, title);
                    }
                }
                if let Some(c) = container {
                    let mut seg = c.to_string();
                    if let Some(v) = volume {
                        seg.push(' ');
                        seg.push_str(v);
                        if let Some(i) = issue {
                            seg.push_str(", no. ");
                            seg.push_str(i);
                        }
                    }
                    if let Some(p) = pages {
                        seg.push_str(": ");
                        seg.push_str(p);
                    }
                    append_sentence(&mut out, &seg);
                } else {
                    let pub_part = match (city, publisher) {
                        (Some(c), Some(p)) => Some(format!("{c}: {p}")),
                        (None, Some(p)) => Some(p.to_string()),
                        (Some(c), None) => Some(c.to_string()),
                        (None, None) => None,
                    };
                    if let Some(pp) = pub_part {
                        append_sentence(&mut out, &pp);
                    }
                }
                if let Some(u) = url {
                    append_sentence(&mut out, u);
                }
                out
            }
            BibliographyStyle::Ieee => {
                let mut segs: Vec<String> = Vec::new();
                let auth = format_authors_ieee(src);
                if !auth.is_empty() {
                    segs.push(auth);
                }
                if !title.is_empty() {
                    segs.push(format!("\"{},\"", title.trim_end_matches([',', '.'])));
                }
                if let Some(c) = container {
                    segs.push(c.to_string());
                } else if let Some(pub_name) = publisher {
                    segs.push(pub_name.to_string());
                }
                if let Some(v) = volume {
                    segs.push(format!("vol. {v}"));
                }
                if let Some(i) = issue {
                    segs.push(format!("no. {i}"));
                }
                if let Some(p) = pages {
                    segs.push(format!("pp. {p}"));
                }
                if let Some(y) = year {
                    segs.push(y.to_string());
                }
                let mut out = format!("[{ordinal}] {}", segs.join(", "));
                if !out.ends_with('.') {
                    out.push('.');
                }
                if let Some(u) = url {
                    out.push_str(" Available: ");
                    out.push_str(u);
                }
                out
            }
        }
    }

    /// Generates all formatted bibliography lines in `style`.
    ///
    /// When `cited_tags` is `Some` and non-empty, only cited sources are
    /// emitted; otherwise every source in the catalog is emitted. APA, MLA, and
    /// Chicago sort alphabetically by author/year/title; IEEE keeps citation
    /// order.
    pub fn format_bibliography_entries(
        &self,
        style: BibliographyStyle,
        cited_tags: Option<&[String]>,
    ) -> Vec<String> {
        let mut selected: Vec<&BibliographySource> = match cited_tags {
            Some(tags) if !tags.is_empty() => {
                let mut seen = BTreeSet::new();
                let mut list = Vec::new();
                for tag in tags {
                    if let Some(src) = self.find_source(tag) {
                        if seen.insert(src.tag.as_str()) {
                            list.push(src);
                        }
                    }
                }
                list
            }
            _ => self.sources.iter().collect(),
        };

        if style != BibliographyStyle::Ieee {
            selected.sort_by_key(|s| s.sort_key());
        }

        selected
            .into_iter()
            .enumerate()
            .map(|(idx, src)| Self::format_entry(src, style, idx + 1))
            .collect()
    }
}
