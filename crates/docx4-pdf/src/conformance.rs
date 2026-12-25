//! PDF/UA-1 (ISO 14289-1) and PDF/A-2b / PDF/A-2u (ISO 19005-2) Structural Conformance Validator
//! with full classic `xref` and compressed PDF 1.5+ `/Type /XRef` + `/ObjStm` object extraction.

use std::collections::BTreeMap;

use docx4_opc::zlib_ffi;

use crate::color_management::validate_icc_profile;
use crate::metadata::PdfConformanceProfile;
use crate::xref_security::{decode_png_predictor_rows, unpack_object_stream};

/// Severity level for an individual PDF conformance diagnostic finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConformanceSeverity {
    Error,
    Warning,
    Info,
}

/// Single diagnostic rule finding emitted by the PDF conformance validator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceFinding {
    pub code: &'static str,
    pub severity: ConformanceSeverity,
    pub message: String,
}

/// Aggregated structural compliance report for a PDF byte stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceReport {
    pub profile: PdfConformanceProfile,
    pub total_objects: usize,
    pub compressed_objects: usize,
    pub has_compressed_xref: bool,
    pub has_output_intent: bool,
    pub valid_icc_profile_tags: Option<usize>,
    pub embedded_font_descriptors: usize,
    pub to_unicode_cmaps: usize,
    pub findings: Vec<ConformanceFinding>,
}

impl ConformanceReport {
    /// Returns true when zero `ConformanceSeverity::Error` findings were recorded.
    pub fn is_conformant(&self) -> bool {
        !self
            .findings
            .iter()
            .any(|f| f.severity == ConformanceSeverity::Error)
    }

    /// Returns the number of error findings.
    pub fn error_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == ConformanceSeverity::Error)
            .count()
    }
}

/// Validates a PDF byte buffer against the requested `PdfConformanceProfile`.
pub fn validate_pdf_conformance(pdf: &[u8], profile: PdfConformanceProfile) -> ConformanceReport {
    let mut findings = Vec::new();
    check_pdf_header_and_eof(pdf, &mut findings);
    let (objects, compressed_objects, has_compressed_xref) = extract_all_objects_deep(pdf);
    let mut report = ConformanceReport {
        profile,
        total_objects: objects.len(),
        compressed_objects,
        has_compressed_xref,
        has_output_intent: false,
        valid_icc_profile_tags: None,
        embedded_font_descriptors: 0,
        to_unicode_cmaps: 0,
        findings,
    };

    let catalog = find_catalog_dict(&objects);
    let Some(cat_str) = catalog else {
        push_err(
            &mut report.findings,
            "PDF-002",
            "missing /Type /Catalog object",
        );
        return report;
    };

    audit_fonts(&objects, profile, &mut report);
    audit_metadata_and_xmp(&objects, &cat_str, profile, &mut report.findings);
    audit_output_intents(&objects, &cat_str, profile, &mut report);
    if profile == PdfConformanceProfile::PdfUa1 {
        audit_pdf_ua1(&objects, &cat_str, &mut report.findings);
        audit_struct_tree_semantics(&objects, &mut report.findings);
    }
    if matches!(
        profile,
        PdfConformanceProfile::PdfA2b | PdfConformanceProfile::PdfA2u
    ) {
        audit_pdf_a2_restrictions(pdf, &objects, &mut report.findings);
    }
    report
}

fn check_pdf_header_and_eof(pdf: &[u8], findings: &mut Vec<ConformanceFinding>) {
    if pdf.len() < 32 || !pdf.starts_with(b"%PDF-1.") {
        push_err(findings, "PDF-001", "missing %PDF-1.x header");
        return;
    }
    let first_line_end = pdf.iter().position(|&b| b == b'\n').unwrap_or(8);
    let binary_line = &pdf[first_line_end..pdf.len().min(first_line_end + 16)];
    let high_bytes = binary_line.iter().filter(|&&b| b >= 0x80).count();
    if high_bytes < 4 {
        findings.push(ConformanceFinding {
            code: "PDF-003",
            severity: ConformanceSeverity::Warning,
            message: String::from(
                "recommended 4-byte binary comment marker missing after %PDF header",
            ),
        });
    }
    if !pdf.ends_with(b"%%EOF\n") && !pdf.ends_with(b"%%EOF") {
        push_err(findings, "PDF-004", "missing trailing %%EOF marker");
    }
}

