use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StoryDomain {
    PackageRoot,
    MainDocument,
    HeaderStory,
    FooterStory,
    FootnotesStory,
    EndnotesStory,
    CommentsStory,
    GlossaryDocument,
    GlossarySupport,
    ChartSubgraph,
    DiagramSubgraph,
    CustomXmlStore,
    SharedMediaOrFont,
    MetadataProps,
    OtherSupport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartSharingPolicy {
    ExclusiveSingleOwner,
    StoryLocalSupport,
    MultiOwnerSharable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartOwnershipRecord {
    pub target_part: String,
    pub domain: StoryDomain,
    pub sharing_policy: PartSharingPolicy,
    pub inbound_owners: Vec<(String, String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnershipAuditSummary {
    pub classified_parts: BTreeMap<String, PartOwnershipRecord>,
    pub exclusive_collision_parts: Vec<String>,
    pub domain_boundary_leaks: Vec<(String, String, String)>,
    pub forbidden_substory_chains: Vec<(String, String, String)>,
    pub orphan_story_parts: Vec<String>,
}

pub fn classify_story_domain(part_name: &str, rel_tails: &[String]) -> StoryDomain {
    let lower = part_name.to_ascii_lowercase();
    if lower.starts_with("word/glossary/") {
        if lower == "word/glossary/document.xml" {
            return StoryDomain::GlossaryDocument;
        }
        return StoryDomain::GlossarySupport;
    }
    if lower.starts_with("docprops/") {
        return StoryDomain::MetadataProps;
    }
    if lower.starts_with("customxml/") {
        return StoryDomain::CustomXmlStore;
    }
    if lower.starts_with("word/charts/") {
        return StoryDomain::ChartSubgraph;
    }
    if lower.starts_with("word/diagrams/") {
        return StoryDomain::DiagramSubgraph;
    }
    if lower.starts_with("word/media/") || lower.starts_with("word/fonts/") {
        return StoryDomain::SharedMediaOrFont;
    }
    for tail in rel_tails {
        match tail.as_str() {
            "officeDocument" => return StoryDomain::MainDocument,
            "header" => return StoryDomain::HeaderStory,
            "footer" => return StoryDomain::FooterStory,
            "footnotes" => return StoryDomain::FootnotesStory,
            "endnotes" => return StoryDomain::EndnotesStory,
            "comments" | "commentsExtended" | "commentsIds" | "commentsExtensible" => {
                return StoryDomain::CommentsStory;
            }
            "glossaryDocument" => return StoryDomain::GlossaryDocument,
            "chart" | "chartEx" => return StoryDomain::ChartSubgraph,
            "diagramData" | "diagramLayout" | "diagramColors" | "diagramStyle"
            | "diagramDrawing" => {
                return StoryDomain::DiagramSubgraph;
            }
            "image" | "font" | "audio" | "video" => return StoryDomain::SharedMediaOrFont,
            _ => {}
        }
    }
    if lower == "word/document.xml" {
        StoryDomain::MainDocument
    } else if lower.contains("header") && lower.ends_with(".xml") {
        StoryDomain::HeaderStory
    } else if lower.contains("footer") && lower.ends_with(".xml") {
        StoryDomain::FooterStory
    } else if lower.ends_with("footnotes.xml") {
        StoryDomain::FootnotesStory
    } else if lower.ends_with("endnotes.xml") {
        StoryDomain::EndnotesStory
    } else if lower.contains("comments") && lower.ends_with(".xml") {
        StoryDomain::CommentsStory
    } else {
        StoryDomain::OtherSupport
    }
}

pub fn sharing_policy_for_domain(domain: StoryDomain, rel_tails: &[String]) -> PartSharingPolicy {
    if domain == StoryDomain::SharedMediaOrFont {
        return PartSharingPolicy::MultiOwnerSharable;
    }
    for tail in rel_tails {
        if matches!(
            tail.as_str(),
            "image"
                | "font"
                | "theme"
                | "hyperlink"
                | "customXml"
                | "styles"
                | "numbering"
                | "fontTable"
        ) {
            return PartSharingPolicy::MultiOwnerSharable;
        }
    }
    match domain {
        StoryDomain::MainDocument
        | StoryDomain::FootnotesStory
        | StoryDomain::EndnotesStory
        | StoryDomain::CommentsStory
        | StoryDomain::GlossaryDocument
        | StoryDomain::ChartSubgraph
        | StoryDomain::DiagramSubgraph => PartSharingPolicy::ExclusiveSingleOwner,
        StoryDomain::HeaderStory | StoryDomain::FooterStory => {
            PartSharingPolicy::MultiOwnerSharable
        }
        StoryDomain::GlossarySupport => PartSharingPolicy::StoryLocalSupport,
        StoryDomain::CustomXmlStore
        | StoryDomain::MetadataProps
        | StoryDomain::OtherSupport
        | StoryDomain::PackageRoot => PartSharingPolicy::MultiOwnerSharable,
        StoryDomain::SharedMediaOrFont => PartSharingPolicy::MultiOwnerSharable,
    }
}

pub fn is_substory_forbidden_outbound_rel(owner_domain: StoryDomain, rel_tail: &str) -> bool {
    match owner_domain {
        StoryDomain::HeaderStory | StoryDomain::FooterStory => matches!(
            rel_tail,
            "header"
                | "footer"
                | "footnotes"
                | "endnotes"
                | "comments"
                | "glossaryDocument"
                | "settings"
                | "styles"
                | "numbering"
                | "webSettings"
        ),
        StoryDomain::FootnotesStory | StoryDomain::EndnotesStory => matches!(
            rel_tail,
            "header"
                | "footer"
                | "footnotes"
                | "endnotes"
                | "comments"
                | "glossaryDocument"
                | "settings"
                | "styles"
                | "numbering"
        ),
        StoryDomain::CommentsStory => matches!(
            rel_tail,
            "header"
                | "footer"
                | "footnotes"
                | "endnotes"
                | "comments"
                | "glossaryDocument"
                | "settings"
                | "styles"
                | "numbering"
        ),
        StoryDomain::ChartSubgraph | StoryDomain::DiagramSubgraph => matches!(
            rel_tail,
            "header"
                | "footer"
                | "footnotes"
                | "endnotes"
                | "comments"
                | "glossaryDocument"
                | "officeDocument"
        ),
        _ => false,
    }
}

pub fn is_cross_glossary_boundary_leak(
    owner_part: &str,
    target_part: &str,
    rel_tail: &str,
) -> bool {
    let owner_in_glossary = owner_part.starts_with("word/glossary/");
    let target_in_glossary = target_part.starts_with("word/glossary/");
    if owner_in_glossary == target_in_glossary {
        return false;
    }
    if !owner_in_glossary
        && target_in_glossary
        && rel_tail == "glossaryDocument"
        && target_part == "word/glossary/document.xml"
    {
        return false;
    }
    if owner_in_glossary && !target_in_glossary {
        if target_part.starts_with("word/media/")
            || target_part.starts_with("word/fonts/")
            || target_part.starts_with("word/theme/")
        {
            return false;
        }
        return true;
    }
    true
}

fn extract_rel_tail(rel_type: &str) -> String {
    match rel_type.rsplit('/').next() {
        Some(t) => t.to_string(),
        None => rel_type.to_string(),
    }
}

fn owner_part_from_rels_path(rels_path: &str) -> Option<String> {
    if rels_path == "_rels/.rels" {
        return Some(String::new());
    }
    let suffix = ".rels";
    if !rels_path.ends_with(suffix) {
        return None;
    }
    let without_ext = &rels_path[..rels_path.len() - suffix.len()];
    if let Some(pos) = without_ext.rfind("/_rels/") {
        let dir = &without_ext[..pos];
        let base = &without_ext[pos + 7..];
        return Some(format!("{}/{}", dir, base));
    }
    if let Some(rest) = without_ext.strip_prefix("_rels/") {
        return Some(rest.to_string());
    }
    None
}

pub fn audit_package_part_ownership(
    pkg: &OpcPackage,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> OwnershipAuditSummary {
    let mut summary = OwnershipAuditSummary::default();
    let mut inbound_by_target: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();

    for (rels_path, rel_set) in &pkg.rels {
        let owner_part = match owner_part_from_rels_path(rels_path) {
            Some(op) => op,
            None => continue,
        };
        if !owner_part.is_empty() && !pkg.entries.contains_key(&owner_part) {
            rep.push(
                "OWNERSHIP_ORPHAN_RELS_FILE",
                WordConformanceTier::Warning,
                Some(rels_path.clone()),
                format!(
                    "relationship part '{}' has no owning source part '{}'",
                    rels_path, owner_part
                ),
            );
            continue;
        }
        let base_dir = if owner_part.is_empty() {
            String::new()
        } else {
            base_dir_for_part(&owner_part)
        };
        for rel in rel_set.by_id.values() {
            if rel.is_external {
                continue;
            }
            let tail = extract_rel_tail(&rel.rel_type);
            if let Some(resolved) = rel_set.resolve_target_for_id(&base_dir, &rel.id.0) {
                inbound_by_target.entry(resolved).or_default().push((
                    owner_part.clone(),
                    rel.id.0.clone(),
                    tail,
                ));
            }
        }
    }

    for part_name in pkg.entries.keys() {
        if part_name == "[Content_Types].xml" || part_name.ends_with(".rels") {
            continue;
        }
        let inbound = inbound_by_target.remove(part_name).unwrap_or_default();
        let tails: Vec<String> = inbound.iter().map(|(_, _, t)| t.clone()).collect();
        let domain = classify_story_domain(part_name, &tails);
        let policy = sharing_policy_for_domain(domain, &tails);

        if inbound.is_empty()
            && matches!(
                domain,
                StoryDomain::HeaderStory
                    | StoryDomain::FooterStory
                    | StoryDomain::FootnotesStory
                    | StoryDomain::EndnotesStory
                    | StoryDomain::CommentsStory
                    | StoryDomain::ChartSubgraph
                    | StoryDomain::DiagramSubgraph
            )
        {
            summary.orphan_story_parts.push(part_name.clone());
            if strict_mode {
                rep.push(
                    "OWNERSHIP_UNREFERENCED_STORY_PART",
                    WordConformanceTier::Warning,
                    Some(part_name.clone()),
                    format!(
                        "story/subgraph part '{}' has no inbound relationship",
                        part_name
                    ),
                );
            }
        }

        if policy == PartSharingPolicy::ExclusiveSingleOwner {
            let distinct_owners: BTreeSet<&str> =
                inbound.iter().map(|(o, _, _)| o.as_str()).collect();
            if distinct_owners.len() > 1 {
                summary.exclusive_collision_parts.push(part_name.clone());
                rep.push(
                    "OWNERSHIP_EXCLUSIVE_MULTI_OWNER",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.clone()),
                    format!(
                        "exclusive part '{}' is claimed by {} distinct owning parts",
                        part_name,
                        distinct_owners.len()
                    ),
                );
            }
        }

        summary.classified_parts.insert(
            part_name.clone(),
            PartOwnershipRecord {
                target_part: part_name.clone(),
                domain,
                sharing_policy: policy,
                inbound_owners: inbound,
            },
        );
    }

    let snapshot_domains: BTreeMap<String, StoryDomain> = summary
        .classified_parts
        .iter()
        .map(|(k, v)| (k.clone(), v.domain))
        .collect();

    for rec in summary.classified_parts.values() {
        for (owner, rid, tail) in &rec.inbound_owners {
            if owner.is_empty() {
                continue;
            }
            let owner_dom = snapshot_domains
                .get(owner)
                .copied()
                .unwrap_or(StoryDomain::OtherSupport);

            if is_substory_forbidden_outbound_rel(owner_dom, tail) {
                summary.forbidden_substory_chains.push((
                    owner.clone(),
                    rec.target_part.clone(),
                    tail.clone(),
                ));
                rep.push(
                    "OWNERSHIP_FORBIDDEN_SUBSTORY_REL",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(rels_path_for_part(owner)),
                    format!(
                        "sub-story '{}' ({:?}) cannot own '{}' relationship ({}) to '{}'",
                        owner, owner_dom, tail, rid, rec.target_part
                    ),
                );
            }

            if is_cross_glossary_boundary_leak(owner, &rec.target_part, tail) {
                summary.domain_boundary_leaks.push((
                    owner.clone(),
                    rec.target_part.clone(),
                    tail.clone(),
                ));
                let tier = if strict_mode {
                    WordConformanceTier::EditRefusedCorrupt
                } else {
                    WordConformanceTier::ContentLoss
                };
                rep.push(
                    "OWNERSHIP_GLOSSARY_BOUNDARY_LEAK",
                    tier,
                    Some(rels_path_for_part(owner)),
                    format!(
                        "relationship {} ('{}') crosses main/glossary isolation boundary: '{}' -> '{}'",
                        rid, tail, owner, rec.target_part
                    ),
                );
            }
        }
    }

    summary
}
