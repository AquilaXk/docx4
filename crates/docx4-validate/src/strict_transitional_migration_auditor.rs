use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrictMigrationReadiness {
    pub ready_for_lossless_strict_export: bool,
    pub transitional_rel_uris_to_rewrite: usize,
    pub directional_jc_ind_to_rewrite: usize,
    pub on_off_booleans_to_normalize: usize,
    pub pct_widths_needing_percent_sign: usize,
    pub unconvertible_vml_or_ole_blocks: usize,
    pub legacy_compat_flags_to_upgrade: usize,
}

pub fn audit_strict_migration_readiness(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> StrictMigrationReadiness {
    let mut readiness = StrictMigrationReadiness::default();

    for rel_set in pkg.rels.values() {
        for r in rel_set.by_id.values() {
            if r.rel_type
                .starts_with("http://schemas.openxmlformats.org/officeDocument/2006/relationships/")
            {
                readiness.transitional_rel_uris_to_rewrite += 1;
            }
        }
    }

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        scan_tree_for_strict_migration(&doc.root, &mut readiness);
    }

    readiness.ready_for_lossless_strict_export = readiness.unconvertible_vml_or_ole_blocks == 0;
    if !readiness.ready_for_lossless_strict_export {
        let _ = rep;
        let _ = WordConformanceTier::Warning;
    }

    readiness
}

fn scan_tree_for_strict_migration(el: &XmlElement, r: &mut StrictMigrationReadiness) {
    let pfx = el.prefix();
    let loc = el.local_name();

    if matches!(pfx, "v" | "o") || matches!(loc, "pict" | "object") {
        r.unconvertible_vml_or_ole_blocks += 1;
    }
    if loc == "jc" {
        if let Some(v) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
            if matches!(v, "left" | "right") {
                r.directional_jc_ind_to_rewrite += 1;
            }
        }
    }
    if loc == "ind"
        && (el.attr("w:left").is_some()
            || el.attr("w:right").is_some()
            || el.attr("w:leftChars").is_some()
            || el.attr("w:rightChars").is_some())
    {
        r.directional_jc_ind_to_rewrite += 1;
    }
    if loc == "compatSetting"
        && el.attr("w:name") == Some("compatibilityMode")
        && el.attr("w:val").map(|v| v != "15").unwrap_or(false)
    {
        r.legacy_compat_flags_to_upgrade += 1;
    }

    for (ak, av) in &el.attrs {
        if matches!(av.as_str(), "on" | "off") {
            r.on_off_booleans_to_normalize += 1;
        }
        if (ak == "w:type" || ak == "type") && av == "pct" {
            if let Some(w) = el.attr("w:w").or_else(|| el.attr_by_local("w")) {
                if !w.ends_with('%') {
                    r.pct_widths_needing_percent_sign += 1;
                }
            }
        }
    }

    for c in el.child_elements() {
        if c.qname != "mc:Fallback" {
            scan_tree_for_strict_migration(c, r);
        }
    }
}
