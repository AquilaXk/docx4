use std::collections::BTreeMap;

use crate::{OpcError, OpcPackage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OpcPartRole {
    ContentTypesManifest,
    PackageRelationships,
    PartRelationships,
    MainDocument,
    GlossaryDocument,
    Stylesheet,
    StylesWithEffects,
    DocumentSettings,
    WebSettings,
    FontTable,
    NumberingDefinitions,
    ThemePart,
    HeaderStory,
    FooterStory,
    FootnotesStory,
    EndnotesStory,
    CommentsStory,
    CommentsExtended,
    CommentsIds,
    PeopleDirectory,
    ChartSpace,
    ChartExSpace,
    ChartStyle,
    ChartColorStyle,
    DiagramData,
    DiagramLayout,
    DiagramQuickStyle,
    DiagramColors,
    DiagramDrawing,
    EmbeddedSpreadsheet,
    EmbeddedOleObject,
    AltChunkHtml,
    AltChunkRtf,
    AltChunkMht,
    CustomXmlData,
    CustomXmlProps,
    CoreProperties,
    ExtendedProperties,
    CustomProperties,
    DigitalSignatureOrigin,
    DigitalSignatureXml,
    EmbeddedFontOdttf,
    EmbeddedFontTtf,
    MediaRaster,
    MediaVectorMetafile,
    VmlDrawing,
    VbaProjectBinary,
    SubdocumentLink,
    ThumbnailImage,
    UnknownPart,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcPartInventoryRow {
    pub part_name: String,
    pub role: OpcPartRole,
    pub declared_mime: Option<String>,
    pub byte_len: usize,
    pub inbound_rel_count: usize,
    pub outbound_rel_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcInventorySummary {
    pub rows: Vec<OpcPartInventoryRow>,
    pub by_role_counts: BTreeMap<OpcPartRole, usize>,
    pub total_xml_bytes: usize,
    pub total_media_bytes: usize,
    pub total_embedded_bytes: usize,
    pub has_strict_namespaces: bool,
}

pub fn classify_mime_and_path(part_name: &str, mime: Option<&str>) -> OpcPartRole {
    if part_name.eq_ignore_ascii_case("[Content_Types].xml") {
        return OpcPartRole::ContentTypesManifest;
    }
    if part_name == "_rels/.rels" {
        return OpcPartRole::PackageRelationships;
    }
    if part_name.ends_with(".rels") {
        return OpcPartRole::PartRelationships;
    }

    if let Some(ct) = mime {
        if let Some(mapped) = classify_explicit_content_type(ct) {
            return mapped;
        }
    }
    classify_by_canonical_path_convention(part_name)
}

pub fn classify_explicit_content_type(ct: &str) -> Option<OpcPartRole> {
    let trimmed = ct.split(';').next().unwrap_or(ct).trim();
    let role = match trimmed {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
        | "application/vnd.ms-word.document.macroEnabled.main+xml"
        | "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml"
        | "application/vnd.ms-word.template.macroEnabledTemplate.main+xml" => {
            OpcPartRole::MainDocument
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml" => {
            OpcPartRole::GlossaryDocument
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml" => {
            OpcPartRole::Stylesheet
        }
        "application/vnd.ms-word.stylesWithEffects+xml" => OpcPartRole::StylesWithEffects,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml" => {
            OpcPartRole::DocumentSettings
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.webSettings+xml" => {
            OpcPartRole::WebSettings
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml" => {
            OpcPartRole::FontTable
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml" => {
            OpcPartRole::NumberingDefinitions
        }
        "application/vnd.openxmlformats-officedocument.theme+xml" => OpcPartRole::ThemePart,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml" => {
            OpcPartRole::HeaderStory
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml" => {
            OpcPartRole::FooterStory
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml" => {
            OpcPartRole::FootnotesStory
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml" => {
            OpcPartRole::EndnotesStory
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml" => {
            OpcPartRole::CommentsStory
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml" => {
            OpcPartRole::CommentsExtended
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.commentsIds+xml" => {
            OpcPartRole::CommentsIds
        }
        "application/vnd.openxmlformats-officedocument.wordprocessingml.people+xml" => {
            OpcPartRole::PeopleDirectory
        }
        "application/vnd.openxmlformats-officedocument.drawingml.chart+xml" => {
            OpcPartRole::ChartSpace
        }
        "application/vnd.ms-office.chartex+xml" => OpcPartRole::ChartExSpace,
        "application/vnd.ms-office.chartstyle+xml" => OpcPartRole::ChartStyle,
        "application/vnd.ms-office.chartcolorstyle+xml" => OpcPartRole::ChartColorStyle,
        "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml" => {
            OpcPartRole::DiagramData
        }
        "application/vnd.openxmlformats-officedocument.drawingml.diagramLayout+xml" => {
            OpcPartRole::DiagramLayout
        }
        "application/vnd.openxmlformats-officedocument.drawingml.diagramStyle+xml" => {
            OpcPartRole::DiagramQuickStyle
        }
        "application/vnd.openxmlformats-officedocument.drawingml.diagramColors+xml" => {
            OpcPartRole::DiagramColors
        }
        "application/vnd.ms-office.drawingml.diagramDrawing+xml" => OpcPartRole::DiagramDrawing,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        | "application/vnd.ms-excel" => OpcPartRole::EmbeddedSpreadsheet,
        "application/vnd.openxmlformats-officedocument.oleObject" => OpcPartRole::EmbeddedOleObject,
        "text/html" => OpcPartRole::AltChunkHtml,
        "application/rtf" | "text/rtf" => OpcPartRole::AltChunkRtf,
        "message/rfc822" => OpcPartRole::AltChunkMht,
        "application/vnd.openxmlformats-officedocument.customXmlProperties+xml" => {
            OpcPartRole::CustomXmlProps
        }
        "application/vnd.openxmlformats-package.core-properties+xml" => OpcPartRole::CoreProperties,
        "application/vnd.openxmlformats-officedocument.extended-properties+xml" => {
            OpcPartRole::ExtendedProperties
        }
        "application/vnd.openxmlformats-officedocument.custom-properties+xml" => {
            OpcPartRole::CustomProperties
        }
        "application/vnd.openxmlformats-package.digital-signature-origin" => {
            OpcPartRole::DigitalSignatureOrigin
        }
        "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml" => {
            OpcPartRole::DigitalSignatureXml
        }
        "application/vnd.openxmlformats-officedocument.obfuscatedFont" => {
            OpcPartRole::EmbeddedFontOdttf
        }
        "application/x-font-ttf" | "font/ttf" | "font/otf" => OpcPartRole::EmbeddedFontTtf,
        "application/vnd.openxmlformats-officedocument.vmlDrawing" => OpcPartRole::VmlDrawing,
        "application/vnd.ms-office.vbaProject" => OpcPartRole::VbaProjectBinary,
        "image/png" | "image/jpeg" | "image/gif" | "image/bmp" | "image/tiff" | "image/webp" => {
            OpcPartRole::MediaRaster
        }
        "image/x-emf" | "image/x-wmf" | "image/svg+xml" | "image/cgm" | "image/pict" => {
            OpcPartRole::MediaVectorMetafile
        }
        _ => return None,
    };
    Some(role)
}

pub fn classify_by_canonical_path_convention(part_name: &str) -> OpcPartRole {
    let lower = part_name.to_ascii_lowercase();
    if lower == "word/document.xml" || lower == "word/document2.xml" {
        return OpcPartRole::MainDocument;
    }
    if lower.starts_with("word/glossary/") && lower.ends_with("document.xml") {
        return OpcPartRole::GlossaryDocument;
    }
    if lower.ends_with("styleswitheffects.xml") {
        return OpcPartRole::StylesWithEffects;
    }
    if lower.ends_with("/styles.xml") {
        return OpcPartRole::Stylesheet;
    }
    if lower.ends_with("/websettings.xml") {
        return OpcPartRole::WebSettings;
    }
    if lower.ends_with("/settings.xml") {
        return OpcPartRole::DocumentSettings;
    }
    if lower.ends_with("/fonttable.xml") {
        return OpcPartRole::FontTable;
    }
    if lower.ends_with("/numbering.xml") {
        return OpcPartRole::NumberingDefinitions;
    }
    if lower.contains("/theme/theme") && lower.ends_with(".xml") {
        return OpcPartRole::ThemePart;
    }
    if lower.starts_with("word/header") && lower.ends_with(".xml") {
        return OpcPartRole::HeaderStory;
    }
    if lower.starts_with("word/footer") && lower.ends_with(".xml") {
        return OpcPartRole::FooterStory;
    }
    if lower == "word/footnotes.xml" {
        return OpcPartRole::FootnotesStory;
    }
    if lower == "word/endnotes.xml" {
        return OpcPartRole::EndnotesStory;
    }
    if lower == "word/comments.xml" {
        return OpcPartRole::CommentsStory;
    }
    if lower == "word/commentsextended.xml" {
        return OpcPartRole::CommentsExtended;
    }
    if lower == "word/commentsids.xml" {
        return OpcPartRole::CommentsIds;
    }
    if lower == "word/people.xml" {
        return OpcPartRole::PeopleDirectory;
    }
    if lower.starts_with("word/charts/chartex") {
        return OpcPartRole::ChartExSpace;
    }
    if lower.starts_with("word/charts/style") {
        return OpcPartRole::ChartStyle;
    }
    if lower.starts_with("word/charts/colors") {
        return OpcPartRole::ChartColorStyle;
    }
    if lower.starts_with("word/charts/chart") {
        return OpcPartRole::ChartSpace;
    }
    if lower.starts_with("word/diagrams/data") {
        return OpcPartRole::DiagramData;
    }
    if lower.starts_with("word/diagrams/layout") {
        return OpcPartRole::DiagramLayout;
    }
    if lower.starts_with("word/diagrams/quickstyle") {
        return OpcPartRole::DiagramQuickStyle;
    }
    if lower.starts_with("word/diagrams/colors") {
        return OpcPartRole::DiagramColors;
    }
    if lower.starts_with("word/diagrams/drawing") {
        return OpcPartRole::DiagramDrawing;
    }
    if lower.starts_with("customxml/itemprops") {
        return OpcPartRole::CustomXmlProps;
    }
    if lower.starts_with("customxml/item") {
        return OpcPartRole::CustomXmlData;
    }
    if lower == "docprops/core.xml" {
        return OpcPartRole::CoreProperties;
    }
    if lower == "docprops/app.xml" {
        return OpcPartRole::ExtendedProperties;
    }
    if lower == "docprops/custom.xml" {
        return OpcPartRole::CustomProperties;
    }
    if lower.starts_with("docprops/thumbnail.") {
        return OpcPartRole::ThumbnailImage;
    }
    if lower.starts_with("_xmlsignatures/") && lower.ends_with(".sigs") {
        return OpcPartRole::DigitalSignatureOrigin;
    }
    if lower.starts_with("_xmlsignatures/") && lower.ends_with(".xml") {
        return OpcPartRole::DigitalSignatureXml;
    }
    if lower.ends_with(".odttf") {
        return OpcPartRole::EmbeddedFontOdttf;
    }
    if lower.ends_with(".ttf") || lower.ends_with(".otf") {
        return OpcPartRole::EmbeddedFontTtf;
    }
    if lower.ends_with(".vml") {
        return OpcPartRole::VmlDrawing;
    }
    if lower.contains("vbaproject.bin") {
        return OpcPartRole::VbaProjectBinary;
    }
    if lower.ends_with(".xlsx") || lower.ends_with(".xls") {
        return OpcPartRole::EmbeddedSpreadsheet;
    }
    if lower.ends_with(".bin") && lower.contains("oleobject") {
        return OpcPartRole::EmbeddedOleObject;
    }
    if lower.ends_with(".emf")
        || lower.ends_with(".wmf")
        || lower.ends_with(".svg")
        || lower.ends_with(".cgm")
        || lower.ends_with(".pct")
    {
        return OpcPartRole::MediaVectorMetafile;
    }
    if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
        || lower.ends_with(".tif")
        || lower.ends_with(".tiff")
        || lower.ends_with(".webp")
    {
        return OpcPartRole::MediaRaster;
    }
    OpcPartRole::UnknownPart
}

pub fn build_package_inventory(pkg: &OpcPackage) -> OpcInventorySummary {
    let mut inbound_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut outbound_counts: BTreeMap<String, usize> = BTreeMap::new();

    for (rels_path, store) in &pkg.rels {
        let owner = crate::rel_uri_graph::owner_part_from_rels_path(rels_path);
        *outbound_counts.entry(owner.clone()).or_insert(0) += store.by_id.len();
        for rel in store.by_id.values() {
            if !rel.is_external {
                if let Ok(target) =
                    crate::rel_uri_graph::resolve_opc_relative_target(&owner, &rel.target)
                {
                    *inbound_counts.entry(target).or_insert(0) += 1;
                }
            }
        }
    }

    let mut rows = Vec::with_capacity(pkg.entries.len());
    let mut by_role_counts: BTreeMap<OpcPartRole, usize> = BTreeMap::new();
    let mut total_xml_bytes = 0usize;
    let mut total_media_bytes = 0usize;
    let mut total_embedded_bytes = 0usize;
    let mut has_strict_namespaces = false;

    for (name, payload) in &pkg.entries {
        let bytes = payload.bytes();
        let declared_mime = pkg
            .content_types
            .as_ref()
            .and_then(|ct| ct.mime_for_part(name))
            .map(str::to_string);
        let role = classify_mime_and_path(name, declared_mime.as_deref());
        *by_role_counts.entry(role).or_insert(0) += 1;

        if name.ends_with(".xml") || name.ends_with(".rels") {
            total_xml_bytes += bytes.len();
            if !has_strict_namespaces {
                if let Ok(txt) = std::str::from_utf8(bytes) {
                    if txt.contains("http://purl.oclc.org/ooxml/") {
                        has_strict_namespaces = true;
                    }
                }
            }
        } else if matches!(
            role,
            OpcPartRole::MediaRaster
                | OpcPartRole::MediaVectorMetafile
                | OpcPartRole::ThumbnailImage
        ) {
            total_media_bytes += bytes.len();
        } else if matches!(
            role,
            OpcPartRole::EmbeddedSpreadsheet
                | OpcPartRole::EmbeddedOleObject
                | OpcPartRole::EmbeddedFontOdttf
                | OpcPartRole::EmbeddedFontTtf
        ) {
            total_embedded_bytes += bytes.len();
        }

        rows.push(OpcPartInventoryRow {
            part_name: name.clone(),
            role,
            declared_mime,
            byte_len: bytes.len(),
            inbound_rel_count: inbound_counts.get(name).copied().unwrap_or(0),
            outbound_rel_count: outbound_counts.get(name).copied().unwrap_or(0),
        });
    }

    OpcInventorySummary {
        rows,
        by_role_counts,
        total_xml_bytes,
        total_media_bytes,
        total_embedded_bytes,
        has_strict_namespaces,
    }
}

pub fn default_mime_for_role(role: OpcPartRole) -> Option<&'static str> {
    let ct = match role {
        OpcPartRole::MainDocument => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
        }
        OpcPartRole::GlossaryDocument => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml"
        }
        OpcPartRole::Stylesheet => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"
        }
        OpcPartRole::StylesWithEffects => "application/vnd.ms-word.stylesWithEffects+xml",
        OpcPartRole::DocumentSettings => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"
        }
        OpcPartRole::WebSettings => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.webSettings+xml"
        }
        OpcPartRole::FontTable => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml"
        }
        OpcPartRole::NumberingDefinitions => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"
        }
        OpcPartRole::ThemePart => "application/vnd.openxmlformats-officedocument.theme+xml",
        OpcPartRole::HeaderStory => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"
        }
        OpcPartRole::FooterStory => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"
        }
        OpcPartRole::FootnotesStory => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"
        }
        OpcPartRole::EndnotesStory => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml"
        }
        OpcPartRole::CommentsStory => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"
        }
        OpcPartRole::ChartSpace => {
            "application/vnd.openxmlformats-officedocument.drawingml.chart+xml"
        }
        OpcPartRole::ChartExSpace => "application/vnd.ms-office.chartex+xml",
        OpcPartRole::CoreProperties => "application/vnd.openxmlformats-package.core-properties+xml",
        OpcPartRole::ExtendedProperties => {
            "application/vnd.openxmlformats-officedocument.extended-properties+xml"
        }
        OpcPartRole::CustomProperties => {
            "application/vnd.openxmlformats-officedocument.custom-properties+xml"
        }
        _ => return None,
    };
    Some(ct)
}

pub fn repair_missing_content_type_overrides(pkg: &mut OpcPackage) -> Result<usize, OpcError> {
    let inv = build_package_inventory(pkg);
    let mut added = 0usize;
    let ct = match &mut pkg.content_types {
        Some(m) => m,
        None => return Ok(0),
    };
    for row in inv.rows {
        if row.declared_mime.is_none() || row.declared_mime.as_deref() == Some("application/xml") {
            if let Some(expected_ct) = default_mime_for_role(row.role) {
                ct.register_override(&row.part_name, expected_ct);
                added += 1;
            }
        }
    }
    if added > 0 {
        let serialized = ct.serialize_xml();
        pkg.update_part("[Content_Types].xml", serialized)?;
    }
    Ok(added)
}
