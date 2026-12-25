use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::{OpcPackage, RelStore};
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VmlOleFormAudit {
    pub vml_shapes_counted: usize,
    pub vml_shapetypes_counted: usize,
    pub vml_imagedata_refs: usize,
    pub vml_textboxes_counted: usize,
    pub ole_objects_counted: usize,
    pub activex_controls_counted: usize,
    pub legacy_form_fields_counted: usize,
}

pub fn validate_vml_ole_and_legacy_forms(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_conformance: bool,
    rep: &mut ValidationReport,
) -> VmlOleFormAudit {
    let mut audit = VmlOleFormAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let rels_name = rels_path_for_part(part_name);
        let part_rels = pkg.rels.get(&rels_name);
        let base_dir = base_dir_for_part(part_name);

        audit_part_vml_ole_forms(
            &doc.root,
            part_name,
            pkg,
            part_rels,
            &base_dir,
            strict_conformance,
            &mut audit,
            rep,
        );
    }

    audit_activex_xml_parts(pkg, xml_limits, &mut audit, rep);
    audit
}

#[allow(clippy::too_many_arguments)]
fn audit_part_vml_ole_forms(
    root: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    strict_conformance: bool,
    audit: &mut VmlOleFormAudit,
    rep: &mut ValidationReport,
) {
    let mut seen_vml_ids = BTreeSet::new();
    let mut stack: Vec<(&XmlElement, bool)> = vec![(root, false)];

    while let Some((el, in_mc_fallback)) = stack.pop() {
        let now_fallback = in_mc_fallback || el.qname == "mc:Fallback";
        let loc = el.local_name();
        let prefix = el.prefix();

        if strict_conformance
            && !now_fallback
            && (matches!(loc, "pict" | "object") || matches!(prefix, "v" | "o"))
        {
            rep.push(
                "STRICT_FORBIDS_LEGACY_VML_OLE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!(
                    "ISO/IEC 29500 Strict forbids legacy VML/OLE element <{}> outside mc:Fallback",
                    el.qname
                ),
            );
        }

        match loc {
            "shapetype" if prefix == "v" || el.qname == "shapetype" => {
                audit.vml_shapetypes_counted += 1;
                check_vml_unique_id(el, part_name, &mut seen_vml_ids, rep);
            }
            "shape" | "rect" | "oval" | "roundrect" | "line" | "polyline" | "arc" | "curve"
            | "group"
                if prefix == "v" =>
            {
                audit.vml_shapes_counted += 1;
                check_vml_unique_id(el, part_name, &mut seen_vml_ids, rep);
                if let Some(style_str) = el.attr("style") {
                    validate_vml_css_style_declarations(style_str, part_name, rep);
                }
            }
            "imagedata" if prefix == "v" || el.qname.ends_with("imagedata") => {
                audit.vml_imagedata_refs += 1;
                validate_vml_imagedata_ref(el, part_name, pkg, part_rels, base_dir, rep);
            }
            "textbox" if prefix == "v" || el.qname.ends_with("textbox") => {
                audit.vml_textboxes_counted += 1;
                let has_txbx_content = el.child_elements().any(|c| c.local_name() == "txbxContent");
                if !has_txbx_content {
                    rep.push(
                        "VML_TEXTBOX_MISSING_TXBXCONTENT",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<v:textbox> contains no <w:txbxContent>",
                    );
                }
            }
            "OLEObject" => {
                audit.ole_objects_counted += 1;
                validate_ole_object_element(el, part_name, pkg, part_rels, base_dir, rep);
            }
            "control" if el.qname == "w:control" => {
                audit.activex_controls_counted += 1;
                validate_wml_activex_control_ref(el, part_name, pkg, part_rels, base_dir, rep);
            }
            "ffData" => {
                audit.legacy_form_fields_counted += 1;
                validate_legacy_form_field_data(el, part_name, rep);
            }
            _ => {}
        }

        for c in el.child_elements() {
            stack.push((c, now_fallback));
        }
    }
}

