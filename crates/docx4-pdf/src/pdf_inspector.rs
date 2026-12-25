// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust PDF 1.7 structural parser and self-verification oracle (`docx4-pdf`).
//! Parses `%PDF-1.7` headers, `xref` tables, `trailer` dictionaries, indirect objects,
//! `/FlateDecode` streams, content-stream operators, `/ToUnicode` CMaps, and `/Outlines` graphs.

use std::collections::BTreeMap;

use docx4_opc::zlib_ffi;

use crate::cmap::parse_tounicode_cmap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPdfSummary {
    pub version_header: String,
    pub object_count: usize,
    pub xref_entry_count: usize,
    pub page_object_ids: Vec<u32>,
    pub font_base_names: Vec<String>,
    pub subset_font_tags: Vec<String>,
    pub has_struct_tree_root: bool,
    pub has_outlines: bool,
    pub has_acroform: bool,
    pub has_xmp_metadata: bool,
    pub has_viewer_prefs: bool,
    pub link_annot_count: usize,
    pub widget_annot_count: usize,
    pub image_xobject_count: usize,
    pub extracted_unicode_text: String,
}

pub(crate) fn inspect_pdf_bytes(pdf: &[u8]) -> Result<ParsedPdfSummary, crate::PdfError> {
    inspect_pdf_bytes_inner(pdf).map_err(crate::PdfError::from)
}

