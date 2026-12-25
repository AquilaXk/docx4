use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const CFB_MAGIC_8: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MacroVbaSignatureAudit {
    pub main_is_macro_enabled_mime: bool,
    pub has_vba_project_bin: bool,
    pub vba_cfb_header_valid: bool,
    pub has_vba_data_xml: bool,
    pub digital_signature_origin_found: bool,
    pub signature_xml_parts_checked: usize,
    pub signed_part_references_verified: usize,
}

pub fn validate_macros_vba_and_signatures(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> MacroVbaSignatureAudit {
    let mut audit = MacroVbaSignatureAudit::default();

    let main_mime = pkg
        .content_types
        .as_ref()
        .and_then(|ct| ct.mime_for_part("word/document.xml"))
        .unwrap_or("");

    audit.main_is_macro_enabled_mime = main_mime.contains("macroEnabled");

    for (part_name, payload) in &pkg.entries {
        if part_name.ends_with("vbaProject.bin") {
            audit.has_vba_project_bin = true;
            verify_vba_project_cfb_container(
                part_name,
                payload.bytes(),
                audit.main_is_macro_enabled_mime,
                &mut audit,
                rep,
            );
            verify_vba_data_relationship(pkg, part_name, xml_limits, &mut audit, rep);
        } else if part_name == "_xmlsignatures/origin.sigs" {
            audit.digital_signature_origin_found = true;
            verify_signature_origin_rels(pkg, rep);
        } else if part_name.starts_with("_xmlsignatures/") && part_name.ends_with(".xml") {
            audit.signature_xml_parts_checked += 1;
            verify_xml_dsig_part(pkg, part_name, payload.bytes(), xml_limits, &mut audit, rep);
        }
    }

    if audit.has_vba_project_bin && !audit.main_is_macro_enabled_mime {
        rep.push(
            "VBA_IN_MACRO_FREE_CONTENT_TYPE",
            WordConformanceTier::OpenRefusedFatal,
            Some("word/vbaProject.bin".to_string()),
            "macro-free .docx/.dotx ContentType forbids embedding word/vbaProject.bin",
        );
    }

    audit
}

fn verify_vba_project_cfb_container(
    part_name: &str,
    bytes: &[u8],
    _macro_mime: bool,
    audit: &mut MacroVbaSignatureAudit,
    rep: &mut ValidationReport,
) {
    if bytes.len() < 512 || bytes[0..8] != CFB_MAGIC_8 {
        rep.push(
            "VBA_INVALID_CFB_HEADER",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "vbaProject.bin is not a valid [MS-CFB] compound file binary",
        );
        return;
    }

    let major_ver = u16::from_le_bytes([bytes[26], bytes[27]]);
    let byte_order = u16::from_le_bytes([bytes[28], bytes[29]]);
    let sector_shift = u16::from_le_bytes([bytes[30], bytes[31]]);
    if !matches!(major_ver, 3 | 4) || byte_order != 0xFFFE || !matches!(sector_shift, 9 | 12) {
        rep.push(
            "VBA_CFB_GEOMETRY_INVALID",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "vbaProject.bin CFB header version={} sectorShift={} invalid",
                major_ver, sector_shift
            ),
        );
        return;
    }

    let sector_size = 1usize << (sector_shift as usize);
    if !bytes.len().is_multiple_of(sector_size) && major_ver == 3 {
        let _ = sector_size;
    }
    audit.vba_cfb_header_valid = true;
}

