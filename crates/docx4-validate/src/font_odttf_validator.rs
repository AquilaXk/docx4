use docx4_opc::{rel_uri_graph::resolve_opc_relative_target, OpcPackage};
use docx4_xml::{parse_xml_bytes, xsd_datatypes::is_valid_st_guid, XmlElement, XmlLimits};

use crate::{ValidationReport, WordConformanceTier};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontTableAuditSummary {
    pub declared_fonts: usize,
    pub embedded_refs: usize,
    pub valid_embedded_sfnts: usize,
    pub obfuscated_odttf_count: usize,
}

pub(crate) fn validate_package_fonts_and_odttf(
    pkg: &OpcPackage,
    limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> FontTableAuditSummary {
    let mut summary = FontTableAuditSummary {
        declared_fonts: 0,
        embedded_refs: 0,
        valid_embedded_sfnts: 0,
        obfuscated_odttf_count: 0,
    };

    let font_xml_bytes = match pkg.part_bytes("word/fontTable.xml") {
        Some(b) => b,
        None => return summary,
    };

    let doc = match parse_xml_bytes(font_xml_bytes, limits) {
        Ok(d) => d,
        Err(e) => {
            rep.push(
                "FONT_TABLE_MALFORMED_XML",
                WordConformanceTier::EditRefusedCorrupt,
                Some(String::from("word/fontTable.xml")),
                format!("malformed word/fontTable.xml: {:?}", e),
            );
            return summary;
        }
    };

    let rel_store = pkg.rels.get("word/_rels/fontTable.xml.rels");

    for font_el in doc.root.child_elements() {
        if font_el.local_name() != "font" {
            continue;
        }
        summary.declared_fonts += 1;
        let font_name = font_el
            .attr("w:name")
            .or_else(|| font_el.attr_by_local("name"))
            .unwrap_or("");
        if font_name.trim().is_empty() {
            rep.push(
                "FONT_MISSING_NAME",
                WordConformanceTier::Warning,
                Some(String::from("word/fontTable.xml")),
                "<w:font> declaration has empty @w:name",
            );
        }

        validate_panose_and_sig(font_el, font_name, rep);

        for embed_tag in [
            "embedRegular",
            "embedBold",
            "embedItalic",
            "embedBoldItalic",
        ] {
            if let Some(emb) = font_el
                .child_elements()
                .find(|c| c.local_name() == embed_tag)
            {
                summary.embedded_refs += 1;
                check_single_embedded_font_ref(
                    pkg,
                    rel_store,
                    font_name,
                    embed_tag,
                    emb,
                    &mut summary,
                    rep,
                );
            }
        }
    }

    summary
}

fn validate_panose_and_sig(font_el: &XmlElement, font_name: &str, rep: &mut ValidationReport) {
    if let Some(panose) = font_el
        .child_elements()
        .find(|c| c.local_name() == "panose1")
    {
        if let Some(val) = panose.attr("w:val").or_else(|| panose.attr_by_local("val")) {
            let trimmed = val.trim();
            if trimmed.len() != 20 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
                rep.push(
                    "FONT_INVALID_PANOSE1",
                    WordConformanceTier::Warning,
                    Some(String::from("word/fontTable.xml")),
                    format!(
                        "font '{}' w:panose1 '{}' must be 20 hex digits",
                        font_name, val
                    ),
                );
            }
        }
    }
    if let Some(sig) = font_el.child_elements().find(|c| c.local_name() == "sig") {
        for attr in ["usb0", "usb1", "usb2", "usb3", "csb0", "csb1"] {
            if let Some(val) = sig.attr_by_local(attr) {
                let t = val.trim();
                if t.len() != 8 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
                    rep.push(
                        "FONT_INVALID_UNICODE_SIG",
                        WordConformanceTier::Warning,
                        Some(String::from("word/fontTable.xml")),
                        format!(
                            "font '{}' w:sig @{}='{}' must be 8 hex digits",
                            font_name, attr, val
                        ),
                    );
                }
            }
        }
    }
}

