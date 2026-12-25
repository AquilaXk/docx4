use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkupCompatAudit {
    pub ignorable_declarations: usize,
    pub must_understand_declarations: usize,
    pub process_content_declarations: usize,
    pub alternate_content_blocks: usize,
    pub choice_branches: usize,
    pub fallback_branches: usize,
    pub undeclared_prefix_references: usize,
}

const SUPPORTED_WORD_MC_PREFIXES: &[&str] = &[
    "w", "w14", "w15", "w16", "w16cex", "w16cid", "w16cur", "w16sdtdh", "w16se", "wp", "wp14",
    "wp15", "wps", "wpg", "wpc", "wpi", "wne", "a", "a14", "a15", "a16", "asvg", "pic", "c", "c14",
    "c15", "c16", "cx", "dgm", "dsp", "m", "mc", "r", "v", "o", "w10", "am3d",
];

pub fn validate_markup_compatibility_rules(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> MarkupCompatAudit {
    let mut audit = MarkupCompatAudit::default();

    for (part_name, payload) in &pkg.entries {
        if part_name == "[Content_Types].xml"
            || part_name.ends_with(".rels")
            || !part_name.ends_with(".xml")
        {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let initial_prefixes = BTreeSet::new();
        walk_mc_scope(
            &doc.root,
            &initial_prefixes,
            part_name,
            strict_mode,
            &mut audit,
            rep,
        );
    }

    audit
}

fn walk_mc_scope(
    el: &XmlElement,
    inherited_prefixes: &BTreeSet<String>,
    part_name: &str,
    strict_mode: bool,
    audit: &mut MarkupCompatAudit,
    rep: &mut ValidationReport,
) {
    let mut in_scope = inherited_prefixes.clone();
    in_scope.insert("xml".to_string());
    for (ak, _) in &el.attrs {
        if let Some(pfx) = ak.strip_prefix("xmlns:") {
            in_scope.insert(pfx.to_string());
        }
    }

    if let Some(ign) = el.attr("mc:Ignorable") {
        audit.ignorable_declarations += 1;
        verify_prefix_whitespace_list(ign, "mc:Ignorable", &in_scope, part_name, audit, rep);
    }

    if let Some(mu) = el.attr("mc:MustUnderstand") {
        audit.must_understand_declarations += 1;
        verify_prefix_whitespace_list(mu, "mc:MustUnderstand", &in_scope, part_name, audit, rep);
        for pfx in mu.split_whitespace() {
            if !SUPPORTED_WORD_MC_PREFIXES.contains(&pfx) {
                rep.push(
                    "MC_MUST_UNDERSTAND_UNSUPPORTED",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.to_string()),
                    format!(
                        "mc:MustUnderstand requires unsupported namespace prefix '{}'",
                        pfx
                    ),
                );
            }
        }
    }

    for attr_name in [
        "mc:ProcessContent",
        "mc:PreserveElements",
        "mc:PreserveAttributes",
    ] {
        if let Some(qlist) = el.attr(attr_name) {
            if attr_name == "mc:ProcessContent" {
                audit.process_content_declarations += 1;
            }
            for token in qlist.split_whitespace() {
                if let Some((pfx, local)) = token.split_once(':') {
                    if !in_scope.contains(pfx) {
                        audit.undeclared_prefix_references += 1;
                        rep.push(
                            "MC_QNAME_UNDECLARED_PREFIX",
                            WordConformanceTier::OpenRefusedFatal,
                            Some(part_name.to_string()),
                            format!(
                                "{} token '{}' uses undeclared prefix '{}'",
                                attr_name, token, pfx
                            ),
                        );
                    }
                    if local.is_empty() {
                        rep.push(
                            "MC_QNAME_EMPTY_LOCAL",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("{} token '{}' has empty local name", attr_name, token),
                        );
                    }
                } else {
                    rep.push(
                        "MC_QNAME_MISSING_PREFIX",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "{} token '{}' must be prefixed QName or pfx:*",
                            attr_name, token
                        ),
                    );
                }
            }
        }
    }

    if el.qname == "mc:AlternateContent" || el.local_name() == "AlternateContent" {
        audit.alternate_content_blocks += 1;
        validate_alternate_content_block(el, &in_scope, part_name, strict_mode, audit, rep);
    }

    for c in el.child_elements() {
        walk_mc_scope(c, &in_scope, part_name, strict_mode, audit, rep);
    }
}

