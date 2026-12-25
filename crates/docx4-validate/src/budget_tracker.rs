use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits, XmlNode};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateBudgetLimits {
    pub max_zip_entries: usize,
    pub max_uncompressed_package_bytes: u64,
    pub max_single_xml_part_bytes: usize,
    pub max_total_xml_nodes: usize,
    pub max_total_xml_attributes: usize,
    pub max_attribute_value_bytes: usize,
    pub max_text_payload_bytes: usize,
    pub max_relationship_edges: usize,
    pub max_table_nesting_depth: usize,
    pub max_sdt_nesting_depth: usize,
    pub max_textbox_nesting_depth: usize,
    pub max_field_nesting_depth: usize,
    pub max_media_parts: usize,
    pub max_total_media_bytes: u64,
    pub max_style_definitions: usize,
    pub max_numbering_definitions: usize,
}

impl Default for CandidateBudgetLimits {
    fn default() -> Self {
        Self::word_desktop_default()
    }
}

impl CandidateBudgetLimits {
    pub fn word_desktop_default() -> Self {
        Self {
            max_zip_entries: 16_384,
            max_uncompressed_package_bytes: 512 * 1024 * 1024,
            max_single_xml_part_bytes: 128 * 1024 * 1024,
            max_total_xml_nodes: 2_000_000,
            max_total_xml_attributes: 4_000_000,
            max_attribute_value_bytes: 64 * 1024 * 1024,
            max_text_payload_bytes: 128 * 1024 * 1024,
            max_relationship_edges: 32_768,
            max_table_nesting_depth: 24,
            max_sdt_nesting_depth: 32,
            max_textbox_nesting_depth: 8,
            max_field_nesting_depth: 20,
            max_media_parts: 8_192,
            max_total_media_bytes: 384 * 1024 * 1024,
            max_style_definitions: 4_095,
            max_numbering_definitions: 4_096,
        }
    }

    pub fn strict_conformance_profile() -> Self {
        Self {
            max_zip_entries: 8_192,
            max_uncompressed_package_bytes: 256 * 1024 * 1024,
            max_single_xml_part_bytes: 64 * 1024 * 1024,
            max_total_xml_nodes: 1_000_000,
            max_total_xml_attributes: 2_000_000,
            max_attribute_value_bytes: 32 * 1024 * 1024,
            max_text_payload_bytes: 64 * 1024 * 1024,
            max_relationship_edges: 16_384,
            max_table_nesting_depth: 20,
            max_sdt_nesting_depth: 24,
            max_textbox_nesting_depth: 8,
            max_field_nesting_depth: 16,
            max_media_parts: 4_096,
            max_total_media_bytes: 256 * 1024 * 1024,
            max_style_definitions: 4_095,
            max_numbering_definitions: 2_048,
        }
    }