fn check_vml_unique_id(
    el: &XmlElement,
    part_name: &str,
    seen: &mut BTreeSet<String>,
    rep: &mut ValidationReport,
) {
    if let Some(id) = el.attr("id").or_else(|| el.attr("o:spid")) {
        if !id.is_empty() && !seen.insert(id.to_string()) {
            rep.push(
                "VML_DUPLICATE_SHAPE_ID",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("duplicate VML shape identifier '{}'", id),
            );
        }
    }
}

fn validate_vml_css_style_declarations(
    style_str: &str,
    part_name: &str,
    rep: &mut ValidationReport,
) {
    for decl in style_str.split(';') {
        let trimmed = decl.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (prop, val) = match trimmed.split_once(':') {
            Some((p, v)) => (p.trim(), v.trim()),
            None => {
                rep.push(
                    "VML_MALFORMED_STYLE_PAIR",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("malformed VML CSS style token '{}'", trimmed),
                );
                continue;
            }
        };
        if matches!(prop, "width" | "height") && val.starts_with('-') {
            rep.push(
                "VML_NEGATIVE_DIMENSION",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!("negative VML dimension {}:{}", prop, val),
            );
        }
    }
}

fn validate_vml_imagedata_ref(
    el: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    rep: &mut ValidationReport,
) {
    let rid = match el
        .attr("r:id")
        .or_else(|| el.attr("o:relid"))
        .or_else(|| el.attr_by_local("id"))
    {
        Some(r) if !r.is_empty() => r,
        _ => return,
    };

    let rels = match part_rels {
        Some(r) => r,
        None => {
            rep.push(
                "VML_IMAGEDATA_MISSING_RELS",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!("<v:imagedata> references '{}' but part has no .rels", rid),
            );
            return;
        }
    };

    match rels.by_id.get(&docx4_opc::RelId(rid.to_string())) {
        Some(rel) => {
            if !rel.is_external {
                if let Some(tp) = rels.resolve_target_for_id(base_dir, rid) {
                    if !pkg.entries.contains_key(&tp) {
                        rep.push(
                            "VML_IMAGEDATA_DANGLING_TARGET",
                            WordConformanceTier::ContentLoss,
                            Some(part_name.to_string()),
                            format!(
                                "<v:imagedata> r:id='{}' targets missing image '{}'",
                                rid, tp
                            ),
                        );
                    }
                }
            }
        }
        None => {
            rep.push(
                "VML_IMAGEDATA_UNKNOWN_RID",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                format!("<v:imagedata> references undefined relationship '{}'", rid),
            );
        }
    }
}

fn validate_ole_object_element(
    el: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    rep: &mut ValidationReport,
) {
    let ole_type = el.attr("Type").unwrap_or("Embed");
    if !matches!(ole_type, "Embed" | "Link") {
        rep.push(
            "OLE_INVALID_OBJECT_TYPE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "invalid o:OLEObject Type='{}' (expected Embed or Link)",
                ole_type
            ),
        );
    }

    let rid = match el.attr("r:id").or_else(|| el.attr_by_local("id")) {
        Some(r) if !r.is_empty() => r,
        _ => {
            rep.push(
                "OLE_MISSING_RID",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                "<o:OLEObject> missing required r:id",
            );
            return;
        }
    };

    if let Some(rels) = part_rels {
        match rels.by_id.get(&docx4_opc::RelId(rid.to_string())) {
            Some(rel) => {
                if ole_type == "Embed" && !rel.is_external {
                    if let Some(tp) = rels.resolve_target_for_id(base_dir, rid) {
                        if !pkg.entries.contains_key(&tp) {
                            rep.push(
                                "OLE_DANGLING_EMBEDDING",
                                WordConformanceTier::ContentLoss,
                                Some(part_name.to_string()),
                                format!(
                                    "embedded OLEObject '{}' targets missing part '{}'",
                                    rid, tp
                                ),
                            );
                        }
                    }
                }
            }
            None => {
                rep.push(
                    "OLE_UNKNOWN_RID",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.to_string()),
                    format!("<o:OLEObject> references undefined relationship '{}'", rid),
                );
            }
        }
    }
}

