use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsCompatAudit {
    pub has_settings_xml: bool,
    pub has_web_settings_xml: bool,
    pub compatibility_mode: Option<u32>,
    pub document_protected: bool,
    pub protection_edit_mode: Option<String>,
    pub write_protected: bool,
    pub track_revisions_enabled: bool,
    pub even_and_odd_headers: bool,
    pub mail_merge_configured: bool,
    pub rsid_count: usize,
    pub math_default_font: Option<String>,
    pub decimal_symbol: Option<String>,
    pub list_separator: Option<String>,
}

pub fn validate_settings_and_web_settings(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> SettingsCompatAudit {
    let mut audit = SettingsCompatAudit::default();

    if let Some(bytes) = pkg.part_bytes("word/settings.xml") {
        audit.has_settings_xml = true;
        match docx4_xml::parse_xml_bytes(bytes, xml_limits) {
            Ok(doc) => {
                if doc.root.local_name() != "settings" {
                    rep.push(
                        "SETTINGS_WRONG_ROOT",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("word/settings.xml".to_string()),
                        format!("expected <w:settings> root, got <{}>", doc.root.qname),
                    );
                } else {
                    inspect_settings_root(&doc.root, pkg, strict_mode, &mut audit, rep);
                }
            }
            Err(e) => {
                rep.push(
                    "SETTINGS_XML_MALFORMED",
                    WordConformanceTier::OpenRefusedFatal,
                    Some("word/settings.xml".to_string()),
                    format!("malformed word/settings.xml: {:?}", e),
                );
            }
        }
    }

    if let Some(wbytes) = pkg.part_bytes("word/webSettings.xml") {
        audit.has_web_settings_xml = true;
        match docx4_xml::parse_xml_bytes(wbytes, xml_limits) {
            Ok(wdoc) => {
                if wdoc.root.local_name() != "webSettings" {
                    rep.push(
                        "WEBSETTINGS_WRONG_ROOT",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("word/webSettings.xml".to_string()),
                        format!("expected <w:webSettings> root, got <{}>", wdoc.root.qname),
                    );
                } else {
                    inspect_web_settings_root(&wdoc.root, pkg, rep);
                }
            }
            Err(e) => {
                rep.push(
                    "WEBSETTINGS_XML_MALFORMED",
                    WordConformanceTier::OpenRefusedFatal,
                    Some("word/webSettings.xml".to_string()),
                    format!("malformed word/webSettings.xml: {:?}", e),
                );
            }
        }
    }

    audit
}

fn inspect_settings_root(
    root: &XmlElement,
    pkg: &OpcPackage,
    strict_mode: bool,
    audit: &mut SettingsCompatAudit,
    rep: &mut ValidationReport,
) {
    for child in root.child_elements() {
        match child.local_name() {
            "compat" => inspect_compat_block(child, strict_mode, audit, rep),
            "documentProtection" => inspect_document_protection(child, audit, rep),
            "writeProtection" => {
                audit.write_protected = true;
                validate_crypto_spin_attributes(
                    child,
                    "word/settings.xml",
                    "SETTINGS_WRITEPROT",
                    rep,
                );
            }
            "trackRevisions" => {
                audit.track_revisions_enabled = parse_bool_on(child);
            }
            "evenAndOddHeaders" => {
                audit.even_and_odd_headers = parse_bool_on(child);
            }
            "mailMerge" => {
                audit.mail_merge_configured = true;
                inspect_mail_merge_block(child, pkg, rep);
            }
            "rsids" => {
                inspect_rsids_block(child, audit, rep);
            }
            "mathPr" => {
                inspect_math_pr_block(child, audit, rep);
            }
            "zoom" => {
                inspect_zoom_element(child, rep);
            }
            "defaultTabStop" => {
                if let Some(raw) = child.attr("w:val").or_else(|| child.attr_by_local("val")) {
                    if let Ok(v) = raw.parse::<i64>() {
                        if !(0..=31_680).contains(&v) {
                            rep.push(
                                "SETTINGS_DEFAULT_TAB_STOP_RANGE",
                                WordConformanceTier::Warning,
                                Some("word/settings.xml".to_string()),
                                format!("w:defaultTabStop val={} outside [0..31680] twips", v),
                            );
                        }
                    }
                }
            }
            "decimalSymbol" => {
                audit.decimal_symbol = child
                    .attr("w:val")
                    .or_else(|| child.attr_by_local("val"))
                    .map(|s| s.to_string());
            }
            "listSeparator" => {
                audit.list_separator = child
                    .attr("w:val")
                    .or_else(|| child.attr_by_local("val"))
                    .map(|s| s.to_string());
            }
            "attachedTemplate" => {
                inspect_settings_rel_ref(child, pkg, "attachedTemplate", rep);
            }
            _ => {}
        }
    }

    if let (Some(dec), Some(sep)) = (&audit.decimal_symbol, &audit.list_separator) {
        if !dec.is_empty() && dec == sep {
            rep.push(
                "SETTINGS_DECIMAL_EQUALS_LIST_SEP",
                WordConformanceTier::Warning,
                Some("word/settings.xml".to_string()),
                format!(
                    "decimalSymbol and listSeparator are both '{}' breaking formula tokenization",
                    dec
                ),
            );
        }
    }
}

fn parse_bool_on(el: &XmlElement) -> bool {
    match el.attr("w:val").or_else(|| el.attr_by_local("val")) {
        Some(v) => !matches!(v, "0" | "false" | "off"),
        None => true,
    }
}

fn inspect_compat_block(
    compat: &XmlElement,
    strict_mode: bool,
    audit: &mut SettingsCompatAudit,
    rep: &mut ValidationReport,
) {
    for c in compat.child_elements() {
        let loc = c.local_name();
        if loc == "compatSetting" {
            let name = c
                .attr("w:name")
                .or_else(|| c.attr_by_local("name"))
                .unwrap_or("");
            let val = c
                .attr("w:val")
                .or_else(|| c.attr_by_local("val"))
                .unwrap_or("");
            if name == "compatibilityMode" {
                match val.parse::<u32>() {
                    Ok(mode) => {
                        audit.compatibility_mode = Some(mode);
                        if !matches!(mode, 11 | 12 | 14 | 15) {
                            rep.push(
                                "SETTINGS_UNKNOWN_COMPAT_MODE",
                                WordConformanceTier::Warning,
                                Some("word/settings.xml".to_string()),
                                format!("non-standard compatibilityMode='{}' (expected 11, 12, 14, or 15)", mode),
                            );
                        }
                        if strict_mode && mode < 15 {
                            rep.push(
                                "STRICT_LEGACY_COMPAT_MODE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some("word/settings.xml".to_string()),
                                format!(
                                    "ISO/IEC 29500 Strict requires compatibilityMode=15, found {}",
                                    mode
                                ),
                            );
                        }
                    }
                    Err(_) => {
                        rep.push(
                            "SETTINGS_NON_INT_COMPAT_MODE",
                            WordConformanceTier::Warning,
                            Some("word/settings.xml".to_string()),
                            format!("non-integer compatibilityMode val='{}'", val),
                        );
                    }
                }
            }
        } else if strict_mode
            && matches!(
                loc,
                "useWord97LineBreakRules"
                    | "useWord2002TableStyleRules"
                    | "footnoteLayoutLikeWW8"
                    | "shapeLayoutLikeWW8"
                    | "mwSmallCaps"
                    | "wpJustification"
            )
        {
            rep.push(
                "STRICT_FORBIDS_LEGACY_COMPAT_FLAG",
                WordConformanceTier::EditRefusedCorrupt,
                Some("word/settings.xml".to_string()),
                format!(
                    "ISO/IEC 29500 Strict forbids legacy compatibility element <w:{}>",
                    loc
                ),
            );
        }
    }
}

fn inspect_document_protection(
    el: &XmlElement,
    audit: &mut SettingsCompatAudit,
    rep: &mut ValidationReport,
) {
    let enforcement = el
        .attr("w:enforcement")
        .or_else(|| el.attr_by_local("enforcement"))
        .map(|v| matches!(v, "1" | "true" | "on"))
        .unwrap_or(false);
    audit.document_protected = enforcement;

    if let Some(edit) = el.attr("w:edit").or_else(|| el.attr_by_local("edit")) {
        audit.protection_edit_mode = Some(edit.to_string());
        if !matches!(
            edit,
            "none" | "readOnly" | "comments" | "trackedChanges" | "forms"
        ) {
            rep.push(
                "SETTINGS_INVALID_PROTECTION_MODE",
                WordConformanceTier::EditRefusedCorrupt,
                Some("word/settings.xml".to_string()),
                format!("invalid w:documentProtection w:edit='{}'", edit),
            );
        }
    }
    validate_crypto_spin_attributes(el, "word/settings.xml", "SETTINGS_DOCPROT", rep);
}

fn validate_crypto_spin_attributes(
    el: &XmlElement,
    part_name: &str,
    prefix_code: &'static str,
    rep: &mut ValidationReport,
) {
    if let Some(spin_raw) = el
        .attr("w:cryptSpinCount")
        .or_else(|| el.attr_by_local("cryptSpinCount"))
    {
        match spin_raw.parse::<u64>() {
            Ok(sp) if sp <= 5_000_000 => {}
            Ok(sp) => {
                let code = if prefix_code == "SETTINGS_DOCPROT" {
                    "SETTINGS_DOCPROT_SPIN_EXCESSIVE"
                } else {
                    "SETTINGS_WRITEPROT_SPIN_EXCESSIVE"
                };
                rep.push(
                    code,
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("cryptSpinCount={} exceeds 5,000,000 DoS ceiling", sp),
                );
            }
            Err(_) => {
                rep.push(
                    "SETTINGS_INVALID_SPIN_COUNT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("non-integer cryptSpinCount='{}'", spin_raw),
                );
            }
        }
    }

    let has_hash = el
        .attr("w:hash")
        .or_else(|| el.attr_by_local("hash"))
        .is_some();
    let has_salt = el
        .attr("w:salt")
        .or_else(|| el.attr_by_local("salt"))
        .is_some();
    if has_hash != has_salt {
        rep.push(
            "SETTINGS_UNPAIRED_HASH_SALT",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "protection element specifies w:hash without w:salt or vice versa",
        );
    }
}

fn inspect_mail_merge_block(mm: &XmlElement, pkg: &OpcPackage, rep: &mut ValidationReport) {
    let mut has_main_type = false;
    for c in mm.child_elements() {
        match c.local_name() {
            "mainDocumentType" => has_main_type = true,
            "dataSource" | "headerSource" => {
                inspect_settings_rel_ref(c, pkg, c.local_name(), rep);
            }
            _ => {}
        }
    }
    if !has_main_type {
        rep.push(
            "SETTINGS_MAILMERGE_MISSING_DOCTYPE",
            WordConformanceTier::Warning,
            Some("word/settings.xml".to_string()),
            "<w:mailMerge> missing required <w:mainDocumentType>",
        );
    }
}

fn inspect_settings_rel_ref(
    el: &XmlElement,
    pkg: &OpcPackage,
    tag_label: &str,
    rep: &mut ValidationReport,
) {
    let rid = match el.attr("r:id").or_else(|| el.attr_by_local("id")) {
        Some(r) if !r.is_empty() => r,
        _ => return,
    };
    let rels_path = rels_path_for_part("word/settings.xml");
    match pkg.rels.get(&rels_path) {
        Some(rs) => {
            if let Some(rel) = rs.by_id.get(&docx4_opc::RelId(rid.to_string())) {
                if !rel.is_external {
                    let base = base_dir_for_part("word/settings.xml");
                    if let Some(tp) = rs.resolve_target_for_id(&base, rid) {
                        if !pkg.entries.contains_key(&tp) {
                            rep.push(
                                "SETTINGS_DANGLING_INTERNAL_REL",
                                WordConformanceTier::ContentLoss,
                                Some("word/settings.xml".to_string()),
                                format!(
                                    "<w:{}> r:id='{}' targets missing part '{}'",
                                    tag_label, rid, tp
                                ),
                            );
                        }
                    }
                }
            } else {
                rep.push(
                    "SETTINGS_UNKNOWN_RID",
                    WordConformanceTier::Warning,
                    Some("word/settings.xml".to_string()),
                    format!(
                        "<w:{}> references undefined relationship '{}' in settings.xml.rels",
                        tag_label, rid
                    ),
                );
            }
        }
        None => {
            rep.push(
                "SETTINGS_MISSING_RELS_PART",
                WordConformanceTier::Warning,
                Some("word/settings.xml".to_string()),
                format!(
                    "<w:{}> references '{}' but word/_rels/settings.xml.rels is absent",
                    tag_label, rid
                ),
            );
        }
    }
}

fn inspect_rsids_block(
    rsids: &XmlElement,
    audit: &mut SettingsCompatAudit,
    rep: &mut ValidationReport,
) {
    let mut seen = BTreeSet::new();
    for c in rsids.child_elements() {
        if matches!(c.local_name(), "rsidRoot" | "rsid") {
            if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                audit.rsid_count += 1;
                if v.len() != 8 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                    rep.push(
                        "SETTINGS_INVALID_RSID_HEX8",
                        WordConformanceTier::Warning,
                        Some("word/settings.xml".to_string()),
                        format!("invalid 8-hex-digit RSID '{}'", v),
                    );
                } else if c.local_name() == "rsid" && !seen.insert(v.to_ascii_uppercase()) {
                    rep.push(
                        "SETTINGS_DUPLICATE_RSID",
                        WordConformanceTier::Warning,
                        Some("word/settings.xml".to_string()),
                        format!("duplicate <w:rsid w:val='{}'> in settings.xml", v),
                    );
                }
            }
        }
    }
}