fn inspect_pdf_bytes_inner(pdf: &[u8]) -> Result<ParsedPdfSummary, String> {
    if pdf.len() < 32 || !pdf.starts_with(b"%PDF-") {
        return Err(String::from("missing %PDF- magic header"));
    }
    if !pdf.ends_with(b"%%EOF\n") && !pdf.ends_with(b"%%EOF") {
        return Err(String::from("missing trailing %%EOF marker"));
    }
    let first_nl = pdf.iter().position(|&b| b == b'\n').unwrap_or(8);
    let version_header = String::from_utf8_lossy(&pdf[..first_nl]).trim().to_string();

    let (objects, _compressed_cnt, has_xref_stm) =
        crate::conformance::extract_all_objects_deep(pdf);
    let xref_entry_count = if has_xref_stm {
        objects.len() + 1
    } else {
        count_classic_xref_entries(pdf)
    };

    let mut page_object_ids = Vec::new();
    let mut font_base_names = Vec::new();
    let mut subset_font_tags = Vec::new();
    let mut has_struct_tree_root = false;
    let mut has_outlines = false;
    let mut has_acroform = false;
    let mut has_xmp_metadata = false;
    let mut has_viewer_prefs = false;
    let mut link_annot_count = 0usize;
    let mut widget_annot_count = 0usize;
    let mut image_xobject_count = 0usize;

    let mut cmaps_by_obj: BTreeMap<u32, BTreeMap<u16, String>> = BTreeMap::new();
    let mut font_to_cmap_obj: BTreeMap<u32, u32> = BTreeMap::new();
    let mut page_contents: Vec<(u32, Vec<u32>, BTreeMap<String, u32>)> = Vec::new();

    for (&oid, raw_body) in &objects {
        let dict_part = match find_subslice(raw_body, b"stream\n") {
            Some(pos) => &raw_body[..pos],
            None => raw_body.as_slice(),
        };
        let lossy = String::from_utf8_lossy(dict_part);

        if lossy.contains("/Type /Catalog") {
            if lossy.contains("/StructTreeRoot") {
                has_struct_tree_root = true;
            }
            if lossy.contains("/Outlines") {
                has_outlines = true;
            }
            if lossy.contains("/AcroForm") {
                has_acroform = true;
            }
            if lossy.contains("/Metadata") {
                has_xmp_metadata = true;
            }
            if lossy.contains("/ViewerPreferences") {
                has_viewer_prefs = true;
            }
        }
        if lossy.contains("/Type /Page") && !lossy.contains("/Type /Pages") {
            page_object_ids.push(oid);
            let cids = extract_ref_ids_after_key(&lossy, "/Contents");
            let font_map = extract_page_font_resource_map(&lossy);
            page_contents.push((oid, cids, font_map));
        }
        if lossy.contains("/Subtype /Link") {
            link_annot_count += 1;
        }
        if lossy.contains("/Subtype /Widget") {
            widget_annot_count += 1;
        }
        if lossy.contains("/Subtype /Image") {
            image_xobject_count += 1;
        }
        if lossy.contains("/Type /Font") && !lossy.contains("/Type /FontDescriptor") {
            if let Some(bn) = extract_name_after_key(&lossy, "/BaseFont") {
                if bn.len() > 7 && bn.as_bytes()[6] == b'+' && !subset_font_tags.contains(&bn) {
                    subset_font_tags.push(bn.clone());
                }
                if !font_base_names.contains(&bn) {
                    font_base_names.push(bn);
                }
            }
            if let Some(tu_id) = extract_ref_ids_after_key(&lossy, "/ToUnicode")
                .first()
                .copied()
            {
                font_to_cmap_obj.insert(oid, tu_id);
            }
        }

        if let Some(decoded_stream) = decode_object_stream_payload(raw_body)? {
            if decoded_stream.windows(12).any(|w| w == b"begincodespa") {
                if let Ok(cmap_map) = parse_tounicode_cmap(&decoded_stream) {
                    cmaps_by_obj.insert(oid, cmap_map);
                }
            }
        }
    }

    let mut extracted = String::new();
    for (_, content_ids, font_res_map) in &page_contents {
        for &cid_obj in content_ids {
            if let Some(c_body) = objects.get(&cid_obj) {
                if let Some(stream_bytes) = decode_object_stream_payload(c_body)? {
                    extract_text_from_content_stream(
                        &stream_bytes,
                        font_res_map,
                        &font_to_cmap_obj,
                        &cmaps_by_obj,
                        &mut extracted,
                    );
                }
            }
        }
        if !extracted.ends_with('\n') && !extracted.is_empty() {
            extracted.push('\n');
        }
    }

    Ok(ParsedPdfSummary {
        version_header,
        object_count: objects.len(),
        xref_entry_count,
        page_object_ids,
        font_base_names,
        subset_font_tags,
        has_struct_tree_root,
        has_outlines,
        has_acroform,
        has_xmp_metadata,
        has_viewer_prefs,
        link_annot_count,
        widget_annot_count,
        image_xobject_count,
        extracted_unicode_text: extracted,
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn count_classic_xref_entries(pdf: &[u8]) -> usize {
    let xref_pos = match find_subslice(pdf, b"\nxref\n") {
        Some(v) => v,
        None => {
            return 0;
        }
    };
    let tail = String::from_utf8_lossy(&pdf[xref_pos + 6..]);
    let mut count = 0usize;
    for line in tail.lines() {
        let t = line.trim();
        if t.starts_with("trailer") {
            break;
        }
        if t.len() >= 18 && (t.ends_with(" n") || t.ends_with(" f")) {
            count += 1;
        }
    }
    count
}

fn decode_object_stream_payload(raw_body: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let s_pos = match find_subslice(raw_body, b"stream\n") {
        Some(v) => v,
        None => {
            return Ok(None);
        }
    };
    let dict_str = String::from_utf8_lossy(&raw_body[..s_pos]);
    let data_start = s_pos + 7;
    let e_rel = match find_subslice(&raw_body[data_start..], b"\nendstream") {
        Some(v) => v,
        None => {
            return Err(String::from("unterminated stream in indirect object"));
        }
    };
    let payload = &raw_body[data_start..data_start + e_rel];
    if dict_str.contains("/FlateDecode") && !dict_str.contains("/Predictor 15") {
        let inflated = zlib_ffi::inflate_zlib_bounded(payload, 64 * 1024 * 1024)?;
        Ok(Some(inflated))
    } else {
        Ok(Some(payload.to_vec()))
    }
}

fn extract_name_after_key(dict: &str, key: &str) -> Option<String> {
    let idx = dict.find(key)?;
    let after = dict[idx + key.len()..].trim_start();
    if !after.starts_with('/') {
        return None;
    }
    let name: String = after[1..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, '/' | '<' | '>' | '[' | ']'))
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn extract_ref_ids_after_key(dict: &str, key: &str) -> Vec<u32> {
    let idx = match dict.find(key) {
        Some(v) => v,
        None => {
            return Vec::new();
        }
    };
    let after = dict[idx + key.len()..].trim_start();
    let mut ids = Vec::new();
    if after.starts_with('[') {
        if let Some(end_b) = after.find(']') {
            let inner = &after[1..end_b];
            let toks: Vec<&str> = inner.split_whitespace().collect();
            let mut i = 0usize;
            while i + 2 < toks.len() {
                if toks[i + 2] == "R" {
                    if let Ok(v) = toks[i].parse::<u32>() {
                        ids.push(v);
                    }
                    i += 3;
                } else {
                    i += 1;
                }
            }
        }
    } else {
        let toks: Vec<&str> = after.split_whitespace().take(3).collect();
        if toks.len() == 3 && toks[2].starts_with('R') {
            if let Ok(v) = toks[0].parse::<u32>() {
                ids.push(v);
            }
        }
    }
    ids
}

fn extract_page_font_resource_map(dict: &str) -> BTreeMap<String, u32> {
    let mut map = BTreeMap::new();
    let f_pos = match dict.find("/Font <<") {
        Some(v) => v,
        None => {
            return map;
        }
    };
    let after = &dict[f_pos + 8..];
    let end_pos = match after.find(">>") {
        Some(v) => v,
        None => {
            return map;
        }
    };
    let toks: Vec<&str> = after[..end_pos].split_whitespace().collect();
    let mut i = 0usize;
    while i + 3 < toks.len() {
        if toks[i].starts_with('/') && toks[i + 3] == "R" {
            if let Ok(oid) = toks[i + 1].parse::<u32>() {
                map.insert(toks[i][1..].to_string(), oid);
            }
            i += 4;
        } else {
            i += 1;
        }
    }
    map
}

fn extract_text_from_content_stream(
    stream_bytes: &[u8],
    font_res_map: &BTreeMap<String, u32>,
    font_to_cmap_obj: &BTreeMap<u32, u32>,
    cmaps_by_obj: &BTreeMap<u32, BTreeMap<u16, String>>,
    out: &mut String,
) {
    let s = String::from_utf8_lossy(stream_bytes);
    let mut active_font_tag = String::from("F1");
    let mut idx = 0usize;
    let bytes = s.as_bytes();

    while idx < bytes.len() {
        if bytes[idx] == b'/' {
            let start = idx + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
                end += 1;
            }
            let candidate = &s[start..end];
            let rest = s[end..].trim_start();
            if rest
                .split_whitespace()
                .nth(1)
                .map(|op| op == "Tf")
                .unwrap_or(false)
            {
                active_font_tag = candidate.to_string();
            }
            idx = end;
        } else if bytes[idx] == b'<' && (idx + 1 < bytes.len() && bytes[idx + 1] != b'<') {
            if let Some(rel_close) = s[idx + 1..].find('>') {
                let hex_str = &s[idx + 1..idx + 1 + rel_close];
                let after = s[idx + 2 + rel_close..].trim_start();
                if after.starts_with("Tj") {
                    let cmap_opt = font_res_map
                        .get(&active_font_tag)
                        .and_then(|foid| font_to_cmap_obj.get(foid))
                        .and_then(|tu_id| cmaps_by_obj.get(tu_id));
                    if let Some(cmap) = cmap_opt {
                        let mut p = 0usize;
                        while p + 4 <= hex_str.len() {
                            if let Ok(cid) = u16::from_str_radix(&hex_str[p..p + 4], 16) {
                                if let Some(u) = cmap.get(&cid) {
                                    out.push_str(u);
                                }
                            }
                            p += 4;
                        }
                    }
                }
                idx += rel_close + 2;
            } else {
                idx += 1;
            }
        } else {
            idx += 1;
        }
    }
}