fn verify_prefix_whitespace_list(
    raw: &str,
    attr_label: &str,
    in_scope: &BTreeSet<String>,
    part_name: &str,
    audit: &mut MarkupCompatAudit,
    rep: &mut ValidationReport,
) {
    for pfx in raw.split_whitespace() {
        if !in_scope.contains(pfx) {
            audit.undeclared_prefix_references += 1;
            rep.push(
                "MC_PREFIX_NOT_IN_SCOPE",
                WordConformanceTier::OpenRefusedFatal,
                Some(part_name.to_string()),
                format!(
                    "{} references undeclared xmlns prefix '{}'",
                    attr_label, pfx
                ),
            );
        }
    }
}

fn validate_alternate_content_block(
    ac_el: &XmlElement,
    parent_prefixes: &BTreeSet<String>,
    part_name: &str,
    strict_mode: bool,
    audit: &mut MarkupCompatAudit,
    rep: &mut ValidationReport,
) {
    if !ac_el.attrs.iter().all(|(k, _)| k.starts_with("xmlns")) && strict_mode {
        rep.push(
            "MC_ALTCONTENT_ILLEGAL_ATTR",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "ISO/IEC 29500-3 forbids non-xmlns attributes on <mc:AlternateContent>",
        );
    }

    let mut choice_cnt = 0usize;
    let mut fallback_cnt = 0usize;
    let mut seen_fallback = false;

    for child in ac_el.child_elements() {
        let mut child_scope = parent_prefixes.clone();
        for (ak, _) in &child.attrs {
            if let Some(pfx) = ak.strip_prefix("xmlns:") {
                child_scope.insert(pfx.to_string());
            }
        }

        match child.local_name() {
            "Choice" => {
                choice_cnt += 1;
                audit.choice_branches += 1;
                if seen_fallback {
                    rep.push(
                        "MC_CHOICE_AFTER_FALLBACK",
                        WordConformanceTier::OpenRefusedFatal,
                        Some(part_name.to_string()),
                        "<mc:Choice> cannot appear after <mc:Fallback>",
                    );
                }
                match child.attr("Requires") {
                    Some(req) if !req.trim().is_empty() => {
                        verify_prefix_whitespace_list(
                            req,
                            "mc:Choice@Requires",
                            &child_scope,
                            part_name,
                            audit,
                            rep,
                        );
                    }
                    _ => {
                        rep.push(
                            "MC_CHOICE_MISSING_REQUIRES",
                            WordConformanceTier::OpenRefusedFatal,
                            Some(part_name.to_string()),
                            "<mc:Choice> requires non-empty Requires attribute",
                        );
                    }
                }
            }
            "Fallback" => {
                fallback_cnt += 1;
                audit.fallback_branches += 1;
                seen_fallback = true;
                if fallback_cnt > 1 {
                    rep.push(
                        "MC_MULTIPLE_FALLBACKS",
                        WordConformanceTier::OpenRefusedFatal,
                        Some(part_name.to_string()),
                        "<mc:AlternateContent> contains more than one <mc:Fallback>",
                    );
                }
            }
            other => {
                rep.push(
                    "MC_ALTCONTENT_UNEXPECTED_CHILD",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.to_string()),
                    format!(
                        "illegal child <{}> directly inside <mc:AlternateContent>",
                        other
                    ),
                );
            }
        }
    }

    if choice_cnt == 0 {
        rep.push(
            "MC_ALTCONTENT_NO_CHOICE",
            WordConformanceTier::OpenRefusedFatal,
            Some(part_name.to_string()),
            "<mc:AlternateContent> requires at least one <mc:Choice> branch",
        );
    }
}