    pub fn constrained_memory_profile() -> Self {
        Self {
            max_zip_entries: 2_048,
            max_uncompressed_package_bytes: 64 * 1024 * 1024,
            max_single_xml_part_bytes: 16 * 1024 * 1024,
            max_total_xml_nodes: 250_000,
            max_total_xml_attributes: 500_000,
            max_attribute_value_bytes: 8 * 1024 * 1024,
            max_text_payload_bytes: 16 * 1024 * 1024,
            max_relationship_edges: 4_096,
            max_table_nesting_depth: 16,
            max_sdt_nesting_depth: 16,
            max_textbox_nesting_depth: 4,
            max_field_nesting_depth: 12,
            max_media_parts: 1_024,
            max_total_media_bytes: 48 * 1024 * 1024,
            max_style_definitions: 2_048,
            max_numbering_definitions: 1_024,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartResourceSample {
    pub part_name: String,
    pub byte_len: usize,
    pub xml_nodes: usize,
    pub xml_attributes: usize,
    pub attr_value_bytes: usize,
    pub text_bytes: usize,
    pub max_tree_depth: usize,
    pub max_table_depth: usize,
    pub max_sdt_depth: usize,
    pub max_textbox_depth: usize,
    pub max_field_depth: usize,
    pub is_xml: bool,
    pub is_media: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CandidateBudgetAccounting {
    pub zip_entries_counted: usize,
    pub uncompressed_package_bytes: u64,
    pub largest_xml_part_bytes: usize,
    pub largest_xml_part_name: Option<String>,
    pub total_xml_nodes: usize,
    pub total_xml_attributes: usize,
    pub total_attr_value_bytes: usize,
    pub total_text_payload_bytes: usize,
    pub total_relationship_edges: usize,
    pub peak_table_nesting_depth: usize,
    pub peak_sdt_nesting_depth: usize,
    pub peak_textbox_nesting_depth: usize,
    pub peak_field_nesting_depth: usize,
    pub media_parts_counted: usize,
    pub total_media_bytes: u64,
    pub style_definitions_counted: usize,
    pub numbering_definitions_counted: usize,
    pub per_part_samples: BTreeMap<String, PartResourceSample>,
    pub exhausted_counters: Vec<&'static str>,
}

impl CandidateBudgetAccounting {
    pub fn within_all_budgets(&self) -> bool {
        self.exhausted_counters.is_empty()
    }

    pub fn utilization_per_mille(&self, limits: &CandidateBudgetLimits) -> u32 {
        let ratios = [
            ratio_per_mille(
                self.zip_entries_counted as u64,
                limits.max_zip_entries as u64,
            ),
            ratio_per_mille(
                self.uncompressed_package_bytes,
                limits.max_uncompressed_package_bytes,
            ),
            ratio_per_mille(
                self.largest_xml_part_bytes as u64,
                limits.max_single_xml_part_bytes as u64,
            ),
            ratio_per_mille(
                self.total_xml_nodes as u64,
                limits.max_total_xml_nodes as u64,
            ),
            ratio_per_mille(
                self.total_xml_attributes as u64,
                limits.max_total_xml_attributes as u64,
            ),
            ratio_per_mille(
                self.total_relationship_edges as u64,
                limits.max_relationship_edges as u64,
            ),
            ratio_per_mille(
                self.peak_table_nesting_depth as u64,
                limits.max_table_nesting_depth as u64,
            ),
            ratio_per_mille(
                self.peak_textbox_nesting_depth as u64,
                limits.max_textbox_nesting_depth as u64,
            ),
            ratio_per_mille(self.total_media_bytes, limits.max_total_media_bytes),
        ];
        let mut best = 0u32;
        for r in ratios {
            if r > best {
                best = r;
            }
        }
        best
    }

    pub fn top_heaviest_xml_parts(&self, limit: usize) -> Vec<(String, usize, usize)> {
        let mut list: Vec<(String, usize, usize)> = self
            .per_part_samples
            .values()
            .filter(|s| s.is_xml)
            .map(|s| (s.part_name.clone(), s.byte_len, s.xml_nodes))
            .collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));
        list.truncate(limit);
        list
    }
}

fn ratio_per_mille(numer: u64, denom: u64) -> u32 {
    if denom == 0 {
        return 1000;
    }
    let scaled = numer.saturating_mul(1000) / denom;
    if scaled > u32::MAX as u64 {
        u32::MAX
    } else {
        scaled as u32
    }
}

pub fn classify_part_is_xml(part_name: &str, declared_mime: Option<&str>) -> bool {
    if part_name.ends_with(".xml") || part_name.ends_with(".rels") || part_name.ends_with(".vml") {
        return true;
    }
    if let Some(m) = declared_mime {
        if m.contains("+xml") || m.ends_with("/xml") {
            return true;
        }
    }
    false
}

pub fn classify_part_is_media(part_name: &str, declared_mime: Option<&str>) -> bool {
    let lower = part_name.to_ascii_lowercase();
    if lower.starts_with("word/media/")
        || lower.starts_with("word/embeddings/")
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
        || lower.ends_with(".cgm")
        || lower.ends_with(".pct")
        || lower.ends_with(".pict")
    {
        return true;
    }
    if let Some(m) = declared_mime {
        if m.starts_with("image/") || m.starts_with("audio/") || m.starts_with("video/") {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Copy)]
struct WalkDepthState {
    tree_depth: usize,
    table_depth: usize,
    sdt_depth: usize,
    textbox_depth: usize,
}

pub fn measure_xml_element_resources(
    part_name: &str,
    byte_len: usize,
    root: &XmlElement,
) -> PartResourceSample {
    let mut sample = PartResourceSample {
        part_name: part_name.to_string(),
        byte_len,
        is_xml: true,
        ..PartResourceSample::default()
    };
    let mut field_open_depth = 0usize;
    let mut stack: Vec<(&XmlElement, WalkDepthState)> = Vec::with_capacity(64);
    stack.push((
        root,
        WalkDepthState {
            tree_depth: 1,
            table_depth: usize::from(root.local_name() == "tbl"),
            sdt_depth: usize::from(root.local_name() == "sdt"),
            textbox_depth: usize::from(is_textbox_container_local(root.local_name())),
        },
    ));

    while let Some((el, st)) = stack.pop() {
        sample.xml_nodes += 1;
        sample.xml_attributes += el.attrs.len();
        for (k, v) in &el.attrs {
            sample.attr_value_bytes += k.len() + v.len();
        }
        if st.tree_depth > sample.max_tree_depth {
            sample.max_tree_depth = st.tree_depth;
        }
        if st.table_depth > sample.max_table_depth {
            sample.max_table_depth = st.table_depth;
        }
        if st.sdt_depth > sample.max_sdt_depth {
            sample.max_sdt_depth = st.sdt_depth;
        }
        if st.textbox_depth > sample.max_textbox_depth {
            sample.max_textbox_depth = st.textbox_depth;
        }

        if el.local_name() == "fldChar" {
            match el
                .attr("w:fldCharType")
                .or_else(|| el.attr_by_local("fldCharType"))
            {
                Some("begin") => {
                    field_open_depth += 1;
                    if field_open_depth > sample.max_field_depth {
                        sample.max_field_depth = field_open_depth;
                    }
                }
                Some("end") => {
                    field_open_depth = field_open_depth.saturating_sub(1);
                }
                _ => {}
            }
        } else if el.local_name() == "fldSimple" {
            let eff = field_open_depth + 1;
            if eff > sample.max_field_depth {
                sample.max_field_depth = eff;
            }
        }

        let mut child_elems: Vec<&XmlElement> = Vec::new();
        for node in &el.children {
            match node {
                XmlNode::Element(ce) => child_elems.push(ce),
                XmlNode::Text(t) => {
                    sample.xml_nodes += 1;
                    sample.text_bytes += t.len();
                }
            }
        }

        for ce in child_elems.into_iter().rev() {
            let loc = ce.local_name();
            let next_state = WalkDepthState {
                tree_depth: st.tree_depth + 1,
                table_depth: st.table_depth + usize::from(loc == "tbl"),
                sdt_depth: st.sdt_depth + usize::from(loc == "sdt"),
                textbox_depth: st.textbox_depth + usize::from(is_textbox_container_local(loc)),
            };
            stack.push((ce, next_state));
        }
    }

    sample
}

fn is_textbox_container_local(local: &str) -> bool {
    matches!(local, "txbxContent" | "textbox")
}

fn count_top_level_children_named(root: &XmlElement, target_local: &str) -> usize {
    root.child_elements()
        .filter(|c| c.local_name() == target_local)
        .count()
}

pub fn audit_package_candidate_budgets(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    budget_limits: &CandidateBudgetLimits,
    rep: &mut ValidationReport,
) -> CandidateBudgetAccounting {
    let mut acc = CandidateBudgetAccounting {
        zip_entries_counted: pkg.entries.len(),
        ..CandidateBudgetAccounting::default()
    };

    if acc.zip_entries_counted > budget_limits.max_zip_entries {
        acc.exhausted_counters.push("BUDGET_MAX_ZIP_ENTRIES");
        rep.push(
            "BUDGET_MAX_ZIP_ENTRIES",
            WordConformanceTier::OpenRefusedFatal,
            None,
            format!(
                "package entry count {} exceeds limit {}",
                acc.zip_entries_counted, budget_limits.max_zip_entries
            ),
        );
    }

    for rel_set in pkg.rels.values() {
        acc.total_relationship_edges += rel_set.by_id.len();
    }
    if acc.total_relationship_edges > budget_limits.max_relationship_edges {
        acc.exhausted_counters.push("BUDGET_MAX_RELATIONSHIPS");
        rep.push(
            "BUDGET_MAX_RELATIONSHIPS",
            WordConformanceTier::EditRefusedCorrupt,
            None,
            format!(
                "total relationship count {} exceeds limit {}",
                acc.total_relationship_edges, budget_limits.max_relationship_edges
            ),
        );
    }

    for (part_name, payload) in &pkg.entries {
        let bytes = payload.bytes();
        let blen = bytes.len();
        acc.uncompressed_package_bytes = acc.uncompressed_package_bytes.saturating_add(blen as u64);

        let mime = pkg
            .content_types
            .as_ref()
            .and_then(|ct| ct.mime_for_part(part_name));
        let is_xml = classify_part_is_xml(part_name, mime);
        let is_media = !is_xml && classify_part_is_media(part_name, mime);

        if is_xml {
            if blen > acc.largest_xml_part_bytes {
                acc.largest_xml_part_bytes = blen;
                acc.largest_xml_part_name = Some(part_name.clone());
            }
            if blen > budget_limits.max_single_xml_part_bytes {
                acc.exhausted_counters.push("BUDGET_SINGLE_XML_BYTES");
                rep.push(
                    "BUDGET_SINGLE_XML_BYTES",
                    WordConformanceTier::OpenRefusedFatal,
                    Some(part_name.clone()),
                    format!(
                        "XML part size {} bytes exceeds single-part limit {}",
                        blen, budget_limits.max_single_xml_part_bytes
                    ),
                );
            }

            if let Ok(doc) = docx4_xml::parse_xml_bytes(bytes, xml_limits) {
                let sample = measure_xml_element_resources(part_name, blen, &doc.root);
                acc.total_xml_nodes = acc.total_xml_nodes.saturating_add(sample.xml_nodes);
                acc.total_xml_attributes = acc
                    .total_xml_attributes
                    .saturating_add(sample.xml_attributes);
                acc.total_attr_value_bytes = acc
                    .total_attr_value_bytes
                    .saturating_add(sample.attr_value_bytes);
                acc.total_text_payload_bytes = acc
                    .total_text_payload_bytes
                    .saturating_add(sample.text_bytes);

                if sample.max_table_depth > acc.peak_table_nesting_depth {
                    acc.peak_table_nesting_depth = sample.max_table_depth;
                }
                if sample.max_sdt_depth > acc.peak_sdt_nesting_depth {
                    acc.peak_sdt_nesting_depth = sample.max_sdt_depth;
                }
                if sample.max_textbox_depth > acc.peak_textbox_nesting_depth {
                    acc.peak_textbox_nesting_depth = sample.max_textbox_depth;
                }
                if sample.max_field_depth > acc.peak_field_nesting_depth {
                    acc.peak_field_nesting_depth = sample.max_field_depth;
                }

                if part_name.ends_with("styles.xml") && doc.root.local_name() == "styles" {
                    let count = count_top_level_children_named(&doc.root, "style");
                    acc.style_definitions_counted += count;
                    if count > budget_limits.max_style_definitions {
                        acc.exhausted_counters.push("BUDGET_STYLE_COUNT");
                        rep.push(
                            "BUDGET_STYLE_COUNT",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.clone()),
                            format!(
                                "styles part defines {} styles exceeding ECMA-376 4095 ceiling",
                                count
                            ),
                        );
                    }
                }

                if part_name.ends_with("numbering.xml") && doc.root.local_name() == "numbering" {
                    let abs_count = count_top_level_children_named(&doc.root, "abstractNum");
                    let num_count = count_top_level_children_named(&doc.root, "num");
                    let total_defs = abs_count + num_count;
                    acc.numbering_definitions_counted += total_defs;
                    if total_defs > budget_limits.max_numbering_definitions {
                        acc.exhausted_counters.push("BUDGET_NUMBERING_COUNT");
                        rep.push(
                            "BUDGET_NUMBERING_COUNT",
                            WordConformanceTier::Warning,
                            Some(part_name.clone()),
                            format!(
                                "numbering part defines {} abstract/concrete definitions exceeding {}",
                                total_defs, budget_limits.max_numbering_definitions
                            ),
                        );
                    }
                }

                check_part_nesting_depths(&sample, budget_limits, &mut acc.exhausted_counters, rep);
                acc.per_part_samples.insert(part_name.clone(), sample);
            }
        } else if is_media {
            acc.media_parts_counted += 1;
            acc.total_media_bytes = acc.total_media_bytes.saturating_add(blen as u64);
            acc.per_part_samples.insert(
                part_name.clone(),
                PartResourceSample {
                    part_name: part_name.clone(),
                    byte_len: blen,
                    is_media: true,
                    ..PartResourceSample::default()
                },
            );
        } else {
            acc.per_part_samples.insert(
                part_name.clone(),
                PartResourceSample {
                    part_name: part_name.clone(),
                    byte_len: blen,
                    ..PartResourceSample::default()
                },
            );
        }
    }

    finalize_aggregate_budget_checks(&mut acc, budget_limits, rep);
    acc
}

fn check_part_nesting_depths(
    sample: &PartResourceSample,
    limits: &CandidateBudgetLimits,
    exhausted: &mut Vec<&'static str>,
    rep: &mut ValidationReport,
) {
    if sample.max_table_depth > limits.max_table_nesting_depth {
        exhausted.push("BUDGET_TABLE_NESTING_DEPTH");
        rep.push(
            "BUDGET_TABLE_NESTING_DEPTH",
            WordConformanceTier::EditRefusedCorrupt,
            Some(sample.part_name.clone()),
            format!(
                "nested table depth {} exceeds ECMA-376 table depth ceiling {}",
                sample.max_table_depth, limits.max_table_nesting_depth
            ),
        );
    }
    if sample.max_textbox_depth > limits.max_textbox_nesting_depth {
        exhausted.push("BUDGET_TEXTBOX_NESTING_DEPTH");
        rep.push(
            "BUDGET_TEXTBOX_NESTING_DEPTH",
            WordConformanceTier::EditRefusedCorrupt,
            Some(sample.part_name.clone()),
            format!(
                "nested textbox depth {} exceeds ECMA-376 textbox depth ceiling {}",
                sample.max_textbox_depth, limits.max_textbox_nesting_depth
            ),
        );
    }
    if sample.max_sdt_depth > limits.max_sdt_nesting_depth {
        exhausted.push("BUDGET_SDT_NESTING_DEPTH");
        rep.push(
            "BUDGET_SDT_NESTING_DEPTH",
            WordConformanceTier::Warning,
            Some(sample.part_name.clone()),
            format!(
                "nested structured document tag depth {} exceeds {}",
                sample.max_sdt_depth, limits.max_sdt_nesting_depth
            ),
        );
    }
    if sample.max_field_depth > limits.max_field_nesting_depth {
        exhausted.push("BUDGET_FIELD_NESTING_DEPTH");
        rep.push(
            "BUDGET_FIELD_NESTING_DEPTH",
            WordConformanceTier::EditRefusedCorrupt,
            Some(sample.part_name.clone()),
            format!(
                "nested field depth {} exceeds ECMA-376 20-level field ceiling {}",
                sample.max_field_depth, limits.max_field_nesting_depth
            ),
        );
    }
}

fn finalize_aggregate_budget_checks(
    acc: &mut CandidateBudgetAccounting,
    limits: &CandidateBudgetLimits,
    rep: &mut ValidationReport,
) {
    if acc.uncompressed_package_bytes > limits.max_uncompressed_package_bytes {
        acc.exhausted_counters
            .push("BUDGET_UNCOMPRESSED_PACKAGE_BYTES");
        rep.push(
            "BUDGET_UNCOMPRESSED_PACKAGE_BYTES",
            WordConformanceTier::OpenRefusedFatal,
            None,
            format!(
                "total uncompressed package size {} exceeds {}",
                acc.uncompressed_package_bytes, limits.max_uncompressed_package_bytes
            ),
        );
    }
    if acc.total_xml_nodes > limits.max_total_xml_nodes {
        acc.exhausted_counters.push("BUDGET_TOTAL_XML_NODES");
        rep.push(
            "BUDGET_TOTAL_XML_NODES",
            WordConformanceTier::OpenRefusedFatal,
            None,
            format!(
                "aggregate XML node count {} exceeds {}",
                acc.total_xml_nodes, limits.max_total_xml_nodes
            ),
        );
    }
    if acc.total_xml_attributes > limits.max_total_xml_attributes {
        acc.exhausted_counters.push("BUDGET_TOTAL_XML_ATTRS");
        rep.push(
            "BUDGET_TOTAL_XML_ATTRS",
            WordConformanceTier::OpenRefusedFatal,
            None,
            format!(
                "aggregate XML attribute count {} exceeds {}",
                acc.total_xml_attributes, limits.max_total_xml_attributes
            ),
        );
    }
    if acc.total_attr_value_bytes > limits.max_attribute_value_bytes {
        acc.exhausted_counters.push("BUDGET_ATTR_VALUE_BYTES");
        rep.push(
            "BUDGET_ATTR_VALUE_BYTES",
            WordConformanceTier::EditRefusedCorrupt,
            None,
            format!(
                "aggregate XML attribute byte pool {} exceeds {}",
                acc.total_attr_value_bytes, limits.max_attribute_value_bytes
            ),
        );
    }
    if acc.total_text_payload_bytes > limits.max_text_payload_bytes {
        acc.exhausted_counters.push("BUDGET_TEXT_PAYLOAD_BYTES");
        rep.push(
            "BUDGET_TEXT_PAYLOAD_BYTES",
            WordConformanceTier::Warning,
            None,
            format!(
                "aggregate XML character payload {} exceeds {}",
                acc.total_text_payload_bytes, limits.max_text_payload_bytes
            ),
        );
    }
    if acc.media_parts_counted > limits.max_media_parts {
        acc.exhausted_counters.push("BUDGET_MEDIA_PART_COUNT");
        rep.push(
            "BUDGET_MEDIA_PART_COUNT",
            WordConformanceTier::ContentLoss,
            None,
            format!(
                "media part count {} exceeds {}",
                acc.media_parts_counted, limits.max_media_parts
            ),
        );
    }
    if acc.total_media_bytes > limits.max_total_media_bytes {
        acc.exhausted_counters.push("BUDGET_TOTAL_MEDIA_BYTES");
        rep.push(
            "BUDGET_TOTAL_MEDIA_BYTES",
            WordConformanceTier::ContentLoss,
            None,
            format!(
                "aggregate media bytes {} exceeds {}",
                acc.total_media_bytes, limits.max_total_media_bytes
            ),
        );
    }
    acc.exhausted_counters.sort_unstable();
    acc.exhausted_counters.dedup();
}
