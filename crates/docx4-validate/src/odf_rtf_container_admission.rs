use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_xml::XmlLimits;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignDocumentAdmission {
    pub detected_family: &'static str,
    pub structurally_admissible: bool,
    pub encrypted: bool,
    pub primary_mime_or_header: String,
    pub anomalies: Vec<String>,
}

pub fn validate_odf_archive_admission(bytes: &[u8]) -> ForeignDocumentAdmission {
    let mut anomalies = Vec::new();
    let raw_names = match OpcPackage::inspect_raw_zip_entry_names(bytes) {
        Ok(n) => n,
        Err(e) => {
            return ForeignDocumentAdmission {
                detected_family: "odf_zip",
                structurally_admissible: false,
                encrypted: false,
                primary_mime_or_header: String::new(),
                anomalies: vec![format!("not a valid ZIP archive: {}", e)],
            };
        }
    };

    if raw_names.first().map(|s| s.as_str()) != Some("mimetype") {
        anomalies.push("ODF 1.3 Part 2 §3.3 recommends 'mimetype' as first ZIP entry".to_string());
    }

    let pkg = match OpcPackage::open_lenient_with_warnings(
        bytes,
        &PackageLimits::word_reader_compatible(),
    )
    .map(|o| o.package)
    {
        Ok(p) => p,
        Err(e) => {
            return ForeignDocumentAdmission {
                detected_family: "odf_zip",
                structurally_admissible: false,
                encrypted: false,
                primary_mime_or_header: String::new(),
                anomalies: vec![format!("failed opening ODF ZIP: {}", e)],
            };
        }
    };

    let mime = pkg
        .part_bytes("mimetype")
        .map(|b| String::from_utf8_lossy(b).trim().to_string())
        .unwrap_or_default();

    let xml_lim = XmlLimits::default();
    let mut encrypted = false;

    match pkg.part_bytes("META-INF/manifest.xml") {
        Some(mbytes) => match docx4_xml::parse_xml_bytes(mbytes, &xml_lim) {
            Ok(mdoc) => {
                let mut stack = vec![&mdoc.root];
                while let Some(el) = stack.pop() {
                    if el.local_name() == "encryption-data" {
                        encrypted = true;
                    }
                    for c in el.child_elements() {
                        stack.push(c);
                    }
                }
            }
            Err(e) => anomalies.push(format!("malformed META-INF/manifest.xml: {:?}", e)),
        },
        None => anomalies.push("missing required META-INF/manifest.xml".to_string()),
    }

    let has_content = match pkg.part_bytes("content.xml") {
        Some(cbytes) => {
            if !encrypted {
                if let Err(e) = docx4_xml::parse_xml_bytes(cbytes, &xml_lim) {
                    anomalies.push(format!("malformed ODF content.xml: {:?}", e));
                    false
                } else {
                    true
                }
            } else {
                true
            }
        }
        None => {
            anomalies.push("missing required ODF content.xml".to_string());
            false
        }
    };

    ForeignDocumentAdmission {
        detected_family: "odf",
        structurally_admissible: has_content && pkg.entries.contains_key("META-INF/manifest.xml"),
        encrypted,
        primary_mime_or_header: mime,
        anomalies,
    }
}

pub fn validate_rtf_stream_admission(bytes: &[u8]) -> ForeignDocumentAdmission {
    let mut anomalies = Vec::new();
    if bytes.len() >= 16 && &bytes[8..12] == b"LZFu" {
        let comp_size = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        let ok = comp_size + 4 <= bytes.len() + 16;
        if !ok {
            anomalies.push("Outlook LZFu compressed RTF size exceeds stream length".to_string());
        }
        return ForeignDocumentAdmission {
            detected_family: "rtf_lzfu",
            structurally_admissible: ok,
            encrypted: false,
            primary_mime_or_header: "LZFu".to_string(),
            anomalies,
        };
    }

    let trimmed_start = skip_ascii_ws(bytes);
    if !trimmed_start.starts_with(b"{\\rtf") {
        return ForeignDocumentAdmission {
            detected_family: "rtf",
            structurally_admissible: false,
            encrypted: false,
            primary_mime_or_header: String::new(),
            anomalies: vec!["missing {\\rtf1 header signature".to_string()],
        };
    }

    let mut brace_depth = 0i32;
    let mut escaped = false;
    let mut max_depth = 0i32;
    for &b in trimmed_start {
        if escaped {
            escaped = false;
            continue;
        }
        match b {
            b'\\' => escaped = true,
            b'{' => {
                brace_depth += 1;
                if brace_depth > max_depth {
                    max_depth = brace_depth;
                }
            }
            b'}' => {
                brace_depth -= 1;
                if brace_depth < 0 {
                    anomalies.push("RTF group closing '}' precedes matching '{'".to_string());
                    break;
                }
            }
            _ => {}
        }
    }
    if brace_depth != 0 {
        anomalies.push(format!(
            "unbalanced RTF group braces (residual depth {})",
            brace_depth
        ));
    }

    let hdr_preview =
        String::from_utf8_lossy(&trimmed_start[..trimmed_start.len().min(32)]).to_string();
    ForeignDocumentAdmission {
        detected_family: "rtf",
        structurally_admissible: anomalies.is_empty() && max_depth >= 1,
        encrypted: false,
        primary_mime_or_header: hdr_preview,
        anomalies,
    }
}

fn skip_ascii_ws(bytes: &[u8]) -> &[u8] {
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    &bytes[i..]
}

pub fn push_foreign_admission_to_report(
    adm: &ForeignDocumentAdmission,
    rep: &mut ValidationReport,
) {
    if !adm.structurally_admissible {
        rep.push(
            "FOREIGN_CONTAINER_INADMISSIBLE",
            WordConformanceTier::OpenRefusedFatal,
            None,
            format!(
                "{} container failed structural admission: {}",
                adm.detected_family,
                adm.anomalies.join("; ")
            ),
        );
    } else {
        for anom in &adm.anomalies {
            rep.push(
                "FOREIGN_CONTAINER_WARNING",
                WordConformanceTier::Warning,
                None,
                anom.clone(),
            );
        }
    }
}