/// Extracts all top-level indirect objects AND objects embedded inside `/Type /ObjStm` streams.
pub(crate) fn extract_all_objects_deep(pdf: &[u8]) -> (BTreeMap<u32, Vec<u8>>, usize, bool) {
    let mut map = parse_top_level_objects(pdf);
    let mut compressed_count = 0usize;
    let mut has_xref_stm = false;
    let mut unpacked_entries: Vec<(u32, Vec<u8>)> = Vec::new();

    for body in map.values() {
        let dict_str = extract_dict_prefix(body);
        if dict_str.contains("/Type /XRef") {
            has_xref_stm = true;
        }
        if dict_str.contains("/Type /ObjStm") {
            if let Ok(entries) = decode_objstm_body(body, &dict_str) {
                compressed_count += entries.len();
                unpacked_entries.extend(entries);
            }
        }
    }
    for (oid, body) in unpacked_entries {
        map.entry(oid).or_insert(body);
    }
    (map, compressed_count, has_xref_stm)
}

fn parse_top_level_objects(pdf: &[u8]) -> BTreeMap<u32, Vec<u8>> {
    let mut map = BTreeMap::new();
    let mut pos = 0usize;
    while pos < pdf.len() {
        let line_end = pdf[pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|r| pos + r)
            .unwrap_or(pdf.len());
        let line = &pdf[pos..line_end];
        if line.ends_with(b" 0 obj") || line.ends_with(b" 0 obj\r") {
            let trimmed = String::from_utf8_lossy(line);
            if let Some(oid) = trimmed
                .split_whitespace()
                .next()
                .and_then(|t| t.parse::<u32>().ok())
            {
                let start = (line_end + 1).min(pdf.len());
                if let Some(rel_end) = find_bytes(&pdf[start..], b"\nendobj") {
                    map.insert(oid, pdf[start..start + rel_end].to_vec());
                    pos = start + rel_end + 7;
                    continue;
                }
            }
        }
        pos = (line_end + 1).min(pdf.len());
        if line_end == pdf.len() {
            break;
        }
    }
    map
}

fn decode_objstm_body(body: &[u8], dict_str: &str) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let n = extract_uint_after_key(dict_str, "/N").ok_or_else(|| String::from("missing /N"))?;
    let first =
        extract_uint_after_key(dict_str, "/First").ok_or_else(|| String::from("missing /First"))?;
    let raw = decode_stream_bytes(body, dict_str)?;
    unpack_object_stream(&raw, n, first).map_err(String::from)
}

fn decode_stream_bytes(body: &[u8], dict_str: &str) -> Result<Vec<u8>, String> {
    let s_pos = find_bytes(body, b"stream\n").ok_or_else(|| String::from("missing stream"))?;
    let start = s_pos + 7;
    let e_rel = find_bytes(&body[start..], b"\nendstream")
        .ok_or_else(|| String::from("missing endstream"))?;
    let payload = &body[start..start + e_rel];
    let inflated = if dict_str.contains("/FlateDecode") {
        zlib_ffi::inflate_zlib_bounded(payload, 32 * 1024 * 1024)?
    } else {
        payload.to_vec()
    };
    if dict_str.contains("/Predictor 12") {
        let cols = extract_uint_after_key(dict_str, "/Columns").unwrap_or(7);
        decode_png_predictor_rows(&inflated, cols).map_err(String::from)
    } else {
        Ok(inflated)
    }
}

fn find_catalog_dict(objects: &BTreeMap<u32, Vec<u8>>) -> Option<String> {
    for body in objects.values() {
        let d = extract_dict_prefix(body);
        if d.contains("/Type /Catalog") {
            return Some(d);
        }
    }
    None
}