fn verify_vba_data_relationship(
    pkg: &OpcPackage,
    vba_part: &str,
    xml_limits: &XmlLimits,
    audit: &mut MacroVbaSignatureAudit,
    rep: &mut ValidationReport,
) {
    let rels_path = rels_path_for_part(vba_part);
    let base_dir = base_dir_for_part(vba_part);
    if let Some(rs) = pkg.rels.get(&rels_path) {
        for r in rs.by_id.values() {
            if r.rel_type.ends_with("/wordVbaData") {
                if let Some(tp) = rs.resolve_target_for_id(&base_dir, &r.id.0) {
                    match pkg.part_bytes(&tp) {
                        Some(b) => {
                            audit.has_vba_data_xml = true;
                            if let Err(e) = docx4_xml::parse_xml_bytes(b, xml_limits) {
                                rep.push(
                                    "VBA_DATA_XML_MALFORMED",
                                    WordConformanceTier::EditRefusedCorrupt,
                                    Some(tp),
                                    format!("malformed vbaData.xml: {:?}", e),
                                );
                            }
                        }
                        None => {
                            rep.push(
                                "VBA_DANGLING_VBADATA_REL",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(rels_path.clone()),
                                format!("wordVbaData relationship targets missing part '{}'", tp),
                            );
                        }
                    }
                }
            }
        }
    }
}

fn verify_signature_origin_rels(pkg: &OpcPackage, rep: &mut ValidationReport) {
    let origin_rels = "_xmlsignatures/_rels/origin.sigs.rels";
    match pkg.rels.get(origin_rels) {
        Some(rs) => {
            for r in rs.by_id.values() {
                if !r.is_external {
                    if let Some(tp) = rs.resolve_target_for_id("_xmlsignatures/", &r.id.0) {
                        if !pkg.entries.contains_key(&tp) {
                            rep.push(
                                "DSIG_DANGLING_SIGNATURE_PART",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(origin_rels.to_string()),
                                format!("origin.sigs references missing signature XML '{}'", tp),
                            );
                        }
                    }
                }
            }
        }
        None => {
            rep.push(
                "DSIG_ORIGIN_MISSING_RELS",
                WordConformanceTier::Warning,
                Some("_xmlsignatures/origin.sigs".to_string()),
                "origin.sigs present without _xmlsignatures/_rels/origin.sigs.rels",
            );
        }
    }
}

fn verify_xml_dsig_part(
    pkg: &OpcPackage,
    part_name: &str,
    bytes: &[u8],
    xml_limits: &XmlLimits,
    audit: &mut MacroVbaSignatureAudit,
    rep: &mut ValidationReport,
) {
    let doc = match docx4_xml::parse_xml_bytes(bytes, xml_limits) {
        Ok(d) => d,
        Err(e) => {
            rep.push(
                "DSIG_XML_MALFORMED",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("malformed XML-DSig signature part: {:?}", e),
            );
            return;
        }
    };

    if doc.root.local_name() != "Signature" {
        rep.push(
            "DSIG_WRONG_ROOT",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("expected <Signature> root, found <{}>", doc.root.qname),
        );
        return;
    }

    let has_signed_info = doc
        .root
        .child_elements()
        .any(|c| c.local_name() == "SignedInfo");
    let has_sig_value = doc
        .root
        .child_elements()
        .any(|c| c.local_name() == "SignatureValue");
    if !has_signed_info || !has_sig_value {
        rep.push(
            "DSIG_INCOMPLETE_ENVELOPE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<Signature> requires both <SignedInfo> and <SignatureValue>",
        );
    }

    inspect_dsig_references(&doc.root, pkg, part_name, audit, rep);
}

fn inspect_dsig_references(
    root: &XmlElement,
    pkg: &OpcPackage,
    part_name: &str,
    audit: &mut MacroVbaSignatureAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "Reference" {
            if let Some(uri) = el.attr("URI") {
                if uri.starts_with('/') {
                    audit.signed_part_references_verified += 1;
                    let target = uri.split('?').next().unwrap_or(uri).trim_start_matches('/');
                    if !target.is_empty() && !pkg.entries.contains_key(target) {
                        rep.push(
                            "DSIG_SIGNED_PART_MISSING",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!(
                                "XML-DSig <Reference URI='{}'> targets missing package part '{}'",
                                uri, target
                            ),
                        );
                    }
                }
            }
            let has_digest_val = el
                .child_elements()
                .any(|c| c.local_name() == "DigestValue" && !c.text_concat().trim().is_empty());
            if !has_digest_val {
                rep.push(
                    "DSIG_REFERENCE_EMPTY_DIGEST",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    "<Reference> has empty or missing <DigestValue>",
                );
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}