fn check_single_embedded_font_ref(
    pkg: &OpcPackage,
    rel_store: Option<&docx4_opc::RelStore>,
    font_name: &str,
    embed_tag: &str,
    emb_el: &XmlElement,
    summary: &mut FontTableAuditSummary,
    rep: &mut ValidationReport,
) {
    let rid = match emb_el.attr("r:id").or_else(|| emb_el.attr_by_local("id")) {
        Some(id) if !id.is_empty() => id,
        _ => {
            rep.push(
                "FONT_EMBED_MISSING_RID",
                WordConformanceTier::ContentLoss,
                Some(String::from("word/fontTable.xml")),
                format!("font '{}' <w:{}> missing r:id", font_name, embed_tag),
            );
            return;
        }
    };

    let rel = match rel_store.and_then(|s| s.by_id.get(&docx4_opc::RelId(rid.to_string()))) {
        Some(r) => r,
        None => {
            rep.push(
                "FONT_EMBED_DANGLING_REL",
                WordConformanceTier::ContentLoss,
                Some(String::from("word/fontTable.xml")),
                format!(
                    "font '{}' <w:{}> r:id='{}' missing from fontTable.xml.rels",
                    font_name, embed_tag, rid
                ),
            );
            return;
        }
    };

    let target_part = match resolve_opc_relative_target("word/fontTable.xml", &rel.target) {
        Ok(tp) => tp,
        Err(_) => {
            rep.push(
                "FONT_EMBED_INVALID_TARGET",
                WordConformanceTier::ContentLoss,
                Some(String::from("word/_rels/fontTable.xml.rels")),
                format!("invalid embedded font target '{}'", rel.target),
            );
            return;
        }
    };

    let raw_font = match pkg.part_bytes(&target_part) {
        Some(b) => b,
        None => {
            rep.push(
                "FONT_EMBED_PART_MISSING",
                WordConformanceTier::ContentLoss,
                Some(target_part),
                format!(
                    "embedded font stream for '{}' not found in package",
                    font_name
                ),
            );
            return;
        }
    };

    let font_key = emb_el
        .attr("w:fontKey")
        .or_else(|| emb_el.attr_by_local("fontKey"));
    let is_odttf = target_part.to_ascii_lowercase().ends_with(".odttf")
        || pkg
            .content_types
            .as_ref()
            .and_then(|ct| ct.mime_for_part(&target_part))
            == Some("application/vnd.openxmlformats-officedocument.obfuscatedFont");

    let decoded_sfnt: Vec<u8> = if is_odttf {
        summary.obfuscated_odttf_count += 1;
        let guid = match font_key {
            Some(g) if is_valid_st_guid(g) => g,
            Some(bad) => {
                rep.push(
                    "FONT_ODTTF_INVALID_GUID",
                    WordConformanceTier::ContentLoss,
                    Some(target_part),
                    format!("invalid w:fontKey GUID '{}' on obfuscated font", bad),
                );
                return;
            }
            None => {
                rep.push(
                    "FONT_ODTTF_MISSING_FONTKEY",
                    WordConformanceTier::ContentLoss,
                    Some(target_part),
                    "obfuscated .odttf font missing required @w:fontKey GUID",
                );
                return;
            }
        };
        match deobfuscate_odttf_header(raw_font, guid) {
            Some(buf) => buf,
            None => {
                rep.push(
                    "FONT_ODTTF_TRUNCATED",
                    WordConformanceTier::ContentLoss,
                    Some(target_part),
                    "obfuscated .odttf stream shorter than 32-byte XOR header",
                );
                return;
            }
        }
    } else {
        raw_font.to_vec()
    };

    match verify_sfnt_directory_and_core_tables(&decoded_sfnt) {
        Ok(()) => summary.valid_embedded_sfnts += 1,
        Err(reason) => {
            rep.push(
                "FONT_SFNT_CORRUPT",
                WordConformanceTier::ContentLoss,
                Some(target_part),
                format!(
                    "embedded font '{}' failed sfnt verification: {}",
                    font_name, reason
                ),
            );
        }
    }
}

pub fn deobfuscate_odttf_header(raw: &[u8], guid_str: &str) -> Option<Vec<u8>> {
    if raw.len() < 32 {
        return None;
    }
    let hex_digits: Vec<u8> = guid_str.bytes().filter(|b| b.is_ascii_hexdigit()).collect();
    if hex_digits.len() != 32 {
        return None;
    }
    let mut key = [0u8; 16];
    for i in 0..16 {
        let s = std::str::from_utf8(&hex_digits[i * 2..i * 2 + 2]).ok()?;
        key[15 - i] = u8::from_str_radix(s, 16).ok()?;
    }
    let mut out = raw.to_vec();
    for i in 0..16 {
        out[i] ^= key[i];
        out[i + 16] ^= key[i];
    }
    Some(out)
}

