// SPDX-License-Identifier: MIT OR Apache-2.0
//! Secondary WordprocessingML stories (`settings`, `header`/`footer`, `footnotes`/`endnotes`, `comments`).

use crate::*;
use docx4_xml::{NamespaceRegistry, XmlDocument, XmlElement, XmlError, XmlLimits, XmlNode};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StoryKind {
    MainDocument,
    Header,
    Footer,
    Footnotes,
    Endnotes,
    Comments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HeaderFooterSlot {
    Default,
    First,
    Even,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderFooterRef {
    pub is_footer: bool,
    pub slot: HeaderFooterSlot,
    pub rel_id: String,
}

/// Parsed `word/settings.xml` preserving compatibilityMode (11/12/14/15; rejecting invalid 13),
/// document grid/table switches, and all residual `CT_Settings` children for lossless round-trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSettings {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub compatibility_mode: u16,
    pub default_tab_stop: Twip,
    pub even_and_odd_headers: bool,
    pub adjust_line_height_in_table: bool,
    pub auto_space_de: bool,
    pub auto_space_dn: bool,
    pub theme_lang_latin: Option<String>,
    pub theme_lang_east_asia: Option<String>,
    pub theme_lang_bidi: Option<String>,
    pub raw_root: XmlElement,
}

impl Default for DocumentSettings {
    fn default() -> Self {
        Self {
            declaration: None,
            root_qname: "w:settings".to_string(),
            root_attrs: Vec::new(),
            namespaces: NamespaceRegistry::default(),
            compatibility_mode: 15,
            default_tab_stop: Twip(720),
            even_and_odd_headers: false,
            adjust_line_height_in_table: false,
            auto_space_de: true,
            auto_space_dn: true,
            theme_lang_latin: Some("en-US".to_string()),
            theme_lang_east_asia: Some("ko-KR".to_string()),
            theme_lang_bidi: None,
            raw_root: XmlElement::new("w:settings"),
        }
    }
}

impl DocumentSettings {
    pub(crate) fn parse_settings_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut s = Self {
            declaration: xml.declaration,
            root_qname: xml.root.qname.clone(),
            root_attrs: xml.root.attrs.clone(),
            namespaces: xml.root_namespaces,
            raw_root: xml.root.clone(),
            ..Self::default()
        };
        s.compatibility_mode = 12; // ECMA-376 default when compatibilityMode setting is absent

        for c in xml.root.child_elements() {
            match c.qname.as_str() {
                "w:defaultTabStop" => {
                    if let Some(v) = c.attr("w:val").and_then(|x| x.parse::<i32>().ok()) {
                        s.default_tab_stop = Twip(v.max(20));
                    }
                }
                "w:evenAndOddHeaders" => s.even_and_odd_headers = parse_on_off(c),
                "w:adjustLineHeightInTable" => s.adjust_line_height_in_table = parse_on_off(c),
                "w:autoSpaceDE" => s.auto_space_de = parse_on_off(c),
                "w:autoSpaceDN" => s.auto_space_dn = parse_on_off(c),
                "w:themeFontLang" => {
                    s.theme_lang_latin = c.attr("w:val").map(str::to_string);
                    s.theme_lang_east_asia = c.attr("w:eastAsia").map(str::to_string);
                    s.theme_lang_bidi = c.attr("w:bidi").map(str::to_string);
                }
                "w:compat" => {
                    for cs in c.child_elements() {
                        if cs.qname == "w:adjustLineHeightInTable" {
                            s.adjust_line_height_in_table = parse_on_off(cs);
                        } else if cs.qname == "w:compatSetting"
                            && cs.attr("w:name") == Some("compatibilityMode")
                        {
                            if let Some(m) = cs.attr("w:val").and_then(|v| v.parse::<u16>().ok()) {
                                if m == 13 {
                                    return Err(XmlError::MalformedSyntax(
                                        "invalid compatibilityMode 13 rejected per [MS-DOCX]",
                                    ));
                                }
                                s.compatibility_mode = m;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(s)
    }

    pub fn serialize_settings_xml(&self) -> Vec<u8> {
        let mut root = self.raw_root.clone();
        if root.qname.is_empty() {
            root.qname = if self.root_qname.is_empty() {
                "w:settings".to_string()
            } else {
                self.root_qname.clone()
            };
        }
        let mut namespaces = self.namespaces.clone();
        let has_w_ns = root.attrs.iter().any(|(k, _)| k == "xmlns:w")
            || namespaces.uri_for_prefix("w").is_some();
        if !has_w_ns {
            root.set_attr(
                "xmlns:w",
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            );
            namespaces.insert_or_keep(
                "xmlns:w".to_string(),
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
            );
        }

        // Sync w:defaultTabStop
        let has_tab = root.find_child("w:defaultTabStop").is_some();
        if has_tab || self.default_tab_stop != Twip(720) {
            upsert_child_attr(
                &mut root,
                "w:defaultTabStop",
                &[("w:val", self.default_tab_stop.0.to_string())],
            );
        }

        // Sync on/off boolean switches
        sync_settings_on_off(
            &mut root,
            "w:evenAndOddHeaders",
            self.even_and_odd_headers,
            false,
        );
        // ECMA-376 Part 1 §17.15.3.1: adjustLineHeightInTable belongs inside w:compat.
        remove_child_by_qname(&mut root, "w:adjustLineHeightInTable");
        sync_compat_on_off(
            &mut root,
            "w:adjustLineHeightInTable",
            self.adjust_line_height_in_table,
        );
        sync_settings_on_off(&mut root, "w:autoSpaceDE", self.auto_space_de, true);
        sync_settings_on_off(&mut root, "w:autoSpaceDN", self.auto_space_dn, true);

        // Sync w:themeFontLang
        let has_lang = root.find_child("w:themeFontLang").is_some();
        let is_default_lang = self.theme_lang_latin.as_deref() == Some("en-US")
            && self.theme_lang_east_asia.as_deref() == Some("ko-KR")
            && self.theme_lang_bidi.is_none();
        if has_lang
            || (!is_default_lang
                && (self.theme_lang_latin.is_some()
                    || self.theme_lang_east_asia.is_some()
                    || self.theme_lang_bidi.is_some()))
        {
            let mut attrs = Vec::new();
            if let Some(v) = &self.theme_lang_latin {
                attrs.push(("w:val", v.clone()));
            }
            if let Some(v) = &self.theme_lang_east_asia {
                attrs.push(("w:eastAsia", v.clone()));
            }
            if let Some(v) = &self.theme_lang_bidi {
                attrs.push(("w:bidi", v.clone()));
            }
            if attrs.is_empty() {
                remove_child_by_qname(&mut root, "w:themeFontLang");
            } else {
                upsert_child_attr(&mut root, "w:themeFontLang", &attrs);
            }
        }

        // Sync w:compat / w:compatSetting[w:name="compatibilityMode"]
        let compat_has_mode = root
            .find_child("w:compat")
            .map(|c| {
                c.child_elements().any(|cs| {
                    cs.qname == "w:compatSetting" && cs.attr("w:name") == Some("compatibilityMode")
                })
            })
            .unwrap_or(false);
        if compat_has_mode || self.compatibility_mode != 12 {
            let mode_val = if self.compatibility_mode == 13 {
                15
            } else {
                self.compatibility_mode
            };
            sync_compat_mode(&mut root, mode_val);
        }

        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: self.declaration.clone().or_else(|| {
                Some("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string())
            }),
            root_namespaces: namespaces,
            root,
        })
    }
}

/// Canonical ECMA-376 Part 1 §17.15.1.78 (`CT_Settings`, `xsd:sequence`) child order.
const CT_SETTINGS_ORDER: &[&str] = &[
    "writeProtection",
    "view",
    "zoom",
    "removePersonalInformation",
    "removeDateAndTime",
    "doNotDisplayPageBoundaries",
    "displayBackgroundShape",
    "printPostScriptOverText",
    "printFractionalCharacterWidth",
    "printFormsData",
    "embedTrueTypeFonts",
    "embedSystemFonts",
    "saveSubsetFonts",
    "saveFormsData",
    "mirrorMargins",
    "alignBordersAndEdges",
    "bordersDoNotSurroundHeader",
    "bordersDoNotSurroundFooter",
    "gutterAtTop",
    "hideSpellingErrors",
    "hideGrammaticalErrors",
    "activeWritingStyle",
    "proofState",
    "formsDesign",
    "attachedTemplate",
    "linkStyles",
    "stylePaneFormatFilter",
    "stylePaneSortMethod",
    "documentType",
    "mailMerge",
    "revisionView",
    "trackRevisions",
    "doNotTrackMoves",
    "doNotTrackFormatting",
    "documentProtection",
    "autoFormatOverride",
    "styleLockTheme",
    "styleLockStyles",
    "defaultTabStop",
    "autoHyphenation",
    "consecutiveHyphenLimit",
    "hyphenationZone",
    "doNotHyphenateCaps",
    "showEnvelope",
    "summaryLength",
    "clickAndTypeStyle",
    "defaultTableStyle",
    "evenAndOddHeaders",
    "bookFoldRevPrinting",
    "bookFoldPrinting",
    "bookFoldPrintingSheets",
    "drawingGridHorizontalSpacing",
    "drawingGridVerticalSpacing",
    "displayHorizontalDrawingGridEvery",
    "displayVerticalDrawingGridEvery",
    "doNotUseMarginsForDrawingGridOrigin",
    "drawingGridHorizontalOrigin",
    "drawingGridVerticalOrigin",
    "doNotShadeFormData",
    "noPunctuationKerning",
    "characterSpacingControl",
    "printTwoOnOne",
    "strictFirstAndLastChars",
    "noLineBreaksAfter",
    "noLineBreaksBefore",
    "savePreviewPicture",
    "doNotValidateAgainstSchema",
    "saveInvalidXml",
    "ignoreMixedContent",
    "alwaysShowPlaceholderText",
    "doNotDemarcateInvalidXml",
    "saveXmlDataOnly",
    "useXSLTWhenSaving",
    "saveThroughXslt",
    "showXMLTags",
    "alwaysMergeEmptyNamespace",
    "updateFields",
    "hdrShapeDefaults",
    "footnotePr",
    "endnotePr",
    "compat",
    "docVars",
    "rsids",
    "mathPr",
    "attachedSchema",
    "themeFontLang",
    "clrSchemeMapping",
    "doNotIncludeSubdocsInStats",
    "doNotAutoCompressPictures",
    "forceUpgrade",
    "captions",
    "readModeInkLockDown",
    "smartTagType",
    "schemaLibrary",
    "shapeDefaults",
    "doNotEmbedSmartTags",
    "decimalSymbol",
    "listSeparator",
];

fn settings_child_rank(qname: &str) -> usize {
    let local = qname.rsplit_once(':').map(|(_, l)| l).unwrap_or(qname);
    CT_SETTINGS_ORDER
        .iter()
        .position(|&name| name == local)
        .unwrap_or(CT_SETTINGS_ORDER.len())
}

fn insert_settings_child_ordered(parent: &mut XmlElement, el: XmlElement) {
    let target_rank = settings_child_rank(&el.qname);
    let insert_idx = parent
        .children
        .iter()
        .position(|node| {
            matches!(node, XmlNode::Element(existing) if settings_child_rank(&existing.qname) > target_rank)
        })
        .unwrap_or(parent.children.len());
    parent.children.insert(insert_idx, XmlNode::Element(el));
}

fn remove_child_by_qname(parent: &mut XmlElement, qname: &str) {
    parent
        .children
        .retain(|n| !matches!(n, XmlNode::Element(e) if e.qname == qname));
}

fn upsert_child_attr(parent: &mut XmlElement, qname: &str, attrs: &[(&str, String)]) {
    for node in &mut parent.children {
        if let XmlNode::Element(el) = node {
            if el.qname == qname {
                el.attrs.clear();
                for (k, v) in attrs {
                    el.set_attr(*k, v.clone());
                }
                return;
            }
        }
    }
    let mut el = XmlElement::new(qname);
    for (k, v) in attrs {
        el.set_attr(*k, v.clone());
    }
    insert_settings_child_ordered(parent, el);
}

fn sync_settings_on_off(parent: &mut XmlElement, qname: &str, value: bool, default_val: bool) {
    let exists = parent.find_child(qname).is_some();
    if value == default_val && !exists {
        return;
    }
    if value {
        upsert_child_attr(parent, qname, &[]);
    } else if !default_val {
        remove_child_by_qname(parent, qname);
    } else {
        upsert_child_attr(parent, qname, &[("w:val", "0".to_string())]);
    }
}

fn sync_compat_on_off(root: &mut XmlElement, qname: &str, value: bool) {
    let compat_idx = root
        .children
        .iter()
        .position(|n| matches!(n, XmlNode::Element(e) if e.qname == "w:compat"));
    if !value {
        if let Some(idx) = compat_idx {
            if let XmlNode::Element(compat) = &mut root.children[idx] {
                remove_child_by_qname(compat, qname);
            }
        }
        return;
    }
    if let Some(idx) = compat_idx {
        if let XmlNode::Element(compat) = &mut root.children[idx] {
            if compat.find_child(qname).is_none() {
                // Insert before any w:compatSetting elements per CT_Compat sequence order
                let pos = compat
                    .children
                    .iter()
                    .position(|n| matches!(n, XmlNode::Element(e) if e.qname == "w:compatSetting"))
                    .unwrap_or(compat.children.len());
                compat
                    .children
                    .insert(pos, XmlNode::Element(XmlElement::new(qname)));
            }
        }
    } else {
        let mut compat = XmlElement::new("w:compat");
        compat
            .children
            .push(XmlNode::Element(XmlElement::new(qname)));
        insert_settings_child_ordered(root, compat);
    }
}

fn sync_compat_mode(root: &mut XmlElement, mode: u16) {
    let mode_s = mode.to_string();
    for node in &mut root.children {
        if let XmlNode::Element(compat) = node {
            if compat.qname == "w:compat" {
                for cn in &mut compat.children {
                    if let XmlNode::Element(cs) = cn {
                        if cs.qname == "w:compatSetting"
                            && cs.attr("w:name") == Some("compatibilityMode")
                        {
                            cs.set_attr("w:val", mode_s);
                            return;
                        }
                    }
                }
                let mut cs = XmlElement::new("w:compatSetting");
                cs.set_attr("w:name", "compatibilityMode");
                cs.set_attr("w:uri", "http://schemas.microsoft.com/office/word");
                cs.set_attr("w:val", mode_s);
                compat.children.push(XmlNode::Element(cs));
                return;
            }
        }
    }
    let mut compat = XmlElement::new("w:compat");
    let mut cs = XmlElement::new("w:compatSetting");
    cs.set_attr("w:name", "compatibilityMode");
    cs.set_attr("w:uri", "http://schemas.microsoft.com/office/word");
    cs.set_attr("w:val", mode_s);
    compat.children.push(XmlNode::Element(cs));
    insert_settings_child_ordered(root, compat);
}

/// Header or footer story (`word/header*.xml`, `word/footer*.xml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderFooterStory {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub blocks: Vec<Block>,
    pub summary_mask: BlockSummaryMask,
}

impl HeaderFooterStory {
    pub fn new_header(blocks: Vec<Block>) -> Self {
        Self::new_story("w:hdr", blocks)
    }

    pub fn new_footer(blocks: Vec<Block>) -> Self {
        Self::new_story("w:ftr", blocks)
    }

    fn new_story(root_qname: &str, blocks: Vec<Block>) -> Self {
        let mut mask = BlockSummaryMask::new();
        for b in &blocks {
            mask = mask.union(b.summary_mask());
        }
        let mut namespaces = NamespaceRegistry::default();
        namespaces.insert_or_keep(
            "xmlns:w".to_string(),
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
        );
        namespaces.insert_or_keep(
            "xmlns:r".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships".to_string(),
        );
        Self {
            declaration: Some(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string(),
            ),
            root_qname: root_qname.to_string(),
            root_attrs: vec![
                (
                    "xmlns:w".to_string(),
                    "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
                ),
                (
                    "xmlns:r".to_string(),
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
                        .to_string(),
                ),
            ],
            namespaces,
            blocks,
            summary_mask: mask,
        }
    }

    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut blocks = Vec::new();
        let mut mask = BlockSummaryMask::new();
        for c in xml.root.child_elements() {
            let b = parse_block(c);
            mask = mask.union(b.summary_mask());
            blocks.push(b);
        }
        Ok(Self {
            declaration: xml.declaration,
            root_qname: xml.root.qname,
            root_attrs: xml.root.attrs,
            namespaces: xml.root_namespaces,
            blocks,
            summary_mask: mask,
        })
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut root = XmlElement {
            qname: self.root_qname.clone(),
            attrs: self.root_attrs.clone(),
            children: Vec::new(),
        };
        for b in &self.blocks {
            root.children.push(XmlNode::Element(serialize_block(b)));
        }
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: self.declaration.clone(),
            root_namespaces: self.namespaces.clone(),
            root,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteEntry {
    pub id: i32,
    pub note_type: Option<String>, // e.g., "separator", "continuationSeparator"
    pub extra_attrs: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    pub summary_mask: BlockSummaryMask,
}

/// Lossless `word/footnotes.xml` or `word/endnotes.xml` story part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesStory {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub item_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub notes: BTreeMap<i32, NoteEntry>,
    pub order: Vec<i32>,
}

impl NotesStory {
    pub fn new_footnotes() -> Self {
        Self::new_empty("w:footnotes", "w:footnote")
    }

    pub fn new_endnotes() -> Self {
        Self::new_empty("w:endnotes", "w:endnote")
    }

    fn new_empty(root_qname: &str, item_qname: &str) -> Self {
        let mut namespaces = NamespaceRegistry::default();
        namespaces.insert_or_keep(
            "xmlns:w".to_string(),
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
        );
        namespaces.insert_or_keep(
            "xmlns:r".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships".to_string(),
        );
        Self {
            declaration: Some(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string(),
            ),
            root_qname: root_qname.to_string(),
            item_qname: item_qname.to_string(),
            root_attrs: vec![
                (
                    "xmlns:w".to_string(),
                    "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
                ),
                (
                    "xmlns:r".to_string(),
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
                        .to_string(),
                ),
            ],
            namespaces,
            notes: BTreeMap::new(),
            order: Vec::new(),
        }
    }

    pub fn upsert_note(&mut self, entry: NoteEntry) {
        let id = entry.id;
        if !self.order.contains(&id) {
            self.order.push(id);
        }
        self.notes.insert(id, entry);
    }

    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let item_qname = if xml.root.local_name() == "endnotes" {
            "w:endnote".to_string()
        } else {
            "w:footnote".to_string()
        };
        let mut notes = BTreeMap::new();
        let mut order = Vec::new();

        for c in xml.root.child_elements() {
            if c.local_name() != "footnote" && c.local_name() != "endnote" {
                continue;
            }
            let id = c
                .attr("w:id")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let note_type = c.attr("w:type").map(str::to_string);
            let extra_attrs: Vec<(String, String)> = c
                .attrs
                .iter()
                .filter(|(k, _)| k != "w:id" && k != "w:type")
                .cloned()
                .collect();
            let mut blocks = Vec::new();
            let mut mask = BlockSummaryMask::new();
            for bc in c.child_elements() {
                let b = parse_block(bc);
                mask = mask.union(b.summary_mask());
                blocks.push(b);
            }
            order.push(id);
            notes.insert(
                id,
                NoteEntry {
                    id,
                    note_type,
                    extra_attrs,
                    blocks,
                    summary_mask: mask,
                },
            );
        }

        Ok(Self {
            declaration: xml.declaration,
            root_qname: xml.root.qname,
            item_qname,
            root_attrs: xml.root.attrs,
            namespaces: xml.root_namespaces,
            notes,
            order,
        })
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut root = XmlElement {
            qname: self.root_qname.clone(),
            attrs: self.root_attrs.clone(),
            children: Vec::new(),
        };
        let mut emitted = std::collections::BTreeSet::new();
        for id in &self.order {
            if emitted.insert(*id) {
                if let Some(entry) = self.notes.get(id) {
                    root.children
                        .push(XmlNode::Element(self.serialize_note_entry(entry)));
                }
            }
        }
        for (id, entry) in &self.notes {
            if emitted.insert(*id) {
                root.children
                    .push(XmlNode::Element(self.serialize_note_entry(entry)));
            }
        }
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: self.declaration.clone(),
            root_namespaces: self.namespaces.clone(),
            root,
        })
    }

    fn serialize_note_entry(&self, entry: &NoteEntry) -> XmlElement {
        let mut el = XmlElement::new(self.item_qname.clone());
        if let Some(nt) = &entry.note_type {
            el.set_attr("w:type", nt);
        }
        el.set_attr("w:id", entry.id.to_string());
        for (k, v) in &entry.extra_attrs {
            el.set_attr(k, v);
        }
        for b in &entry.blocks {
            el.children.push(XmlNode::Element(serialize_block(b)));
        }
        el
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentEntry {
    pub id: String,
    pub author: String,
    pub date: Option<String>,
    pub initials: Option<String>,
    pub extra_attrs: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    pub summary_mask: BlockSummaryMask,
}

/// Lossless `word/comments.xml` story part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentsStory {
    pub declaration: Option<String>,
    pub root_qname: String,
    pub root_attrs: Vec<(String, String)>,
    pub namespaces: NamespaceRegistry,
    pub comments: BTreeMap<String, CommentEntry>,
    pub order: Vec<String>,
}

impl CommentsStory {
    pub fn new() -> Self {
        let mut namespaces = NamespaceRegistry::default();
        namespaces.insert_or_keep(
            "xmlns:w".to_string(),
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
        );
        namespaces.insert_or_keep(
            "xmlns:r".to_string(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships".to_string(),
        );
        Self {
            declaration: Some(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".to_string(),
            ),
            root_qname: "w:comments".to_string(),
            root_attrs: vec![
                (
                    "xmlns:w".to_string(),
                    "http://schemas.openxmlformats.org/wordprocessingml/2006/main".to_string(),
                ),
                (
                    "xmlns:r".to_string(),
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
                        .to_string(),
                ),
            ],
            namespaces,
            comments: BTreeMap::new(),
            order: Vec::new(),
        }
    }

    pub fn upsert_comment(&mut self, entry: CommentEntry) {
        let id = entry.id.clone();
        if !self.order.contains(&id) {
            self.order.push(id.clone());
        }
        self.comments.insert(id, entry);
    }

    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, XmlError> {
        let xml = docx4_xml::parse_xml_bytes(bytes, limits)?;
        let mut comments = BTreeMap::new();
        let mut order = Vec::new();

        for c in xml.root.child_elements() {
            if c.local_name() != "comment" {
                continue;
            }
            let id = c.attr("w:id").unwrap_or("0").to_string();
            let author = c.attr("w:author").unwrap_or("").to_string();
            let date = c.attr("w:date").map(str::to_string);
            let initials = c.attr("w:initials").map(str::to_string);
            let extra_attrs = c
                .attrs
                .iter()
                .filter(|(k, _)| {
                    !matches!(k.as_str(), "w:id" | "w:author" | "w:date" | "w:initials")
                })
                .cloned()
                .collect();
            let mut blocks = Vec::new();
            let mut mask = BlockSummaryMask::new();
            mask.insert_flag(BlockSummaryMask::HAS_COMMENT);
            mask.insert_bloom_token(&author);
            for bc in c.child_elements() {
                let b = parse_block(bc);
                mask = mask.union(b.summary_mask());
                blocks.push(b);
            }
            order.push(id.clone());
            comments.insert(
                id.clone(),
                CommentEntry {
                    id,
                    author,
                    date,
                    initials,
                    extra_attrs,
                    blocks,
                    summary_mask: mask,
                },
            );
        }

        Ok(Self {
            declaration: xml.declaration,
            root_qname: xml.root.qname,
            root_attrs: xml.root.attrs,
            namespaces: xml.root_namespaces,
            comments,
            order,
        })
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut root = XmlElement {
            qname: self.root_qname.clone(),
            attrs: self.root_attrs.clone(),
            children: Vec::new(),
        };
        let mut emitted = std::collections::BTreeSet::new();
        for id in &self.order {
            if emitted.insert(id.clone()) {
                if let Some(cm) = self.comments.get(id) {
                    root.children
                        .push(XmlNode::Element(serialize_comment_entry(cm)));
                }
            }
        }
        for (id, cm) in &self.comments {
            if emitted.insert(id.clone()) {
                root.children
                    .push(XmlNode::Element(serialize_comment_entry(cm)));
            }
        }
        docx4_xml::serialize_xml_document(&XmlDocument {
            declaration: self.declaration.clone(),
            root_namespaces: self.namespaces.clone(),
            root,
        })
    }
}

impl Default for CommentsStory {
    fn default() -> Self {
        Self::new()
    }
}

fn serialize_comment_entry(cm: &CommentEntry) -> XmlElement {
    let mut el = XmlElement::new("w:comment");
    el.set_attr("w:id", &cm.id);
    el.set_attr("w:author", &cm.author);
    if let Some(d) = &cm.date {
        el.set_attr("w:date", d);
    }
    if let Some(ini) = &cm.initials {
        el.set_attr("w:initials", ini);
    }
    for (k, v) in &cm.extra_attrs {
        el.set_attr(k, v);
    }
    for b in &cm.blocks {
        el.children.push(XmlNode::Element(serialize_block(b)));
    }
    el
}

#[cfg(test)]
mod ct_settings_order_tests {
    use super::*;

    #[test]
    fn settings_serialize_preserves_ecma376_ct_settings_child_sequence_order() {
        let seed_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"
            xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml">
  <w:zoom w:percent="100"/>
  <w:trackRevisions/>
  <w:rsids><w:rsidRoot w:val="00112233"/></w:rsids>
  <m:mathPr/>
  <w:decimalSymbol w:val="."/>
  <w:listSeparator w:val=","/>
  <w14:docId w14:val="ABCDEF01"/>
</w:settings>"#;

        let mut settings = DocumentSettings::parse_settings_xml(seed_xml, &XmlLimits::default())
            .expect("parse settings seed");
        settings.default_tab_stop = Twip(540);
        settings.even_and_odd_headers = true;
        settings.adjust_line_height_in_table = true;
        settings.compatibility_mode = 15;
        settings.theme_lang_latin = Some("en-GB".to_string());
        settings.theme_lang_east_asia = Some("ja-JP".to_string());

        let out = settings.serialize_settings_xml();
        let reparsed = docx4_xml::parse_xml_bytes(&out, &XmlLimits::default())
            .expect("serialized settings must be valid XML");
        let child_locals: Vec<&str> = reparsed
            .root
            .child_elements()
            .map(|e| e.local_name())
            .collect();

        // Verify strict monotonic ECMA-376 CT_Settings sequence rank across all children
        let ranks: Vec<usize> = child_locals
            .iter()
            .map(|name| settings_child_rank(name))
            .collect();
        for win in ranks.windows(2) {
            assert!(
                win[0] <= win[1],
                "CT_Settings sequence violation in {:?} (ranks {:?})",
                child_locals,
                ranks
            );
        }

        // Verify exact expected ordering of upserted & preserved siblings
        assert_eq!(
            child_locals,
            vec![
                "zoom",
                "trackRevisions",
                "defaultTabStop",
                "evenAndOddHeaders",
                "compat",
                "rsids",
                "mathPr",
                "themeFontLang",
                "decimalSymbol",
                "listSeparator",
                "docId",
            ]
        );

        // Verify w:adjustLineHeightInTable sits inside w:compat before w:compatSetting
        let compat = reparsed
            .root
            .find_child("w:compat")
            .expect("w:compat must exist");
        let compat_children: Vec<&str> = compat.child_elements().map(|e| e.local_name()).collect();
        assert_eq!(
            compat_children,
            vec!["adjustLineHeightInTable", "compatSetting"]
        );

        // Verify roundtrip re-parse recovers every field identically
        let roundtripped = DocumentSettings::parse_settings_xml(&out, &XmlLimits::default())
            .expect("reparse roundtripped settings");
        assert_eq!(roundtripped.default_tab_stop, Twip(540));
        assert!(roundtripped.even_and_odd_headers);
        assert!(roundtripped.adjust_line_height_in_table);
        assert_eq!(roundtripped.compatibility_mode, 15);
        assert_eq!(roundtripped.theme_lang_latin.as_deref(), Some("en-GB"));
        assert_eq!(roundtripped.theme_lang_east_asia.as_deref(), Some("ja-JP"));
    }
}
