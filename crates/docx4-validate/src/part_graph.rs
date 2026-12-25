// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::{ContentTypesManifest, OpcPackage};
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PartRole {
    PackageRoot,
    MainDocument,
    GlossaryDocument,
    Styles,
    Numbering,
    Settings,
    WebSettings,
    FontTable,
    Footnotes,
    Endnotes,
    Comments,
    CommentsExtended,
    Header,
    Footer,
    Theme,
    Chart,
    DiagramData,
    DiagramLayout,
    DiagramStyle,
    DiagramColors,
    CustomXml,
    CustomXmlProps,
    CoreProps,
    ExtendedProps,
    CustomProps,
    ImageMedia,
    EmbeddedFont,
    EmbeddedPackage,
    VbaProject,
    AltChunk,
    SubDocument,
    OtherPart,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartEdge {
    pub source_part: String,
    pub rel_id: String,
    pub rel_type_tail: String,
    pub target_part: String,
    pub is_external: bool,
}

#[derive(Debug, Clone)]
pub struct PartGraph {
    pub main_document: Option<String>,
    pub roles: BTreeMap<String, PartRole>,
    pub edges: Vec<PartEdge>,
    pub incoming_owners: BTreeMap<String, BTreeSet<String>>,
    pub reachable_parts: BTreeSet<String>,
    pub orphan_parts: BTreeSet<String>,
    pub cycle_paths: Vec<Vec<String>>,
}

pub fn rels_path_for_part(part: &str) -> String {
    if part.is_empty() {
        return "_rels/.rels".to_string();
    }
    match part.rfind('/') {
        Some(i) => format!("{}/_rels/{}.rels", &part[..i], &part[i + 1..]),
        None => format!("_rels/{}.rels", part),
    }
}

pub fn base_dir_for_part(part: &str) -> String {
    match part.rfind('/') {
        Some(i) => part[..i].to_string(),
        None => String::new(),
    }
}

pub fn classify_rel_tail(rel_type: &str) -> &str {
    match rel_type.rfind('/') {
        Some(i) => &rel_type[i + 1..],
        None => rel_type,
    }
}

pub fn role_from_rel_tail(tail: &str) -> PartRole {
    match tail {
        "officeDocument" => PartRole::MainDocument,
        "glossaryDocument" => PartRole::GlossaryDocument,
        "styles" | "stylesWithEffects" => PartRole::Styles,
        "numbering" => PartRole::Numbering,
        "settings" => PartRole::Settings,
        "webSettings" => PartRole::WebSettings,
        "fontTable" => PartRole::FontTable,
        "footnotes" => PartRole::Footnotes,
        "endnotes" => PartRole::Endnotes,
        "comments" => PartRole::Comments,
        "commentsExtended" => PartRole::CommentsExtended,
        "header" => PartRole::Header,
        "footer" => PartRole::Footer,
        "theme" => PartRole::Theme,
        "chart" => PartRole::Chart,
        "diagramData" => PartRole::DiagramData,
        "diagramLayout" => PartRole::DiagramLayout,
        "diagramQuickStyle" => PartRole::DiagramStyle,
        "diagramColors" => PartRole::DiagramColors,
        "customXml" => PartRole::CustomXml,
        "customXmlProps" => PartRole::CustomXmlProps,
        "core-properties" => PartRole::CoreProps,
        "extended-properties" => PartRole::ExtendedProps,
        "custom-properties" => PartRole::CustomProps,
        "image" | "hdphoto" | "svgBlip" => PartRole::ImageMedia,
        "font" => PartRole::EmbeddedFont,
        "package" | "oleObject" => PartRole::EmbeddedPackage,
        "vbaProject" => PartRole::VbaProject,
        "aFChunk" => PartRole::AltChunk,
        "subDocument" => PartRole::SubDocument,
        _ => PartRole::OtherPart,
    }
}

pub(crate) fn expected_mime_substring_for_role(role: PartRole) -> Option<&'static str> {
    match role {
        PartRole::MainDocument => Some("wordprocessingml.document.main+xml"),
        PartRole::GlossaryDocument => Some("wordprocessingml.glossary+xml"),
        PartRole::Styles => Some("wordprocessingml.styles+xml"),
        PartRole::Numbering => Some("wordprocessingml.numbering+xml"),
        PartRole::Settings => Some("wordprocessingml.settings+xml"),
        PartRole::WebSettings => Some("wordprocessingml.webSettings+xml"),
        PartRole::FontTable => Some("wordprocessingml.fontTable+xml"),
        PartRole::Footnotes => Some("wordprocessingml.footnotes+xml"),
        PartRole::Endnotes => Some("wordprocessingml.endnotes+xml"),
        PartRole::Comments => Some("wordprocessingml.comments+xml"),
        PartRole::CommentsExtended => Some("wordprocessingml.commentsExtended+xml"),
        PartRole::Header => Some("wordprocessingml.header+xml"),
        PartRole::Footer => Some("wordprocessingml.footer+xml"),
        PartRole::Theme => Some("drawingml.theme+xml"),
        PartRole::Chart => Some("drawingml.chart+xml"),
        PartRole::DiagramData => Some("drawingml.diagramData+xml"),
        PartRole::DiagramLayout => Some("drawingml.diagramLayout+xml"),
        PartRole::DiagramStyle => Some("drawingml.diagramStyle+xml"),
        PartRole::DiagramColors => Some("drawingml.diagramColors+xml"),
        _ => None,
    }
}