fn inspect_math_pr_block(
    mpr: &XmlElement,
    audit: &mut SettingsCompatAudit,
    rep: &mut ValidationReport,
) {
    for c in mpr.child_elements() {
        match c.local_name() {
            "mathFont" => {
                audit.math_default_font = c
                    .attr("m:val")
                    .or_else(|| c.attr_by_local("val"))
                    .map(|s| s.to_string());
            }
            "defJc" => {
                if let Some(jc) = c.attr("m:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(jc, "left" | "right" | "center" | "centerGroup") {
                        rep.push(
                            "SETTINGS_INVALID_MATH_JC",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/settings.xml".to_string()),
                            format!("invalid m:defJc val='{}'", jc),
                        );
                    }
                }
            }
            "brkBin" => {
                if let Some(v) = c.attr("m:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(v, "before" | "after" | "repeat") {
                        rep.push(
                            "SETTINGS_INVALID_MATH_BRKBIN",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/settings.xml".to_string()),
                            format!("invalid m:brkBin val='{}'", v),
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn inspect_zoom_element(zoom: &XmlElement, rep: &mut ValidationReport) {
    if let Some(pct) = zoom
        .attr("w:percent")
        .or_else(|| zoom.attr_by_local("percent"))
    {
        let trimmed = pct.strip_suffix('%').unwrap_or(pct);
        match trimmed.parse::<i64>() {
            Ok(v) if (10..=500).contains(&v) => {}
            Ok(v) => {
                rep.push(
                    "SETTINGS_ZOOM_OUT_OF_RANGE",
                    WordConformanceTier::Warning,
                    Some("word/settings.xml".to_string()),
                    format!("w:zoom percent='{}' outside ECMA-376 [10..500]% range", v),
                );
            }
            Err(_) => {
                rep.push(
                    "SETTINGS_ZOOM_INVALID",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/settings.xml".to_string()),
                    format!("invalid w:zoom percent='{}'", pct),
                );
            }
        }
    }
}

fn inspect_web_settings_root(root: &XmlElement, pkg: &OpcPackage, rep: &mut ValidationReport) {
    for c in root.child_elements() {
        if c.local_name() == "frameset" {
            validate_frameset_tree(c, pkg, rep);
        }
    }
}

fn validate_frameset_tree(frameset: &XmlElement, pkg: &OpcPackage, rep: &mut ValidationReport) {
    let rels_path = rels_path_for_part("word/webSettings.xml");
    let ws_rels = pkg.rels.get(&rels_path);
    let mut stack = vec![frameset];
    while let Some(el) = stack.pop() {
        if el.local_name() == "frame" {
            for fc in el.child_elements() {
                if fc.local_name() == "sourceFileName" {
                    if let Some(rid) = fc.attr("r:id").or_else(|| fc.attr_by_local("id")) {
                        let exists = ws_rels
                            .map(|r| r.by_id.contains_key(&docx4_opc::RelId(rid.to_string())))
                            .unwrap_or(false);
                        if !exists {
                            rep.push(
                                "WEBSETTINGS_FRAME_DANGLING_RID",
                                WordConformanceTier::Warning,
                                Some("word/webSettings.xml".to_string()),
                                format!("webSettings frame sourceFileName r:id='{}' missing from webSettings.xml.rels", rid),
                            );
                        }
                    }
                }
            }
        }
        for c in el.child_elements() {
            if c.local_name() == "frameset" || c.local_name() == "frame" {
                stack.push(c);
            }
        }
    }
}
