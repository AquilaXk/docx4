use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::prop_constraints::is_valid_braced_guid;
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlossaryAuditSummary {
    pub has_glossary_document: bool,
    pub doc_parts_count: usize,
    pub unique_guids_count: usize,
    pub gallery_categories: BTreeSet<String>,
    pub glossary_styles_present: bool,
    pub glossary_numbering_present: bool,
    pub glossary_font_table_present: bool,
}

pub fn validate_package_glossary_isolation(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> GlossaryAuditSummary {
    let mut summary = GlossaryAuditSummary::default();
    let glossary_main = "word/glossary/document.xml";
    let gl_bytes = match pkg.part_bytes(glossary_main) {
        Some(b) => {
            summary.has_glossary_document = true;
            b
        }
        None => {
            check_stray_glossary_subparts_without_root(pkg, rep);
            return summary;
        }
    };

    summary.glossary_styles_present = pkg.entries.contains_key("word/glossary/styles.xml");
    summary.glossary_numbering_present = pkg.entries.contains_key("word/glossary/numbering.xml");
    summary.glossary_font_table_present = pkg.entries.contains_key("word/glossary/fontTable.xml");

    verify_main_to_glossary_relationship(pkg, strict_mode, rep);
    verify_glossary_rels_confinement(pkg, strict_mode, rep);

    let doc = match docx4_xml::parse_xml_bytes(gl_bytes, xml_limits) {
        Ok(d) => d,
        Err(e) => {
            rep.push(
                "GLOSSARY_XML_MALFORMED",
                WordConformanceTier::OpenRefusedFatal,
                Some(glossary_main.to_string()),
                format!("malformed word/glossary/document.xml: {:?}", e),
            );
            return summary;
        }
    };

    if doc.root.local_name() != "glossaryDocument" {
        rep.push(
            "GLOSSARY_WRONG_ROOT_ELEMENT",
            WordConformanceTier::EditRefusedCorrupt,
            Some(glossary_main.to_string()),
            format!(
                "expected <w:glossaryDocument> root, found <{}>",
                doc.root.qname
            ),
        );
        return summary;
    }

    let glossary_style_ids = collect_glossary_style_ids(pkg, xml_limits);
    let glossary_num_ids = collect_glossary_num_ids(pkg, xml_limits);
    let glossary_rel_ids = collect_glossary_rel_ids(pkg);

    let mut seen_guids = BTreeSet::new();
    for child in doc.root.child_elements() {
        if child.local_name() == "docParts" {
            for dp in child.child_elements() {
                if dp.local_name() != "docPart" {
                    rep.push(
                        "GLOSSARY_UNEXPECTED_DOCPARTS_CHILD",
                        WordConformanceTier::Warning,
                        Some(glossary_main.to_string()),
                        format!("unexpected child <{}> inside <w:docParts>", dp.qname),
                    );
                    continue;
                }
                summary.doc_parts_count += 1;
                audit_single_doc_part(
                    dp,
                    glossary_main,
                    &mut seen_guids,
                    &mut summary.gallery_categories,
                    &glossary_style_ids,
                    &glossary_num_ids,
                    &glossary_rel_ids,
                    strict_mode,
                    rep,
                );
            }
        }
    }
    summary.unique_guids_count = seen_guids.len();
    summary
}

fn check_stray_glossary_subparts_without_root(pkg: &OpcPackage, rep: &mut ValidationReport) {
    for name in pkg.entries.keys() {
        if name.starts_with("word/glossary/") && !name.ends_with(".rels") {
            rep.push(
                "GLOSSARY_ORPHAN_SUBPART",
                WordConformanceTier::Warning,
                Some(name.clone()),
                "glossary support part exists without word/glossary/document.xml",
            );
        }
    }
}

fn verify_main_to_glossary_relationship(
    pkg: &OpcPackage,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let doc_rels_path = rels_path_for_part("word/document.xml");
    let has_rel = pkg
        .rels
        .get(&doc_rels_path)
        .map(|rs| {
            rs.by_id
                .values()
                .any(|r| r.rel_type.ends_with("/glossaryDocument"))
        })
        .unwrap_or(false);

    if !has_rel && strict_mode {
        rep.push(
            "GLOSSARY_UNLINKED_FROM_MAIN",
            WordConformanceTier::Warning,
            Some("word/glossary/document.xml".to_string()),
            "word/glossary/document.xml present without glossaryDocument relationship from word/document.xml",
        );
    }

    if let Some(ct) = &pkg.content_types {
        let mime = ct.mime_for_part("word/glossary/document.xml").unwrap_or("");
        if !mime.contains("wordprocessingml.document.glossary+xml") {
            rep.push(
                "GLOSSARY_CONTENT_TYPE_MISMATCH",
                WordConformanceTier::EditRefusedCorrupt,
                Some("word/glossary/document.xml".to_string()),
                format!("invalid ContentType '{}' for glossaryDocument", mime),
            );
        }
    }
}

fn verify_glossary_rels_confinement(
    pkg: &OpcPackage,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let gl_rels_path = "word/glossary/_rels/document.xml.rels";
    let rel_set = match pkg.rels.get(gl_rels_path) {
        Some(r) => r,
        None => return,
    };
    let base_dir = base_dir_for_part("word/glossary/document.xml");
    for rel in rel_set.by_id.values() {
        if rel.is_external {
            continue;
        }
        let tail = rel.rel_type.rsplit('/').next().unwrap_or("");
        if matches!(
            tail,
            "header" | "footer" | "footnotes" | "endnotes" | "comments" | "officeDocument"
        ) {
            rep.push(
                "GLOSSARY_FORBIDDEN_STORY_REL",
                WordConformanceTier::EditRefusedCorrupt,
                Some(gl_rels_path.to_string()),
                format!(
                    "glossaryDocument cannot own '{}' relationship ({})",
                    tail, rel.id.0
                ),
            );
        }
        if let Some(target) = rel_set.resolve_target_for_id(&base_dir, &rel.id.0) {
            if !pkg.entries.contains_key(&target) {
                rep.push(
                    "GLOSSARY_DANGLING_REL_TARGET",
                    WordConformanceTier::ContentLoss,
                    Some(gl_rels_path.to_string()),
                    format!(
                        "glossary relationship {} points to missing part '{}'",
                        rel.id.0, target
                    ),
                );
            } else if matches!(
                tail,
                "styles" | "numbering" | "settings" | "webSettings" | "fontTable"
            ) && !target.starts_with("word/glossary/")
            {
                rep.push(
                    "GLOSSARY_SHARES_MAIN_SUPPORT_PART",
                    if strict_mode {
                        WordConformanceTier::EditRefusedCorrupt
                    } else {
                        WordConformanceTier::ContentLoss
                    },
                    Some(gl_rels_path.to_string()),
                    format!(
                        "glossary '{}' relationship {} points to main part '{}' instead of word/glossary/*",
                        tail, rel.id.0, target
                    ),
                );
            }
        }
    }
}

fn collect_glossary_style_ids(pkg: &OpcPackage, limits: &XmlLimits) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    if let Some(bytes) = pkg.part_bytes("word/glossary/styles.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(bytes, limits) {
            for st in doc
                .root
                .child_elements()
                .filter(|c| c.local_name() == "style")
            {
                if let Some(sid) = st.attr("w:styleId").or_else(|| st.attr_by_local("styleId")) {
                    ids.insert(sid.to_string());
                }
            }
        }
    }
    ids
}