pub(crate) fn build_and_audit_part_graph(
    pkg: &OpcPackage,
    ct: &ContentTypesManifest,
    emit_findings: bool,
    rep: &mut ValidationReport,
) -> PartGraph {
    let mut roles = BTreeMap::new();
    let mut edges = Vec::new();
    let mut incoming_owners: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut reachable_parts = BTreeSet::new();
    let mut main_document = None;

    let mut bfs = VecDeque::new();
    bfs.push_back(String::new());

    let mut visited_sources = BTreeSet::new();
    while let Some(src) = bfs.pop_front() {
        if !visited_sources.insert(src.clone()) {
            continue;
        }
        let rels_name = rels_path_for_part(&src);
        let base_dir = base_dir_for_part(&src);
        let store = match pkg.rels.get(&rels_name) {
            Some(s) => s,
            None => continue,
        };

        for rel in store.by_id.values() {
            let tail = classify_rel_tail(&rel.rel_type).to_string();
            if rel.is_external {
                edges.push(PartEdge {
                    source_part: src.clone(),
                    rel_id: rel.id.0.clone(),
                    rel_type_tail: tail,
                    target_part: rel.target.clone(),
                    is_external: true,
                });
                continue;
            }
            match store.resolve_target_for_id(&base_dir, &rel.id.0) {
                Some(tp) => {
                    let role = role_from_rel_tail(&tail);
                    if src.is_empty() && role == PartRole::MainDocument {
                        main_document = Some(tp.clone());
                    }
                    edges.push(PartEdge {
                        source_part: src.clone(),
                        rel_id: rel.id.0.clone(),
                        rel_type_tail: tail.clone(),
                        target_part: tp.clone(),
                        is_external: false,
                    });
                    if pkg.entries.contains_key(&tp) {
                        roles.entry(tp.clone()).or_insert(role);
                        incoming_owners
                            .entry(tp.clone())
                            .or_default()
                            .insert(src.clone());
                        if reachable_parts.insert(tp.clone()) {
                            bfs.push_back(tp.clone());
                        }
                        if emit_findings {
                            check_owner_eligibility(&src, role, &tp, &rels_name, rep);
                            check_role_mime(role, &tp, ct, &rel.rel_type, rep);
                        }
                    } else if emit_findings && !src.is_empty() {
                        rep.push(
                            "REL_DANGLING_TARGET",
                            WordConformanceTier::ContentLoss,
                            Some(rels_name.clone()),
                            format!("relationship {} targets missing part {}", rel.id.0, tp),
                        );
                    }
                }
                None => {
                    if emit_findings {
                        rep.push(
                            "REL_INVALID_TARGET",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(rels_name.clone()),
                            format!("invalid relationship target '{}'", rel.target),
                        );
                    }
                }
            }
        }
    }

    let mut orphan_parts = BTreeSet::new();
    for name in pkg.entries.keys() {
        if name == "[Content_Types].xml" || name.ends_with(".rels") {
            continue;
        }
        if !reachable_parts.contains(name) {
            orphan_parts.insert(name.clone());
        }
    }

    let cycle_paths = detect_part_cycles(&edges);
    if emit_findings {
        for cyc in &cycle_paths {
            rep.push(
                "OPC_PART_GRAPH_CYCLE",
                WordConformanceTier::EditRefusedCorrupt,
                cyc.first().cloned(),
                format!("relationship cycle detected: {}", cyc.join(" -> ")),
            );
        }
        audit_story_local_rel_isolation(pkg, &roles, rep);
    }

    PartGraph {
        main_document,
        roles,
        edges,
        incoming_owners,
        reachable_parts,
        orphan_parts,
        cycle_paths,
    }
}

fn check_owner_eligibility(
    src: &str,
    role: PartRole,
    target: &str,
    rels_name: &str,
    rep: &mut ValidationReport,
) {
    let invalid_owner = match role {
        PartRole::Footnotes | PartRole::Endnotes | PartRole::Comments => {
            src.is_empty() || src.contains("header") || src.contains("footer")
        }
        PartRole::MainDocument => !src.is_empty(),
        _ => false,
    };
    if invalid_owner {
        rep.push(
            "REL_ILLEGAL_PART_OWNER",
            WordConformanceTier::EditRefusedCorrupt,
            Some(rels_name.to_string()),
            format!(
                "part '{}' ({:?}) cannot be owned by '{}'",
                target,
                role,
                if src.is_empty() {
                    "<package-root>"
                } else {
                    src
                }
            ),
        );
    }
}