pub fn verify_sfnt_directory_and_core_tables(sfnt: &[u8]) -> Result<(), &'static str> {
    if sfnt.len() < 12 {
        return Err("sfnt shorter than 12-byte offset table");
    }
    let tag = &sfnt[0..4];
    let is_ttf = tag == [0x00, 0x01, 0x00, 0x00] || tag == b"true";
    let is_otf = tag == b"OTTO";
    if !is_ttf && !is_otf {
        return Err("unrecognized sfnt scaler magic");
    }

    let num_tables = u16::from_be_bytes([sfnt[4], sfnt[5]]) as usize;
    if num_tables == 0 || num_tables > 256 {
        return Err("invalid sfnt numTables count");
    }
    if 12 + num_tables * 16 > sfnt.len() {
        return Err("sfnt table directory truncated");
    }

    let mut head_slice: Option<&[u8]> = None;
    let mut maxp_slice: Option<&[u8]> = None;
    let mut hhea_slice: Option<&[u8]> = None;
    let mut hmtx_slice: Option<&[u8]> = None;
    let mut has_cmap = false;

    for idx in 0..num_tables {
        let rec = 12 + idx * 16;
        let t_tag = &sfnt[rec..rec + 4];
        let off = u32::from_be_bytes([sfnt[rec + 8], sfnt[rec + 9], sfnt[rec + 10], sfnt[rec + 11]])
            as usize;
        let len = u32::from_be_bytes([
            sfnt[rec + 12],
            sfnt[rec + 13],
            sfnt[rec + 14],
            sfnt[rec + 15],
        ]) as usize;
        if off.checked_add(len).is_none_or(|end| end > sfnt.len()) {
            return Err("sfnt table record points past EOF");
        }
        let slice = &sfnt[off..off + len];
        match t_tag {
            b"head" => head_slice = Some(slice),
            b"maxp" => maxp_slice = Some(slice),
            b"hhea" => hhea_slice = Some(slice),
            b"hmtx" => hmtx_slice = Some(slice),
            b"cmap" => has_cmap = true,
            _ => {}
        }
    }

    let head = head_slice.ok_or("missing required 'head' table")?;
    if head.len() < 54 {
        return Err("'head' table shorter than 54 bytes");
    }
    let head_magic = u32::from_be_bytes([head[12], head[13], head[14], head[15]]);
    if head_magic != 0x5F0F_3CF5 {
        return Err("'head' magicNumber mismatch (expected 0x5F0F3CF5)");
    }
    let upem = u16::from_be_bytes([head[18], head[19]]);
    if !(16..=16384).contains(&upem) {
        return Err("'head' unitsPerEm outside OpenType [16, 16384] range");
    }

    let maxp = maxp_slice.ok_or("missing required 'maxp' table")?;
    if maxp.len() < 6 {
        return Err("'maxp' table shorter than 6 bytes");
    }
    let num_glyphs = u16::from_be_bytes([maxp[4], maxp[5]]) as usize;
    if num_glyphs == 0 {
        return Err("'maxp' numGlyphs cannot be zero");
    }

    if let (Some(hhea), Some(hmtx)) = (hhea_slice, hmtx_slice) {
        if hhea.len() < 36 {
            return Err("'hhea' table shorter than 36 bytes");
        }
        let num_h_metrics = u16::from_be_bytes([hhea[34], hhea[35]]) as usize;
        if num_h_metrics == 0 || num_h_metrics > num_glyphs {
            return Err("'hhea' numberOfHMetrics exceeds 'maxp' numGlyphs");
        }
        let min_hmtx_bytes = num_h_metrics * 4 + (num_glyphs - num_h_metrics) * 2;
        if hmtx.len() < min_hmtx_bytes {
            return Err("'hmtx' table shorter than metrics required by hhea/maxp");
        }
    }

    if !has_cmap {
        return Err("missing required 'cmap' character map table");
    }
    Ok(())
}