fn collect_glossary_num_ids(pkg: &OpcPackage, limits: &XmlLimits) -> BTreeSet<i32> {
    let mut ids = BTreeSet::new();
    if let Some(bytes) = pkg.part_bytes("word/glossary/numbering.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(bytes, limits) {
            for num in doc
                .root
                .child_elements()
                .filter(|c| c.local_name() == "num")
            {
                if let Some(raw) = num.attr("w:numId").or_else(|| num.attr_by_local("numId")) {
                    if let Ok(n) = raw.parse::<i32>() {
                        ids.insert(n);
                    }
                }
            }
        }
    }
    ids
}

fn collect_glossary_rel_ids(pkg: &OpcPackage) -> BTreeSet<String> {
    pkg.rels
        .get("word/glossary/_rels/document.xml.rels")
        .map(|rs| rs.by_id.keys().map(|k| k.0.clone()).collect())
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn audit_single_doc_part(
    dp: &XmlElement,
    part_name: &str,
    seen_guids: &mut BTreeSet<String>,
    categories: &mut BTreeSet<String>,
    glossary_styles: &BTreeSet<String>,
    glossary_nums: &BTreeSet<i32>,
    glossary_rels: &BTreeSet<String>,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let mut has_pr = false;
    let mut has_body = false;

    for child in dp.child_elements() {
        match child.local_name() {
            "docPartPr" => {
                has_pr = true;
                let mut has_name = false;
                for pr_c in child.child_elements() {
                    match pr_c.local_name() {
                        "name" => {
                            if let Some(v) =
                                pr_c.attr("w:val").or_else(|| pr_c.attr_by_local("val"))
                            {
                                if !v.trim().is_empty() {
                                    has_name = true;
                                }
                            }
                        }
                        "guid" => {
                            if let Some(g) =
                                pr_c.attr("w:val").or_else(|| pr_c.attr_by_local("val"))
                            {
                                if !is_valid_braced_guid(g) {
                                    rep.push(
                                        "GLOSSARY_INVALID_GUID",
                                        WordConformanceTier::Warning,
                                        Some(part_name.to_string()),
                                        format!("malformed docPart GUID '{}'", g),
                                    );
                                } else {
                                    let upper = g.to_ascii_uppercase();
                                    if !seen_guids.insert(upper) {
                                        rep.push(
                                            "GLOSSARY_DUPLICATE_GUID",
                                            WordConformanceTier::Warning,
                                            Some(part_name.to_string()),
                                            format!("duplicate docPart GUID '{}'", g),
                                        );
                                    }
                                }
                            }
                        }
                        "category" => {
                            for cat_c in pr_c.child_elements() {
                                if cat_c.local_name() == "gallery" {
                                    if let Some(gv) =
                                        cat_c.attr("w:val").or_else(|| cat_c.attr_by_local("val"))
                                    {
                                        categories.insert(gv.to_string());
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if !has_name && strict_mode {
                    rep.push(
                        "GLOSSARY_DOCPART_MISSING_NAME",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:docPartPr> missing non-empty <w:name w:val='...'>",
                    );
                }
            }
            "docPartBody" => {
                has_body = true;
                audit_doc_part_body_tree(
                    child,
                    part_name,
                    glossary_styles,
                    glossary_nums,
                    glossary_rels,
                    strict_mode,
                    rep,
                );
            }
            _ => {}
        }
    }

    if !has_pr || !has_body {
        rep.push(
            "GLOSSARY_INCOMPLETE_DOCPART",
            if strict_mode {
                WordConformanceTier::EditRefusedCorrupt
            } else {
                WordConformanceTier::Warning
            },
            Some(part_name.to_string()),
            "<w:docPart> requires both <w:docPartPr> and <w:docPartBody>",
        );
    }
}

fn audit_doc_part_body_tree(
    body_el: &XmlElement,
    part_name: &str,
    glossary_styles: &BTreeSet<String>,
    glossary_nums: &BTreeSet<i32>,
    glossary_rels: &BTreeSet<String>,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![body_el];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "pStyle" | "rStyle" | "tblStyle" => {
                if !glossary_styles.is_empty() {
                    if let Some(sid) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
                        if !glossary_styles.contains(sid) {
                            rep.push(
                                "GLOSSARY_UNKNOWN_LOCAL_STYLE",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("glossary docPartBody references style '{}' absent from word/glossary/styles.xml", sid),
                            );
                        }
                    }
                }
            }
            "numId" => {
                if let Some(raw) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
                    if let Ok(nid) = raw.parse::<i32>() {
                        if nid > 0 && !glossary_nums.contains(&nid) {
                            rep.push(
                                "GLOSSARY_UNKNOWN_LOCAL_NUMID",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("glossary docPartBody references numId={} absent from word/glossary/numbering.xml", nid),
                            );
                        }
                    }
                }
            }
            "blip" => {
                if let Some(rid) = el.attr("r:embed").or_else(|| el.attr_by_local("embed")) {
                    if !glossary_rels.contains(rid) {
                        rep.push(
                            "GLOSSARY_DANGLING_BLIP_RID",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("glossary <a:blip> references r:embed='{}' missing from glossary .rels", rid),
                        );
                    }
                }
            }
            "hyperlink" => {
                if let Some(rid) = el.attr("r:id").or_else(|| el.attr_by_local("id")) {
                    if !glossary_rels.contains(rid) {
                        rep.push(
                            "GLOSSARY_DANGLING_HYPERLINK_RID",
                            if strict_mode {
                                WordConformanceTier::EditRefusedCorrupt
                            } else {
                                WordConformanceTier::ContentLoss
                            },
                            Some(part_name.to_string()),
                            format!("glossary <w:hyperlink> references r:id='{}' missing from glossary .rels", rid),
                        );
                    }
                }
            }
            "sectPr" => {
                rep.push(
                    "GLOSSARY_SECTPR_IN_DOCPART",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "<w:sectPr> inside glossary <w:docPartBody>",
                );
            }
            _ => {}
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}