fn validate_wml_activex_control_ref(
    el: &XmlElement,
    part_name: &str,
    pkg: &OpcPackage,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    rep: &mut ValidationReport,
) {
    let rid = match el.attr("r:id").or_else(|| el.attr_by_local("id")) {
        Some(r) if !r.is_empty() => r,
        _ => return,
    };
    if let Some(rels) = part_rels {
        if let Some(tp) = rels.resolve_target_for_id(base_dir, rid) {
            if !pkg.entries.contains_key(&tp) {
                rep.push(
                    "ACTIVEX_DANGLING_CONTROL_XML",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.to_string()),
                    format!(
                        "<w:control> r:id='{}' targets missing ActiveX part '{}'",
                        rid, tp
                    ),
                );
            }
        }
    }
}

fn audit_activex_xml_parts(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    audit: &mut VmlOleFormAudit,
    rep: &mut ValidationReport,
) {
    for (part_name, payload) in &pkg.entries {
        let lower = part_name.to_ascii_lowercase();
        if !lower.starts_with("word/activex/") || !lower.ends_with(".xml") {
            continue;
        }
        audit.activex_controls_counted += 1;
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(e) => {
                rep.push(
                    "ACTIVEX_XML_MALFORMED",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.clone()),
                    format!("malformed ActiveX XML descriptor: {:?}", e),
                );
                continue;
            }
        };
        if doc.root.local_name() != "ocx" {
            rep.push(
                "ACTIVEX_WRONG_ROOT",
                WordConformanceTier::Warning,
                Some(part_name.clone()),
                format!("expected ax:ocx root, found <{}>", doc.root.qname),
            );
        }
    }
}

fn validate_legacy_form_field_data(ff: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let mut widget_kinds = 0usize;
    for c in ff.child_elements() {
        match c.local_name() {
            "textInput" => {
                widget_kinds += 1;
                for sub in c.child_elements() {
                    if sub.local_name() == "maxLength" {
                        if let Some(v) = sub.attr("w:val").or_else(|| sub.attr_by_local("val")) {
                            if let Ok(ml) = v.parse::<i64>() {
                                if !(0..=32_767).contains(&ml) {
                                    rep.push(
                                        "FORM_TEXTINPUT_MAXLEN_RANGE",
                                        WordConformanceTier::Warning,
                                        Some(part_name.to_string()),
                                        format!(
                                            "w:ffData textInput maxLength={} outside [0..32767]",
                                            ml
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            "checkBox" => widget_kinds += 1,
            "ddList" => {
                widget_kinds += 1;
                let entry_count = c
                    .child_elements()
                    .filter(|e| e.local_name() == "listEntry")
                    .count();
                if entry_count > 25 {
                    rep.push(
                        "FORM_DDLIST_TOO_MANY_ENTRIES",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "legacy form dropdown has {} entries exceeding ECMA-376 25-item legacy cap",
                            entry_count
                        ),
                    );
                }
            }
            "name" => {
                if let Some(nm) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if nm.chars().count() > 20 {
                        rep.push(
                            "FORM_FFDATA_NAME_TOO_LONG",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("legacy form field bookmark name '{}' exceeds 20 chars", nm),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    if widget_kinds == 0 {
        rep.push(
            "FORM_FFDATA_NO_WIDGET",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:ffData> declares neither textInput, checkBox, nor ddList",
        );
    } else if widget_kinds > 1 {
        rep.push(
            "FORM_FFDATA_MULTIPLE_WIDGETS",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<w:ffData> declares multiple conflicting legacy widget children",
        );
    }
}
