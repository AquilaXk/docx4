// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use docx4_xml::{
    parse_xml_bytes,
    stream_writer::{XmlStreamWriter, XmlWriterConfig},
    xsd_datatypes::{parse_xsd_datetime, IsoDateTimeUtc},
    XmlLimits,
};

use crate::{EntryPayload, OpcError, OpcPackage};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoreDocumentProperties {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub keywords: Option<String>,
    pub description: Option<String>,
    pub last_modified_by: Option<String>,
    pub revision: Option<u32>,
    pub category: Option<String>,
    pub content_status: Option<String>,
    pub language: Option<String>,
    pub created_iso: Option<String>,
    pub modified_iso: Option<String>,
}

impl CoreDocumentProperties {
    pub fn created_parsed(&self) -> Option<IsoDateTimeUtc> {
        self.created_iso.as_deref().and_then(parse_xsd_datetime)
    }

    pub fn modified_parsed(&self) -> Option<IsoDateTimeUtc> {
        self.modified_iso.as_deref().and_then(parse_xsd_datetime)
    }

    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, OpcError> {
        let doc = parse_xml_bytes(bytes, limits)?;
        let mut props = Self::default();
        for ch in doc.root.child_elements() {
            let txt = ch.text_concat();
            if txt.is_empty() {
                continue;
            }
            match ch.local_name() {
                "title" => props.title = Some(txt),
                "subject" => props.subject = Some(txt),
                "creator" => props.creator = Some(txt),
                "keywords" => props.keywords = Some(txt),
                "description" => props.description = Some(txt),
                "lastModifiedBy" => props.last_modified_by = Some(txt),
                "revision" => props.revision = txt.trim().parse::<u32>().ok(),
                "category" => props.category = Some(txt),
                "contentStatus" => props.content_status = Some(txt),
                "language" => props.language = Some(txt),
                "created" => props.created_iso = Some(txt),
                "modified" => props.modified_iso = Some(txt),
                _ => {}
            }
        }
        Ok(props)
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut w = XmlStreamWriter::with_config(XmlWriterConfig {
            auto_preserve_space_on_w_t: false,
            ..XmlWriterConfig::default()
        });
        w.start_element(
            "cp:coreProperties",
            &[
                (
                    "xmlns:cp",
                    "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
                ),
                ("xmlns:dc", "http://purl.org/dc/elements/1.1/"),
                ("xmlns:dcterms", "http://purl.org/dc/terms/"),
                ("xmlns:dcmitype", "http://purl.org/dc/dcmitype/"),
                ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"),
            ],
        );
        write_opt_el(&mut w, "dc:title", self.title.as_deref());
        write_opt_el(&mut w, "dc:subject", self.subject.as_deref());
        write_opt_el(&mut w, "dc:creator", self.creator.as_deref());
        write_opt_el(&mut w, "cp:keywords", self.keywords.as_deref());
        write_opt_el(&mut w, "dc:description", self.description.as_deref());
        write_opt_el(
            &mut w,
            "cp:lastModifiedBy",
            self.last_modified_by.as_deref(),
        );
        if let Some(rev) = self.revision {
            w.write_text_element("cp:revision", &rev.to_string());
        }
        write_opt_el(&mut w, "cp:category", self.category.as_deref());
        write_opt_el(&mut w, "cp:contentStatus", self.content_status.as_deref());
        write_opt_el(&mut w, "dc:language", self.language.as_deref());
        if let Some(created) = &self.created_iso {
            w.start_element("dcterms:created", &[("xsi:type", "dcterms:W3CDTF")]);
            w.write_text(created);
            w.end_element();
        }
        if let Some(modified) = &self.modified_iso {
            w.start_element("dcterms:modified", &[("xsi:type", "dcterms:W3CDTF")]);
            w.write_text(modified);
            w.end_element();
        }
        w.end_element();
        w.finish_bytes()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtendedAppProperties {
    pub template: String,
    pub application: String,
    pub app_version: String,
    pub pages: Option<u32>,
    pub words: Option<u32>,
    pub characters: Option<u32>,
    pub characters_with_spaces: Option<u32>,
    pub lines: Option<u32>,
    pub paragraphs: Option<u32>,
    pub total_time_minutes: Option<u32>,
    pub company: Option<String>,
    pub doc_security: u32,
}

impl Default for ExtendedAppProperties {
    fn default() -> Self {
        Self {
            template: String::from("Normal.dotm"),
            application: String::from("docx4"),
            app_version: String::from("16.0000"),
            pages: None,
            words: None,
            characters: None,
            characters_with_spaces: None,
            lines: None,
            paragraphs: None,
            total_time_minutes: Some(0),
            company: None,
            doc_security: 0,
        }
    }
}

impl ExtendedAppProperties {
    pub fn parse_xml(bytes: &[u8], limits: &XmlLimits) -> Result<Self, OpcError> {
        let doc = parse_xml_bytes(bytes, limits)?;
        let mut app = Self::default();
        for ch in doc.root.child_elements() {
            let txt = ch.text_concat();
            match ch.local_name() {
                "Template" if !txt.is_empty() => app.template = txt,
                "Application" if !txt.is_empty() => app.application = txt,
                "AppVersion" if !txt.is_empty() => app.app_version = txt,
                "Pages" => app.pages = txt.trim().parse().ok(),
                "Words" => app.words = txt.trim().parse().ok(),
                "Characters" => app.characters = txt.trim().parse().ok(),
                "CharactersWithSpaces" => app.characters_with_spaces = txt.trim().parse().ok(),
                "Lines" => app.lines = txt.trim().parse().ok(),
                "Paragraphs" => app.paragraphs = txt.trim().parse().ok(),
                "TotalTime" => app.total_time_minutes = txt.trim().parse().ok(),
                "Company" if !txt.is_empty() => app.company = Some(txt),
                "DocSecurity" => app.doc_security = txt.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
        Ok(app)
    }

    pub fn serialize_xml(&self) -> Vec<u8> {
        let mut w = XmlStreamWriter::with_config(XmlWriterConfig {
            auto_preserve_space_on_w_t: false,
            ..XmlWriterConfig::default()
        });
        w.start_element(
            "Properties",
            &[
                (
                    "xmlns",
                    "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties",
                ),
                (
                    "xmlns:vt",
                    "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes",
                ),
            ],
        );
        w.write_text_element("Template", &self.template);
        if let Some(t) = self.total_time_minutes {
            w.write_text_element("TotalTime", &t.to_string());
        }
        if let Some(p) = self.pages {
            w.write_text_element("Pages", &p.to_string());
        }
        if let Some(wd) = self.words {
            w.write_text_element("Words", &wd.to_string());
        }
        if let Some(c) = self.characters {
            w.write_text_element("Characters", &c.to_string());
        }
        w.write_text_element("Application", &self.application);
        w.write_text_element("DocSecurity", &self.doc_security.to_string());
        if let Some(l) = self.lines {
            w.write_text_element("Lines", &l.to_string());
        }
        if let Some(pr) = self.paragraphs {
            w.write_text_element("Paragraphs", &pr.to_string());
        }
        if let Some(cws) = self.characters_with_spaces {
            w.write_text_element("CharactersWithSpaces", &cws.to_string());
        }
        if let Some(comp) = &self.company {
            w.write_text_element("Company", comp);
        }
        w.write_text_element("AppVersion", &self.app_version);
        w.end_element();
        w.finish_bytes()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CustomPropValue {
    Text(String),
    Int32(i32),
    Float64(f64),
    Bool(bool),
    FileTimeIso(String),
}

pub fn parse_custom_properties_xml(
    bytes: &[u8],
    limits: &XmlLimits,
) -> Result<BTreeMap<String, CustomPropValue>, OpcError> {
    let doc = parse_xml_bytes(bytes, limits)?;
    let mut map = BTreeMap::new();
    for prop in doc.root.child_elements() {
        if prop.local_name() != "property" {
            continue;
        }
        let name = match prop.attr("name").or_else(|| prop.attr_by_local("name")) {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => continue,
        };
        if let Some(val_el) = prop.child_elements().next() {
            let raw = val_el.text_concat();
            let parsed = match val_el.local_name() {
                "lpwstr" | "lpstr" | "bstr" => CustomPropValue::Text(raw),
                "i4" | "int" | "i2" => CustomPropValue::Int32(raw.trim().parse().unwrap_or(0)),
                "r8" | "r4" => CustomPropValue::Float64(raw.trim().parse().unwrap_or(0.0)),
                "bool" => CustomPropValue::Bool(raw.trim() == "true" || raw.trim() == "1"),
                "filetime" | "date" => CustomPropValue::FileTimeIso(raw),
                _ => CustomPropValue::Text(raw),
            };
            map.insert(name, parsed);
        }
    }
    Ok(map)
}

pub fn serialize_custom_properties_xml(props: &BTreeMap<String, CustomPropValue>) -> Vec<u8> {
    const FMTID_USER_DEFINED: &str = "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}";
    let mut w = XmlStreamWriter::with_config(XmlWriterConfig {
        auto_preserve_space_on_w_t: false,
        ..XmlWriterConfig::default()
    });
    w.start_element(
        "Properties",
        &[
            (
                "xmlns",
                "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties",
            ),
            (
                "xmlns:vt",
                "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes",
            ),
        ],
    );
    for (idx, (name, val)) in props.iter().enumerate() {
        let pid = (idx + 2).to_string();
        w.start_element(
            "property",
            &[("fmtid", FMTID_USER_DEFINED), ("pid", &pid), ("name", name)],
        );
        match val {
            CustomPropValue::Text(s) => w.write_text_element("vt:lpwstr", s),
            CustomPropValue::Int32(n) => w.write_text_element("vt:i4", &n.to_string()),
            CustomPropValue::Float64(f) => w.write_text_element("vt:r8", &format!("{}", f)),
            CustomPropValue::Bool(b) => {
                w.write_text_element("vt:bool", if *b { "true" } else { "false" })
            }
            CustomPropValue::FileTimeIso(dt) => w.write_text_element("vt:filetime", dt),
        }
        w.end_element();
    }
    w.end_element();
    w.finish_bytes()
}

pub type PackageMetadataTuple = (
    Option<CoreDocumentProperties>,
    Option<ExtendedAppProperties>,
    BTreeMap<String, CustomPropValue>,
);

pub fn read_package_metadata(
    pkg: &OpcPackage,
    limits: &XmlLimits,
) -> Result<PackageMetadataTuple, OpcError> {
    let core = match pkg.part_bytes("docProps/core.xml") {
        Some(b) => Some(CoreDocumentProperties::parse_xml(b, limits)?),
        None => None,
    };
    let app = match pkg.part_bytes("docProps/app.xml") {
        Some(b) => Some(ExtendedAppProperties::parse_xml(b, limits)?),
        None => None,
    };
    let custom = match pkg.part_bytes("docProps/custom.xml") {
        Some(b) => parse_custom_properties_xml(b, limits)?,
        None => BTreeMap::new(),
    };
    Ok((core, app, custom))
}

pub fn write_package_metadata(
    pkg: &mut OpcPackage,
    core: Option<&CoreDocumentProperties>,
    app: Option<&ExtendedAppProperties>,
    custom: Option<&BTreeMap<String, CustomPropValue>>,
) {
    if let Some(c) = core {
        pkg.entries.insert(
            String::from("docProps/core.xml"),
            EntryPayload::DirtyUncompressed(c.serialize_xml()),
        );
        if let Some(ct) = &mut pkg.content_types {
            ct.register_override(
                "docProps/core.xml",
                "application/vnd.openxmlformats-package.core-properties+xml",
            );
        }
    }
    if let Some(a) = app {
        pkg.entries.insert(
            String::from("docProps/app.xml"),
            EntryPayload::DirtyUncompressed(a.serialize_xml()),
        );
        if let Some(ct) = &mut pkg.content_types {
            ct.register_override(
                "docProps/app.xml",
                "application/vnd.openxmlformats-officedocument.extended-properties+xml",
            );
        }
    }
    if let Some(cu) = custom {
        if !cu.is_empty() {
            pkg.entries.insert(
                String::from("docProps/custom.xml"),
                EntryPayload::DirtyUncompressed(serialize_custom_properties_xml(cu)),
            );
            if let Some(ct) = &mut pkg.content_types {
                ct.register_override(
                    "docProps/custom.xml",
                    "application/vnd.openxmlformats-officedocument.custom-properties+xml",
                );
            }
        }
    }
}

fn write_opt_el(w: &mut XmlStreamWriter, tag: &str, val: Option<&str>) {
    if let Some(s) = val {
        w.write_text_element(tag, s);
    }
}
