use crate::{validate_docx_bytes, WordConformanceTier};
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_xml::XmlLimits;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoundTripFidelityGate {
    pub require_zero_tier_regression: bool,
    pub require_paragraph_text_equality: bool,
    pub require_style_count_conservation: bool,
    pub require_numbering_conservation: bool,
    pub require_section_count_conservation: bool,
    pub require_media_byte_conservation: bool,
}

impl Default for RoundTripFidelityGate {
    fn default() -> Self {
        Self {
            require_zero_tier_regression: true,
            require_paragraph_text_equality: true,
            require_style_count_conservation: true,
            require_numbering_conservation: true,
            require_section_count_conservation: true,
            require_media_byte_conservation: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoundTripGateVerdict {
    pub passed: bool,
    pub before_tier: WordConformanceTier,
    pub after_tier: WordConformanceTier,
    pub style_ids_lost: Vec<String>,
    pub num_ids_lost: Vec<i32>,
    pub media_parts_lost: Vec<String>,
    pub failure_reasons: Vec<String>,
}

pub fn verify_roundtrip_fidelity_gate(
    before_docx: &[u8],
    after_docx: &[u8],
    gate: &RoundTripFidelityGate,
) -> RoundTripGateVerdict {
    let before_rep = validate_docx_bytes(before_docx);
    let after_rep = validate_docx_bytes(after_docx);
    let mut reasons = Vec::new();

    if gate.require_zero_tier_regression && after_rep.worst_tier > before_rep.worst_tier {
        reasons.push(format!(
            "conformance tier regressed from {:?} to {:?}",
            before_rep.worst_tier, after_rep.worst_tier
        ));
    }

    let lim = PackageLimits::word_reader_compatible();
    let xml_lim = XmlLimits::default();
    let pkg_a = OpcPackage::open(before_docx, &lim).ok();
    let pkg_b = OpcPackage::open(after_docx, &lim).ok();

    let styles_a = pkg_a
        .as_ref()
        .map(|p| extract_style_ids(p, &xml_lim))
        .unwrap_or_default();
    let styles_b = pkg_b
        .as_ref()
        .map(|p| extract_style_ids(p, &xml_lim))
        .unwrap_or_default();
    let style_ids_lost: Vec<String> = styles_a.difference(&styles_b).cloned().collect();
    if gate.require_style_count_conservation && !style_ids_lost.is_empty() {
        reasons.push(format!("lost {} style definition(s)", style_ids_lost.len()));
    }

    let nums_a = pkg_a
        .as_ref()
        .map(|p| extract_num_ids(p, &xml_lim))
        .unwrap_or_default();
    let nums_b = pkg_b
        .as_ref()
        .map(|p| extract_num_ids(p, &xml_lim))
        .unwrap_or_default();
    let num_ids_lost: Vec<i32> = nums_a.difference(&nums_b).copied().collect();
    if gate.require_numbering_conservation && !num_ids_lost.is_empty() {
        reasons.push(format!(
            "lost {} numbering numId definition(s)",
            num_ids_lost.len()
        ));
    }

    if gate.require_paragraph_text_equality {
        let text_a = pkg_a
            .as_ref()
            .map(|p| extract_story_plain_text(p, &xml_lim))
            .unwrap_or_default();
        let text_b = pkg_b
            .as_ref()
            .map(|p| extract_story_plain_text(p, &xml_lim))
            .unwrap_or_default();
        if text_a != text_b {
            reasons.push("document body plain text diverged across round-trip".to_string());
        }
    }

    if gate.require_section_count_conservation {
        let sec_a = pkg_a
            .as_ref()
            .map(|p| count_sect_prs(p, &xml_lim))
            .unwrap_or(0);
        let sec_b = pkg_b
            .as_ref()
            .map(|p| count_sect_prs(p, &xml_lim))
            .unwrap_or(0);
        if sec_b < sec_a {
            reasons.push(format!("section count dropped from {} to {}", sec_a, sec_b));
        }
    }

    let media_a = pkg_a
        .as_ref()
        .map(extract_media_digests)
        .unwrap_or_default();
    let media_b = pkg_b
        .as_ref()
        .map(extract_media_digests)
        .unwrap_or_default();
    let mut media_parts_lost = Vec::new();
    for (mname, mdig) in &media_a {
        let preserved = media_b.values().any(|&d| d == *mdig);
        if !preserved {
            media_parts_lost.push(mname.clone());
        }
    }
    if gate.require_media_byte_conservation && !media_parts_lost.is_empty() {
        reasons.push(format!(
            "lost {} embedded media payload(s)",
            media_parts_lost.len()
        ));
    }

    RoundTripGateVerdict {
        passed: reasons.is_empty(),
        before_tier: before_rep.worst_tier,
        after_tier: after_rep.worst_tier,
        style_ids_lost,
        num_ids_lost,
        media_parts_lost,
        failure_reasons: reasons,
    }
}

fn extract_style_ids(pkg: &OpcPackage, xml_lim: &XmlLimits) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(b) = pkg.part_bytes("word/styles.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(b, xml_lim) {
            for st in doc
                .root
                .child_elements()
                .filter(|c| c.local_name() == "style")
            {
                if let Some(id) = st.attr("w:styleId").or_else(|| st.attr_by_local("styleId")) {
                    out.insert(id.to_string());
                }
            }
        }
    }
    out
}

fn extract_num_ids(pkg: &OpcPackage, xml_lim: &XmlLimits) -> BTreeSet<i32> {
    let mut out = BTreeSet::new();
    if let Some(b) = pkg.part_bytes("word/numbering.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(b, xml_lim) {
            for n in doc
                .root
                .child_elements()
                .filter(|c| c.local_name() == "num")
            {
                if let Some(id) = n
                    .attr("w:numId")
                    .or_else(|| n.attr_by_local("numId"))
                    .and_then(|s| s.parse::<i32>().ok())
                {
                    out.insert(id);
                }
            }
        }
    }
    out
}

fn extract_story_plain_text(pkg: &OpcPackage, xml_lim: &XmlLimits) -> String {
    let b = match pkg.part_bytes("word/document.xml") {
        Some(x) => x,
        None => return String::new(),
    };
    let doc = match docx4_xml::parse_xml_bytes(b, xml_lim) {
        Ok(d) => d,
        Err(_) => return String::new(),
    };
    doc.root.deep_text_concat()
}

fn count_sect_prs(pkg: &OpcPackage, xml_lim: &XmlLimits) -> usize {
    let b = match pkg.part_bytes("word/document.xml") {
        Some(x) => x,
        None => return 0,
    };
    let doc = match docx4_xml::parse_xml_bytes(b, xml_lim) {
        Ok(d) => d,
        Err(_) => return 0,
    };
    let mut cnt = 0usize;
    let mut stack = vec![&doc.root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "sectPr" {
            cnt += 1;
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
    cnt
}

fn extract_media_digests(pkg: &OpcPackage) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for (name, payload) in &pkg.entries {
        if name.starts_with("word/media/") {
            let mut h: u64 = 0xcbf29ce484222325;
            for &b in payload.bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
            out.insert(name.clone(), h);
        }
    }
    out
}