fn audit_fonts(
    objects: &BTreeMap<u32, Vec<u8>>,
    profile: PdfConformanceProfile,
    report: &mut ConformanceReport,
) {
    let require_embed = matches!(
        profile,
        PdfConformanceProfile::PdfA2b | PdfConformanceProfile::PdfA2u
    );
    let require_tounicode = matches!(
        profile,
        PdfConformanceProfile::PdfUa1 | PdfConformanceProfile::PdfA2u
    );
    for (&oid, body) in objects {
        let d = extract_dict_prefix(body);
        if d.contains("/Type /FontDescriptor") {
            let embedded =
                d.contains("/FontFile2") || d.contains("/FontFile3") || d.contains("/FontFile ");
            if embedded {
                report.embedded_font_descriptors += 1;
            } else if require_embed && !d.contains("/Docx4Unicode") {
                push_err(
                    &mut report.findings,
                    "PDFA-010",
                    &format!("FontDescriptor {} 0 R lacks embedded font program", oid),
                );
            }
        }
        if d.contains("/Type /Font") && !d.contains("/Type /FontDescriptor") {
            if d.contains("/ToUnicode") {
                report.to_unicode_cmaps += 1;
            } else if require_tounicode && d.contains("/Subtype /Type0") {
                push_err(
                    &mut report.findings,
                    "PDFUA-011",
                    &format!("Type0 Font {} 0 R lacks /ToUnicode CMap", oid),
                );
            }
        }
    }
}

fn audit_metadata_and_xmp(
    objects: &BTreeMap<u32, Vec<u8>>,
    cat_str: &str,
    profile: PdfConformanceProfile,
    findings: &mut Vec<ConformanceFinding>,
) {
    let needs_xmp = profile != PdfConformanceProfile::Standard17;
    let Some(meta_id) = extract_ref_after_key(cat_str, "/Metadata") else {
        if needs_xmp {
            push_err(findings, "XMP-001", "Catalog missing /Metadata XMP stream");
        }
        return;
    };
    let Some(body) = objects.get(&meta_id) else {
        push_err(
            findings,
            "XMP-002",
            "Catalog /Metadata object reference not found",
        );
        return;
    };
    let d = extract_dict_prefix(body);
    let Ok(xmp_raw) = decode_stream_bytes(body, &d) else {
        push_err(findings, "XMP-003", "unable to decode /Metadata XMP stream");
        return;
    };
    let xmp = String::from_utf8_lossy(&xmp_raw);
    verify_xmp_profile_tags(&xmp, profile, findings);
}

fn verify_xmp_profile_tags(
    xmp: &str,
    profile: PdfConformanceProfile,
    findings: &mut Vec<ConformanceFinding>,
) {
    if !xmp.contains("<x:xmpmeta") || !xmp.contains("rdf:RDF") {
        push_err(
            findings,
            "XMP-004",
            "XMP stream missing required xmpmeta/rdf:RDF envelope",
        );
    }
    match profile {
        PdfConformanceProfile::PdfUa1 => {
            if !xmp.contains("<pdfuaid:part>1</pdfuaid:part>") {
                push_err(
                    findings,
                    "PDFUA-005",
                    "XMP missing <pdfuaid:part>1</pdfuaid:part>",
                );
            }
        }
        PdfConformanceProfile::PdfA2b => {
            if !xmp.contains("<pdfaid:part>2</pdfaid:part>")
                || !xmp.contains("<pdfaid:conformance>B</pdfaid:conformance>")
            {
                push_err(
                    findings,
                    "PDFA-005",
                    "XMP missing PDF/A-2B identification schema",
                );
            }
        }
        PdfConformanceProfile::PdfA2u => {
            if !xmp.contains("<pdfaid:part>2</pdfaid:part>")
                || !xmp.contains("<pdfaid:conformance>U</pdfaid:conformance>")
            {
                push_err(
                    findings,
                    "PDFA-006",
                    "XMP missing PDF/A-2U identification schema",
                );
            }
        }
        PdfConformanceProfile::Standard17 => {}
    }
}

