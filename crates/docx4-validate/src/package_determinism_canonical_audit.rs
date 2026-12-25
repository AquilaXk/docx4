use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::{OpcPackage, PackageLimits};
use docx4_xml::{c14n_digest::canonical_xml_c14n_fnv1a64, XmlElement, XmlLimits};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalPackageFingerprint {
    pub part_digests: BTreeMap<String, u64>,
    pub aggregate_package_digest: u64,
    pub content_types_at_front: bool,
    pub media_trails_xml_stories: bool,
    pub redundant_xmlns_declarations: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticPackageDelta {
    pub identical_canonical_fingerprint: bool,
    pub only_in_left_parts: Vec<String>,
    pub only_in_right_parts: Vec<String>,
    pub modified_xml_parts: Vec<String>,
    pub modified_binary_parts: Vec<String>,
    pub paragraph_count_delta: i64,
    pub run_count_delta: i64,
    pub table_count_delta: i64,
}

pub fn compute_canonical_package_fingerprint(
    zip_bytes: &[u8],
    rep: &mut ValidationReport,
) -> Option<CanonicalPackageFingerprint> {
    let raw_order = OpcPackage::inspect_raw_zip_entry_names(zip_bytes).ok()?;
    let content_types_at_front = raw_order
        .first()
        .map(|n| n.trim_start_matches('/') == "[Content_Types].xml")
        .unwrap_or(false);

    let mut seen_media = false;
    let mut xml_after_media = false;
    for raw in &raw_order {
        let norm = raw.trim_start_matches('/');
        if norm.starts_with("word/media/") {
            seen_media = true;
        } else if seen_media && norm.starts_with("word/") && norm.ends_with(".xml") {
            xml_after_media = true;
        }
    }

    let pkg = OpcPackage::open(zip_bytes, &PackageLimits::word_reader_compatible()).ok()?;
    let xml_lim = XmlLimits::default();
    let mut part_digests = BTreeMap::new();
    let mut redundant_xmlns = 0usize;

    for (name, payload) in &pkg.entries {
        let bytes = payload.bytes();
        let digest = if name.ends_with(".xml") || name.ends_with(".rels") {
            match docx4_xml::parse_xml_bytes(bytes, &xml_lim) {
                Ok(doc) => {
                    redundant_xmlns += count_redundant_child_xmlns(&doc.root, &BTreeMap::new());
                    canonical_xml_c14n_fnv1a64(&doc.root)
                }
                Err(_) => raw_fnv1a64(bytes),
            }
        } else {
            raw_fnv1a64(bytes)
        };
        part_digests.insert(name.clone(), digest);
    }

    if !content_types_at_front {
        rep.push(
            "OPC_STREAMING_ORDER_CT_NOT_FIRST",
            WordConformanceTier::Warning,
            Some("[Content_Types].xml".to_string()),
            "[Content_Types].xml is not the first ZIP entry for optimal single-pass streaming",
        );
    }

    let mut agg: u64 = 0xcbf29ce484222325;
    for (name, &dig) in &part_digests {
        for &b in name.as_bytes() {
            agg ^= b as u64;
            agg = agg.wrapping_mul(0x100000001b3);
        }
        for b in dig.to_le_bytes() {
            agg ^= b as u64;
            agg = agg.wrapping_mul(0x100000001b3);
        }
    }

    Some(CanonicalPackageFingerprint {
        part_digests,
        aggregate_package_digest: agg,
        content_types_at_front,
        media_trails_xml_stories: !xml_after_media,
        redundant_xmlns_declarations: redundant_xmlns,
    })
}

fn raw_fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn count_redundant_child_xmlns(el: &XmlElement, inherited: &BTreeMap<String, String>) -> usize {
    let mut count = 0usize;
    let mut scope = inherited.clone();
    for (k, v) in &el.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") {
            if inherited.get(k).map(|iv| iv == v).unwrap_or(false) {
                count += 1;
            } else {
                scope.insert(k.clone(), v.clone());
            }
        }
    }
    for c in el.child_elements() {
        count += count_redundant_child_xmlns(c, &scope);
    }
    count
}

pub fn diff_packages_semantically(
    left_zip: &[u8],
    right_zip: &[u8],
) -> Option<SemanticPackageDelta> {
    let mut scratch_l = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let mut scratch_r = ValidationReport {
        worst_tier: WordConformanceTier::Clean,
        findings: Vec::new(),
    };
    let fp_l = compute_canonical_package_fingerprint(left_zip, &mut scratch_l)?;
    let fp_r = compute_canonical_package_fingerprint(right_zip, &mut scratch_r)?;

    let mut only_left = Vec::new();
    let mut only_right = Vec::new();
    let mut mod_xml = Vec::new();
    let mut mod_bin = Vec::new();

    for (k, &dl) in &fp_l.part_digests {
        match fp_r.part_digests.get(k) {
            None => only_left.push(k.clone()),
            Some(&dr) if dr != dl => {
                if k.ends_with(".xml") || k.ends_with(".rels") {
                    mod_xml.push(k.clone());
                } else {
                    mod_bin.push(k.clone());
                }
            }
            Some(_) => {}
        }
    }
    for k in fp_r.part_digests.keys() {
        if !fp_l.part_digests.contains_key(k) {
            only_right.push(k.clone());
        }
    }

    let (lp, lr, lt) = count_main_story_elements(left_zip);
    let (rp, rr, rt) = count_main_story_elements(right_zip);

    Some(SemanticPackageDelta {
        identical_canonical_fingerprint: fp_l.aggregate_package_digest
            == fp_r.aggregate_package_digest,
        only_in_left_parts: only_left,
        only_in_right_parts: only_right,
        modified_xml_parts: mod_xml,
        modified_binary_parts: mod_bin,
        paragraph_count_delta: rp - lp,
        run_count_delta: rr - lr,
        table_count_delta: rt - lt,
    })
}

fn count_main_story_elements(zip_bytes: &[u8]) -> (i64, i64, i64) {
    let lim = PackageLimits::word_reader_compatible();
    let pkg = match OpcPackage::open(zip_bytes, &lim) {
        Ok(p) => p,
        Err(_) => return (0, 0, 0),
    };
    let doc_bytes = match pkg.part_bytes("word/document.xml") {
        Some(b) => b,
        None => return (0, 0, 0),
    };
    let doc = match docx4_xml::parse_xml_bytes(doc_bytes, &XmlLimits::default()) {
        Ok(d) => d,
        Err(_) => return (0, 0, 0),
    };
    let mut p = 0i64;
    let mut r = 0i64;
    let mut t = 0i64;
    let mut stack = vec![&doc.root];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "p" => p += 1,
            "r" => r += 1,
            "tbl" => t += 1,
            _ => {}
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
    (p, r, t)
}
