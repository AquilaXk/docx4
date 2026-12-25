use crate::media_admission::{inspect_media_bytes, SniffedMediaKind as DetectedMediaCodec};
use crate::part_graph::{base_dir_for_part, rels_path_for_part};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::{OpcPackage, RelStore};
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaAssetProfile {
    pub part_name: String,
    pub byte_len: usize,
    pub fnv1a64_digest: u64,
    pub codec: DetectedMediaCodec,
    pub dimensions_px: Option<(u32, u32)>,
    pub reference_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaWorkspaceAudit {
    pub media_assets: BTreeMap<String, MediaAssetProfile>,
    pub duplicate_payload_groups: Vec<Vec<String>>,
    pub unreferenced_media_parts: Vec<String>,
    pub svg_blip_pairs_checked: usize,
    pub zero_area_rendered_blips: usize,
    pub extreme_aspect_skew_blips: usize,
}

pub fn validate_media_workspace_crossrefs(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> MediaWorkspaceAudit {
    let mut audit = MediaWorkspaceAudit::default();
    let mut by_digest: BTreeMap<(usize, u64), Vec<String>> = BTreeMap::new();

    for (part_name, payload) in &pkg.entries {
        if !is_media_asset_path(part_name) {
            continue;
        }
        let bytes = payload.bytes();
        let digest = fnv1a64_hash(bytes);
        let info = inspect_media_bytes(part_name, bytes);
        by_digest
            .entry((bytes.len(), digest))
            .or_default()
            .push(part_name.clone());

        let dims = info.dimensions;
        audit.media_assets.insert(
            part_name.clone(),
            MediaAssetProfile {
                part_name: part_name.clone(),
                byte_len: bytes.len(),
                fnv1a64_digest: digest,
                codec: info.kind,
                dimensions_px: dims,
                reference_count: 0,
            },
        );
    }

    for (_, group) in by_digest {
        if group.len() > 1 {
            audit.duplicate_payload_groups.push(group);
        }
    }

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") || part_name == "[Content_Types].xml" {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let rels_name = rels_path_for_part(part_name);
        let part_rels = pkg.rels.get(&rels_name);
        let base_dir = base_dir_for_part(part_name);

        walk_xml_for_media_usages(
            &doc.root,
            part_name,
            part_rels,
            &base_dir,
            strict_mode,
            &mut audit,
            rep,
        );
    }

    let mut seen_rel_targets = BTreeSet::new();
    for (rels_name, rel_set) in &pkg.rels {
        let base_dir = owner_base_from_rels_path(rels_name);
        for rel in rel_set.by_id.values() {
            if !rel.is_external {
                if let Some(tp) = rel_set.resolve_target_for_id(&base_dir, &rel.id.0) {
                    seen_rel_targets.insert(tp);
                }
            }
        }
    }

    for (mpath, prof) in &mut audit.media_assets {
        if prof.reference_count == 0 && seen_rel_targets.contains(mpath) {
            prof.reference_count = 1;
        }
        if prof.reference_count == 0 {
            audit.unreferenced_media_parts.push(mpath.clone());
            if strict_mode {
                rep.push(
                    "MEDIA_WORKSPACE_ORPHAN_ASSET",
                    WordConformanceTier::Warning,
                    Some(mpath.clone()),
                    "media asset is never referenced by any blip, VML imagedata, or relationship",
                );
            }
        }
    }

    audit
}

fn is_media_asset_path(part_name: &str) -> bool {
    let lower = part_name.to_ascii_lowercase();
    lower.starts_with("word/media/")
        || lower.starts_with("media/")
        || lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
        || lower.ends_with(".tif")
        || lower.ends_with(".tiff")
        || lower.ends_with(".webp")
        || lower.ends_with(".emf")
        || lower.ends_with(".wmf")
        || lower.ends_with(".svg")
        || lower.ends_with(".cgm")
}

fn fnv1a64_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn owner_base_from_rels_path(rels_name: &str) -> String {
    if rels_name == "_rels/.rels" {
        return String::new();
    }
    if let Some(pos) = rels_name.rfind("/_rels/") {
        return format!("{}/", &rels_name[..pos]);
    }
    String::new()
}

fn walk_xml_for_media_usages(
    root: &XmlElement,
    part_name: &str,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    strict_mode: bool,
    audit: &mut MediaWorkspaceAudit,
    rep: &mut ValidationReport,
) {
    let mut stack: Vec<(&XmlElement, Option<(i64, i64)>)> = vec![(root, None)];

    while let Some((el, current_ext)) = stack.pop() {
        let mut next_ext = current_ext;
        if matches!(el.local_name(), "inline" | "anchor") {
            if let Some(ext_el) = el.child_elements().find(|c| c.local_name() == "extent") {
                let cx = ext_el.attr("cx").and_then(|s| s.parse::<i64>().ok());
                let cy = ext_el.attr("cy").and_then(|s| s.parse::<i64>().ok());
                if let (Some(w), Some(h)) = (cx, cy) {
                    next_ext = Some((w, h));
                }
            }
        }

        match el.local_name() {
            "blip" => {
                inspect_a_blip(
                    el,
                    next_ext,
                    part_name,
                    part_rels,
                    base_dir,
                    strict_mode,
                    audit,
                    rep,
                );
            }
            "svgBlip" => {
                audit.svg_blip_pairs_checked += 1;
                inspect_svg_blip(el, part_name, part_rels, base_dir, audit, rep);
            }
            "imagedata" => {
                if let Some(rid) = el.attr("r:id").or_else(|| el.attr("o:relid")) {
                    mark_rel_media_used(rid, part_rels, base_dir, audit);
                }
            }
            _ => {}
        }

        for c in el.child_elements() {
            stack.push((c, next_ext));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn inspect_a_blip(
    blip: &XmlElement,
    drawing_ext: Option<(i64, i64)>,
    part_name: &str,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    strict_mode: bool,
    audit: &mut MediaWorkspaceAudit,
    rep: &mut ValidationReport,
) {
    let rid = match blip
        .attr("r:embed")
        .or_else(|| blip.attr("r:link"))
        .or_else(|| blip.attr_by_local("embed"))
    {
        Some(r) if !r.is_empty() => r,
        _ => return,
    };

    let target = match mark_rel_media_used(rid, part_rels, base_dir, audit) {
        Some(tp) => tp,
        None => return,
    };

    let has_svg_ext = contains_descendant_local(blip, "svgBlip");
    if let Some(prof) = audit.media_assets.get(&target) {
        if prof.codec == DetectedMediaCodec::SvgXml && !has_svg_ext && strict_mode {
            rep.push(
                "MEDIA_DIRECT_SVG_WITHOUT_RASTER_FALLBACK",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "<a:blip> embeds SVG '{}' directly without PNG fallback + asvg:svgBlip",
                    target
                ),
            );
        }

        if let Some((cx, cy)) = drawing_ext {
            if cx == 0 || cy == 0 {
                audit.zero_area_rendered_blips += 1;
            } else if let Some((pw, ph)) = prof.dimensions_px {
                if pw > 0 && ph > 0 && cx > 0 && cy > 0 {
                    let render_ratio = (cx as f64) / (cy as f64);
                    let pixel_ratio = (pw as f64) / (ph as f64);
                    let skew = if render_ratio > pixel_ratio {
                        render_ratio / pixel_ratio
                    } else {
                        pixel_ratio / render_ratio
                    };
                    if skew > 50.0 {
                        audit.extreme_aspect_skew_blips += 1;
                    }
                }
            }
        }
    }
}

fn inspect_svg_blip(
    svg_el: &XmlElement,
    part_name: &str,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    audit: &mut MediaWorkspaceAudit,
    rep: &mut ValidationReport,
) {
    let rid = match svg_el
        .attr("r:embed")
        .or_else(|| svg_el.attr_by_local("embed"))
    {
        Some(r) if !r.is_empty() => r,
        _ => {
            rep.push(
                "MEDIA_SVGBLIP_MISSING_EMBED",
                WordConformanceTier::ContentLoss,
                Some(part_name.to_string()),
                "<asvg:svgBlip> missing r:embed relationship ID",
            );
            return;
        }
    };
    if let Some(tp) = mark_rel_media_used(rid, part_rels, base_dir, audit) {
        if let Some(prof) = audit.media_assets.get(&tp) {
            if prof.codec != DetectedMediaCodec::SvgXml {
                rep.push(
                    "MEDIA_SVGBLIP_NON_SVG_TARGET",
                    WordConformanceTier::ContentLoss,
                    Some(part_name.to_string()),
                    format!(
                        "<asvg:svgBlip> targets non-SVG media '{}' ({:?})",
                        tp, prof.codec
                    ),
                );
            }
        }
    } else {
        rep.push(
            "MEDIA_SVGBLIP_DANGLING_REL",
            WordConformanceTier::ContentLoss,
            Some(part_name.to_string()),
            format!(
                "<asvg:svgBlip> r:embed='{}' does not resolve to an internal part",
                rid
            ),
        );
    }
}

fn mark_rel_media_used(
    rid: &str,
    part_rels: Option<&RelStore>,
    base_dir: &str,
    audit: &mut MediaWorkspaceAudit,
) -> Option<String> {
    let rels = part_rels?;
    let rel = rels.by_id.get(&docx4_opc::RelId(rid.to_string()))?;
    if rel.is_external {
        return None;
    }
    let tp = rels.resolve_target_for_id(base_dir, rid)?;
    if let Some(prof) = audit.media_assets.get_mut(&tp) {
        prof.reference_count += 1;
    }
    Some(tp)
}

fn contains_descendant_local(el: &XmlElement, target_local: &str) -> bool {
    let mut stack: Vec<&XmlElement> = el.child_elements().collect();
    while let Some(cur) = stack.pop() {
        if cur.local_name() == target_local {
            return true;
        }
        for c in cur.child_elements() {
            stack.push(c);
        }
    }
    false
}