fn check_role_mime(
    role: PartRole,
    target: &str,
    ct: &ContentTypesManifest,
    rel_type: &str,
    rep: &mut ValidationReport,
) {
    if role == PartRole::MainDocument {
        if let Some(m) = ct.mime_for_part(target) {
            if !m.contains("wordprocessingml.document.main+xml")
                && !m.contains("wordprocessingml.template.main+xml")
                && !m.contains("macroEnabled.main+xml")
            {
                rep.push(
                    "CT_MAIN_TYPE_MISMATCH",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(target.to_string()),
                    format!("invalid main document ContentType '{}'", m),
                );
            }
        }
        return;
    }
    if let (Some(exp), Some(actual)) = (
        expected_mime_substring_for_role(role),
        ct.mime_for_part(target),
    ) {
        if !actual.contains(exp) {
            rep.push(
                "REL_CONTENT_TYPE_MISMATCH",
                WordConformanceTier::EditRefusedCorrupt,
                Some(target.to_string()),
                format!(
                    "relationship {} expects *{}*, got '{}'",
                    rel_type, exp, actual
                ),
            );
        }
    }
}

fn detect_part_cycles(edges: &[PartEdge]) -> Vec<Vec<String>> {
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in edges {
        if !e.is_external && !e.source_part.is_empty() {
            adj.entry(e.source_part.as_str())
                .or_default()
                .push(e.target_part.as_str());
        }
    }
    let mut color: BTreeMap<&str, u8> = BTreeMap::new();
    let mut trail: Vec<&str> = Vec::new();
    let mut cycles = Vec::new();

    fn dfs<'a>(
        u: &'a str,
        adj: &BTreeMap<&'a str, Vec<&'a str>>,
        color: &mut BTreeMap<&'a str, u8>,
        trail: &mut Vec<&'a str>,
        cycles: &mut Vec<Vec<String>>,
    ) {
        color.insert(u, 1);
        trail.push(u);
        if let Some(nexts) = adj.get(u) {
            for &v in nexts {
                match color.get(v).copied().unwrap_or(0) {
                    0 => dfs(v, adj, color, trail, cycles),
                    1 => {
                        if let Some(pos) = trail.iter().position(|&x| x == v) {
                            let mut cyc: Vec<String> =
                                trail[pos..].iter().map(|s| (*s).to_string()).collect();
                            cyc.push(v.to_string());
                            cycles.push(cyc);
                        }
                    }
                    _ => {}
                }
            }
        }
        trail.pop();
        color.insert(u, 2);
    }

    for &node in adj.keys() {
        if color.get(node).copied().unwrap_or(0) == 0 {
            dfs(node, &adj, &mut color, &mut trail, &mut cycles);
        }
    }
    cycles
}

fn audit_story_local_rel_isolation(
    pkg: &OpcPackage,
    roles: &BTreeMap<String, PartRole>,
    rep: &mut ValidationReport,
) {
    let xml_lim = XmlLimits::default();
    for (part, &role) in roles {
        if !matches!(
            role,
            PartRole::Header
                | PartRole::Footer
                | PartRole::Footnotes
                | PartRole::Endnotes
                | PartRole::Comments
        ) {
            continue;
        }
        let bytes = match pkg.part_bytes(part) {
            Some(b) => b,
            None => continue,
        };
        let doc = match docx4_xml::parse_xml_bytes(bytes, &xml_lim) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let local_rels_name = rels_path_for_part(part);
        let local_rels = pkg.rels.get(&local_rels_name);
        check_element_rids_against_local_rels(&doc.root, part, local_rels, rep);
    }
}

fn check_element_rids_against_local_rels(
    el: &XmlElement,
    owning_part: &str,
    local_rels: Option<&docx4_opc::RelStore>,
    rep: &mut ValidationReport,
) {
    for (ak, av) in &el.attrs {
        if matches!(
            ak.as_str(),
            "r:embed" | "r:link" | "r:id" | "r:dm" | "r:lo" | "r:qs" | "r:cs"
        ) && !av.is_empty()
        {
            let found = local_rels
                .map(|s| s.by_id.contains_key(&docx4_opc::RelId(av.clone())))
                .unwrap_or(false);
            if !found {
                rep.push(
                    "REL_CROSS_PART_ISOLATION_VIOLATION",
                    WordConformanceTier::ContentLoss,
                    Some(owning_part.to_string()),
                    format!(
                        "<{}> references {}='{}' missing from story-local relationships '{}'",
                        el.qname,
                        ak,
                        av,
                        rels_path_for_part(owning_part)
                    ),
                );
            }
        }
    }
    for ch in el.child_elements() {
        check_element_rids_against_local_rels(ch, owning_part, local_rels, rep);
    }
}
