use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::XmlLimits;
use std::collections::BTreeSet;

const CONTENT_TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentTypesManifestAudit {
    pub default_rules_count: usize,
    pub override_rules_count: usize,
    pub unmapped_archive_parts: Vec<String>,
    pub orphan_override_targets: Vec<String>,
    pub invalid_mime_grammars: Vec<String>,
}

pub fn validate_content_types_manifest_deep(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> ContentTypesManifestAudit {
    let mut audit = ContentTypesManifestAudit::default();
    let raw = match pkg.part_bytes("[Content_Types].xml") {
        Some(b) => b,
        None => return audit,
    };
    let doc = match docx4_xml::parse_xml_bytes(raw, xml_limits) {
        Ok(d) => d,
        Err(_) => return audit,
    };

    if doc.root.local_name() != "Types" {
        rep.push(
            "CT_WRONG_ROOT_TAG",
            WordConformanceTier::OpenRefusedFatal,
            Some("[Content_Types].xml".to_string()),
            format!(
                "expected <Types> root in [Content_Types].xml, got <{}>",
                doc.root.qname
            ),
        );
        return audit;
    }

    if let Some(ns) = doc.root.attr("xmlns") {
        if ns != CONTENT_TYPES_NS {
            rep.push(
                "CT_WRONG_NAMESPACE",
                WordConformanceTier::OpenRefusedFatal,
                Some("[Content_Types].xml".to_string()),
                format!("unexpected [Content_Types].xml xmlns='{}'", ns),
            );
        }
    }

    let mut seen_defaults = BTreeSet::new();
    let mut seen_overrides = BTreeSet::new();

    for c in doc.root.child_elements() {
        match c.local_name() {
            "Default" => {
                audit.default_rules_count += 1;
                let ext = c.attr("Extension").unwrap_or("");
                let mime = c.attr("ContentType").unwrap_or("");
                if ext.is_empty() || ext.contains('.') || ext.contains('/') {
                    rep.push(
                        "CT_INVALID_DEFAULT_EXTENSION",
                        WordConformanceTier::OpenRefusedFatal,
                        Some("[Content_Types].xml".to_string()),
                        format!("invalid Default Extension='{}'", ext),
                    );
                } else {
                    let low_ext = ext.to_ascii_lowercase();
                    if !seen_defaults.insert(low_ext) {
                        rep.push(
                            "CT_DUPLICATE_DEFAULT_EXTENSION",
                            WordConformanceTier::OpenRefusedFatal,
                            Some("[Content_Types].xml".to_string()),
                            format!("duplicate Default Extension='{}'", ext),
                        );
                    }
                }
                if !is_valid_rfc2045_media_type(mime) {
                    audit.invalid_mime_grammars.push(mime.to_string());
                    rep.push(
                        "CT_INVALID_MEDIA_TYPE_SYNTAX",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("[Content_Types].xml".to_string()),
                        format!("invalid RFC 2045 ContentType='{}'", mime),
                    );
                }
            }
            "Override" => {
                audit.override_rules_count += 1;
                let pname = c.attr("PartName").unwrap_or("");
                let mime = c.attr("ContentType").unwrap_or("");
                if !pname.starts_with('/') || pname.len() < 2 {
                    rep.push(
                        "CT_OVERRIDE_MISSING_LEADING_SLASH",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("[Content_Types].xml".to_string()),
                        format!("Override PartName='{}' must begin with '/'", pname),
                    );
                } else {
                    let low_p = pname.to_ascii_lowercase();
                    if !seen_overrides.insert(low_p) {
                        rep.push(
                            "CT_DUPLICATE_OVERRIDE_PARTNAME",
                            WordConformanceTier::OpenRefusedFatal,
                            Some("[Content_Types].xml".to_string()),
                            format!("duplicate Override PartName='{}'", pname),
                        );
                    }
                    let stripped = pname.trim_start_matches('/');
                    if !pkg.entries.contains_key(stripped) {
                        audit.orphan_override_targets.push(stripped.to_string());
                        if strict_mode {
                            rep.push(
                                "CT_ORPHAN_OVERRIDE_PART",
                                WordConformanceTier::Warning,
                                Some("[Content_Types].xml".to_string()),
                                format!("Override PartName='{}' does not exist in archive", pname),
                            );
                        }
                    }
                }
                if !is_valid_rfc2045_media_type(mime) {
                    audit.invalid_mime_grammars.push(mime.to_string());
                    rep.push(
                        "CT_INVALID_MEDIA_TYPE_SYNTAX",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("[Content_Types].xml".to_string()),
                        format!("invalid RFC 2045 ContentType='{}'", mime),
                    );
                }
            }
            other => {
                rep.push(
                    "CT_UNEXPECTED_ELEMENT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("[Content_Types].xml".to_string()),
                    format!("unexpected element <{}> in [Content_Types].xml", other),
                );
            }
        }
    }

    if let Some(ct_manifest) = &pkg.content_types {
        for part_name in pkg.entries.keys() {
            if part_name == "[Content_Types].xml" {
                continue;
            }
            if ct_manifest.mime_for_part(part_name).is_none() {
                audit.unmapped_archive_parts.push(part_name.clone());
                rep.push(
                    "CT_UNDECLARED_PART",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.clone()),
                    format!(
                        "part '{}' has neither Override nor Default ContentType mapping",
                        part_name
                    ),
                );
            }
        }
        verify_well_known_wml_mimes(pkg, ct_manifest, rep);
    }

    audit
}

pub fn is_valid_rfc2045_media_type(mime: &str) -> bool {
    let trimmed = mime.trim();
    if trimmed.is_empty() || trimmed.contains(';') {
        return false;
    }
    let (major, sub) = match trimmed.split_once('/') {
        Some((a, b)) => (a, b),
        None => return false,
    };
    is_rfc2045_token(major) && is_rfc2045_token(sub)
}

fn is_rfc2045_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#' | b'$' | b'&' | b'-' | b'^' | b'_' | b'.' | b'+'
                )
        })
}

fn verify_well_known_wml_mimes(
    pkg: &OpcPackage,
    ct: &docx4_opc::ContentTypesManifest,
    rep: &mut ValidationReport,
) {
    let expected_pairs: &[(&str, &str)] = &[
        ("word/styles.xml", "wordprocessingml.styles+xml"),
        ("word/numbering.xml", "wordprocessingml.numbering+xml"),
        ("word/settings.xml", "wordprocessingml.settings+xml"),
        ("word/webSettings.xml", "wordprocessingml.webSettings+xml"),
        ("word/fontTable.xml", "wordprocessingml.fontTable+xml"),
        ("word/footnotes.xml", "wordprocessingml.footnotes+xml"),
        ("word/endnotes.xml", "wordprocessingml.endnotes+xml"),
        ("word/comments.xml", "wordprocessingml.comments+xml"),
        ("docProps/core.xml", "package.core-properties+xml"),
        ("docProps/app.xml", "extended-properties+xml"),
    ];

    for &(part, substr) in expected_pairs {
        if pkg.entries.contains_key(part) {
            if let Some(m) = ct.mime_for_part(part) {
                if !m.contains(substr) {
                    rep.push(
                        "CT_STANDARD_PART_WRONG_MIME",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part.to_string()),
                        format!(
                            "part '{}' has ContentType '{}', expected *{}*",
                            part, m, substr
                        ),
                    );
                }
            }
        }
    }
}