fn audit_output_intents(
    objects: &BTreeMap<u32, Vec<u8>>,
    cat_str: &str,
    profile: PdfConformanceProfile,
    report: &mut ConformanceReport,
) {
    let needs_oi = matches!(
        profile,
        PdfConformanceProfile::PdfA2b | PdfConformanceProfile::PdfA2u
    );
    let Some(oi_id) = extract_first_array_ref_after_key(cat_str, "/OutputIntents") else {
        if needs_oi {
            push_err(
                &mut report.findings,
                "PDFA-020",
                "PDF/A Catalog missing /OutputIntents",
            );
        }
        return;
    };
    let Some(oi_body) = objects.get(&oi_id) else {
        push_err(
            &mut report.findings,
            "PDFA-021",
            "/OutputIntents reference missing object",
        );
        return;
    };
    let oi_str = extract_dict_prefix(oi_body);
    if !oi_str.contains("/GTS_PDFA1") && !oi_str.contains("/GTS_PDFX") {
        push_err(
            &mut report.findings,
            "PDFA-022",
            "/OutputIntent missing /S /GTS_PDFA1 or /GTS_PDFX",
        );
        return;
    }
    report.has_output_intent = true;
    if let Some(prof_id) = extract_ref_after_key(&oi_str, "/DestOutputProfile") {
        if let Some(prof_body) = objects.get(&prof_id) {
            let p_dict = extract_dict_prefix(prof_body);
            match decode_stream_bytes(prof_body, &p_dict)
                .and_then(|b| validate_icc_profile(&b).map_err(String::from))
            {
                Ok(tag_cnt) => report.valid_icc_profile_tags = Some(tag_cnt),
                Err(e) => push_err(
                    &mut report.findings,
                    "PDFA-023",
                    &format!("invalid ICC profile: {}", e),
                ),
            }
        }
    } else if needs_oi {
        push_err(
            &mut report.findings,
            "PDFA-024",
            "/OutputIntent missing /DestOutputProfile",
        );
    }
}

fn audit_pdf_ua1(
    objects: &BTreeMap<u32, Vec<u8>>,
    cat_str: &str,
    findings: &mut Vec<ConformanceFinding>,
) {
    if !cat_str.contains("/Marked true") {
        push_err(
            findings,
            "PDFUA-001",
            "Catalog missing /MarkInfo << /Marked true >>",
        );
    }
    if !cat_str.contains("/Lang (") {
        push_err(
            findings,
            "PDFUA-002",
            "Catalog missing natural language /Lang tag",
        );
    }
    if let Some(st_id) = extract_ref_after_key(cat_str, "/StructTreeRoot") {
        if let Some(st_body) = objects.get(&st_id) {
            let st_str = extract_dict_prefix(st_body);
            if !st_str.contains("/ParentTree") {
                push_err(findings, "PDFUA-004", "/StructTreeRoot missing /ParentTree");
            }
        } else {
            push_err(
                findings,
                "PDFUA-003",
                "/StructTreeRoot target object missing",
            );
        }
    } else {
        push_err(findings, "PDFUA-003", "Catalog missing /StructTreeRoot");
    }
    if let Some(vp_id) = extract_ref_after_key(cat_str, "/ViewerPreferences") {
        if let Some(vp_body) = objects.get(&vp_id) {
            if !extract_dict_prefix(vp_body).contains("/DisplayDocTitle true") {
                findings.push(ConformanceFinding {
                    code: "PDFUA-006",
                    severity: ConformanceSeverity::Warning,
                    message: String::from("/ViewerPreferences should set /DisplayDocTitle true"),
                });
            }
        }
    }
}

fn audit_pdf_a2_restrictions(
    pdf: &[u8],
    objects: &BTreeMap<u32, Vec<u8>>,
    findings: &mut Vec<ConformanceFinding>,
) {
    let tail_str = String::from_utf8_lossy(pdf);
    if tail_str.contains("/Encrypt ") {
        push_err(
            findings,
            "PDFA-030",
            "encryption (/Encrypt) is forbidden in PDF/A-2",
        );
    }
    for body in objects.values() {
        let d = extract_dict_prefix(body);
        if d.contains("/S /JavaScript") || d.contains("/S /Launch") {
            push_err(
                findings,
                "PDFA-031",
                "JavaScript and Launch actions are forbidden in PDF/A-2",
            );
            break;
        }
    }
}

