use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const VALID_FONT_FAMILIES: &[&str] = &["auto", "decorative", "modern", "roman", "script", "swiss"];

const VALID_FONT_PITCHES: &[&str] = &["default", "fixed", "variable"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontPanoseSigAudit {
    pub font_entries_checked: usize,
    pub panose_codes_checked: usize,
    pub usb_csb_signatures_checked: usize,
    pub charset_hex_bytes_checked: usize,
}

pub fn validate_font_panose_and_signatures(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> FontPanoseSigAudit {
    let mut audit = FontPanoseSigAudit::default();

    for part in ["word/fontTable.xml", "word/glossary/fontTable.xml"] {
        let bytes = match pkg.part_bytes(part) {
            Some(b) => b,
            None => continue,
        };
        let doc = match docx4_xml::parse_xml_bytes(bytes, xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        for f in doc
            .root
            .child_elements()
            .filter(|c| c.local_name() == "font")
        {
            audit.font_entries_checked += 1;
            inspect_font_metadata_entry(f, part, &mut audit, rep);
        }
    }

    audit
}

fn inspect_font_metadata_entry(
    font_el: &XmlElement,
    part_name: &str,
    audit: &mut FontPanoseSigAudit,
    rep: &mut ValidationReport,
) {
    for c in font_el.child_elements() {
        match c.local_name() {
            "panose1" => {
                audit.panose_codes_checked += 1;
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if v.len() != 20 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                        rep.push(
                            "FONT_INVALID_PANOSE_HEX20",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "w:panose1 val='{}' must be 20 hexadecimal digits (10 bytes)",
                                v
                            ),
                        );
                    }
                }
            }
            "charset" => {
                audit.charset_hex_bytes_checked += 1;
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if v.len() != 2 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                        rep.push(
                            "FONT_INVALID_CHARSET_HEX2",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("w:charset val='{}' must be 2 hexadecimal digits", v),
                        );
                    }
                }
            }
            "family" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if VALID_FONT_FAMILIES.binary_search(&v).is_err() {
                        rep.push(
                            "FONT_INVALID_FAMILY_ENUM",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:family val='{}'", v),
                        );
                    }
                }
            }
            "pitch" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if VALID_FONT_PITCHES.binary_search(&v).is_err() {
                        rep.push(
                            "FONT_INVALID_PITCH_ENUM",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:pitch val='{}'", v),
                        );
                    }
                }
            }
            "sig" => {
                audit.usb_csb_signatures_checked += 1;
                for req in ["usb0", "usb1", "usb2", "usb3", "csb0", "csb1"] {
                    let q = format!("w:{}", req);
                    match c.attr(&q).or_else(|| c.attr_by_local(req)) {
                        Some(v) if v.len() == 8 && v.bytes().all(|b| b.is_ascii_hexdigit()) => {}
                        _ => {
                            rep.push(
                                "FONT_INVALID_SIG_HEX8",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("w:sig missing or invalid 8-hex-digit {}", req),
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