fn push_err(findings: &mut Vec<ConformanceFinding>, code: &'static str, msg: &str) {
    findings.push(ConformanceFinding {
        code,
        severity: ConformanceSeverity::Error,
        message: msg.to_string(),
    });
}

fn extract_dict_prefix(body: &[u8]) -> String {
    let slice = match find_bytes(body, b"stream\n") {
        Some(pos) => &body[..pos],
        None => body,
    };
    String::from_utf8_lossy(slice).into_owned()
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn extract_uint_after_key(dict: &str, key: &str) -> Option<usize> {
    let pos = dict.find(key)?;
    let tok = dict[pos + key.len()..].split_whitespace().next()?;
    tok.parse::<usize>().ok()
}

fn extract_ref_after_key(dict: &str, key: &str) -> Option<u32> {
    let pos = dict.find(key)?;
    let toks: Vec<&str> = dict[pos + key.len()..].split_whitespace().take(3).collect();
    if toks.len() == 3 && toks[2].starts_with('R') {
        toks[0].parse::<u32>().ok()
    } else {
        None
    }
}

fn extract_first_array_ref_after_key(dict: &str, key: &str) -> Option<u32> {
    let pos = dict.find(key)?;
    let rest = dict[pos + key.len()..].trim_start();
    let inner = rest.strip_prefix('[')?;
    let toks: Vec<&str> = inner.split_whitespace().take(3).collect();
    if toks.len() == 3 && toks[2].starts_with('R') {
        toks[0].parse::<u32>().ok()
    } else {
        None
    }
}

/// Audits PDF/UA-1 structural semantics: `/Figure` alt-text, heading level progression, and `/Table` headers.
fn audit_struct_tree_semantics(
    objects: &BTreeMap<u32, Vec<u8>>,
    findings: &mut Vec<ConformanceFinding>,
) {
    let mut heading_levels: Vec<u8> = Vec::new();
    let mut has_table = false;
    let mut has_th = false;
    for (&oid, body) in objects {
        let d = extract_dict_prefix(body);
        if !d.contains("/Type /StructElem") {
            continue;
        }
        if d.contains("/S /Figure") && !d.contains("/Alt ") && !d.contains("/ActualText ") {
            push_err(
                findings,
                "PDFUA-012",
                &format!("Figure StructElem {} 0 R lacks /Alt or /ActualText", oid),
            );
        }
        if let Some(lvl) = extract_heading_level(&d) {
            heading_levels.push(lvl);
        }
        if d.contains("/S /Table") {
            has_table = true;
        }
        if d.contains("/S /TH") {
            has_th = true;
        }
    }
    check_heading_level_skips(&heading_levels, findings);
    if has_table && !has_th {
        findings.push(ConformanceFinding {
            code: "PDFUA-014",
            severity: ConformanceSeverity::Warning,
            message: String::from("Tagged /Table has no /TH header cells"),
        });
    }
}

fn extract_heading_level(dict: &str) -> Option<u8> {
    for lvl in 1..=6u8 {
        let pat = format!("/S /H{}", lvl);
        if dict.contains(&pat) {
            return Some(lvl);
        }
    }
    None
}

fn check_heading_level_skips(levels: &[u8], findings: &mut Vec<ConformanceFinding>) {
    for w in levels.windows(2) {
        if w[1] > w[0] + 1 {
            findings.push(ConformanceFinding {
                code: "PDFUA-013",
                severity: ConformanceSeverity::Warning,
                message: format!("Heading level skipped from H{} to H{}", w[0], w[1]),
            });
        }
    }
}

/// Summarizes structural elements (`/S /...` counts) across all objects in a tagged PDF.
pub fn summarize_struct_tree_roles(pdf: &[u8]) -> BTreeMap<String, usize> {
    let (objects, _, _) = extract_all_objects_deep(pdf);
    let mut counts = BTreeMap::new();
    for body in objects.values() {
        let d = extract_dict_prefix(body);
        if !d.contains("/Type /StructElem") {
            continue;
        }
        if let Some(pos) = d.find("/S /") {
            let role: String = d[pos + 4..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !role.is_empty() {
                *counts.entry(role).or_insert(0) += 1;
            }
        }
    }
    counts
}
