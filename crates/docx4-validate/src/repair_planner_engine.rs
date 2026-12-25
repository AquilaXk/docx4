use crate::{validate_docx_bytes, ValidationReport, WordConformanceTier};
use docx4_opc::{build_zip_from_named_parts, OpcPackage, PackageLimits};
use docx4_xml::{serialize_xml_document, XmlElement, XmlLimits, XmlNode};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurgicalRepairPolicy {
    pub fix_empty_table_cells: bool,
    pub fix_del_text_tags: bool,
    pub fix_unbalanced_fields: bool,
    pub round_fractional_dml_coords: bool,
    pub clamp_negative_dml_extents: bool,
    pub break_style_basedon_cycles: bool,
    pub deduplicate_rels_ids: bool,
    pub prune_dangling_internal_rels: bool,
    pub synthesize_missing_content_types: bool,
}

impl Default for SurgicalRepairPolicy {
    fn default() -> Self {
        Self {
            fix_empty_table_cells: true,
            fix_del_text_tags: true,
            fix_unbalanced_fields: true,
            round_fractional_dml_coords: true,
            clamp_negative_dml_extents: true,
            break_style_basedon_cycles: true,
            deduplicate_rels_ids: true,
            prune_dangling_internal_rels: true,
            synthesize_missing_content_types: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurgicalRepairResult {
    pub repaired_bytes: Vec<u8>,
    pub before_report: ValidationReport,
    pub after_report: ValidationReport,
    pub actions_applied: Vec<String>,
    pub idempotent_verified: bool,
}

/// Error returned when automated or surgical `.docx` package repair fails.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RepairError {
    Failed(String),
}

impl std::fmt::Display for RepairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for RepairError {}

impl From<RepairError> for String {
    fn from(e: RepairError) -> Self {
        e.to_string()
    }
}

impl From<String> for RepairError {
    fn from(s: String) -> Self {
        Self::Failed(s)
    }
}

impl From<&str> for RepairError {
    fn from(s: &str) -> Self {
        Self::Failed(s.to_string())
    }
}

pub fn execute_surgical_package_repair(
    input_bytes: &[u8],
    policy: &SurgicalRepairPolicy,
) -> Result<SurgicalRepairResult, RepairError> {
    execute_surgical_package_repair_inner(input_bytes, policy).map_err(RepairError::Failed)
}

fn execute_surgical_package_repair_inner(
    input_bytes: &[u8],
    policy: &SurgicalRepairPolicy,
) -> Result<SurgicalRepairResult, String> {
    let before_report = validate_docx_bytes(input_bytes);
    let pkg_limits = PackageLimits::word_reader_compatible();
    let pkg = OpcPackage::open_lenient_with_warnings(input_bytes, &pkg_limits)
        .map(|o| o.package)
        .or_else(|_| OpcPackage::open(input_bytes, &pkg_limits))
        .map_err(|e| format!("cannot open package for repair: {}", e))?;

    let xml_limits = XmlLimits::default();
    let mut parts: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (k, v) in &pkg.entries {
        parts.insert(k.clone(), v.bytes().to_vec());
    }

    let mut actions = Vec::new();
    let known_part_names: BTreeSet<String> = parts.keys().cloned().collect();

    if policy.deduplicate_rels_ids || policy.prune_dangling_internal_rels {
        repair_all_rels_parts(
            &mut parts,
            &known_part_names,
            &xml_limits,
            policy,
            &mut actions,
        );
    }

    if policy.break_style_basedon_cycles {
        repair_style_cycles(&mut parts, &xml_limits, &mut actions);
    }

    let part_keys: Vec<String> = parts.keys().cloned().collect();
    for pkey in part_keys {
        if !pkey.starts_with("word/") || !pkey.ends_with(".xml") {
            continue;
        }
        let raw = match parts.get(&pkey) {
            Some(b) => b.clone(),
            None => continue,
        };
        if let Ok(mut doc) = docx4_xml::parse_xml_bytes(&raw, &xml_limits) {
            let mut changed = false;
            if policy.fix_empty_table_cells && inject_paragraphs_in_empty_cells(&mut doc.root) > 0 {
                changed = true;
                actions.push(format!("{}: injected <w:p/> into empty <w:tc>", pkey));
            }
            if policy.fix_del_text_tags && normalize_del_text_elements(&mut doc.root, false) > 0 {
                changed = true;
                actions.push(format!(
                    "{}: normalized w:t / w:delText revision tags",
                    pkey
                ));
            }
            if policy.round_fractional_dml_coords && round_fractional_coordinates(&mut doc.root) > 0
            {
                changed = true;
                actions.push(format!(
                    "{}: rounded fractional DrawingML coordinates to integer EMU",
                    pkey
                ));
            }
            if policy.clamp_negative_dml_extents && clamp_negative_extents(&mut doc.root) > 0 {
                changed = true;
                actions.push(format!(
                    "{}: clamped negative wp:extent coordinates to 0",
                    pkey
                ));
            }
            if policy.fix_unbalanced_fields && balance_story_fld_chars(&mut doc.root) > 0 {
                changed = true;
                actions.push(format!("{}: balanced unmatched w:fldChar markers", pkey));
            }
            if changed {
                parts.insert(pkey, serialize_xml_document(&doc));
            }
        }
    }

    if policy.synthesize_missing_content_types {
        ensure_complete_content_types_manifest(&mut parts, &xml_limits, &mut actions);
    }

    let ordered_vec: Vec<(String, Vec<u8>)> = parts.into_iter().collect();
    let triples: Vec<(String, Vec<u8>, bool)> =
        ordered_vec.into_iter().map(|(n, b)| (n, b, true)).collect();
    let repaired_bytes = build_zip_from_named_parts(&triples);
    let after_report = validate_docx_bytes(&repaired_bytes);

    let second_pass_changed = if actions.is_empty() {
        false
    } else {
        check_second_pass_no_more_actions(&repaired_bytes, policy)
    };

    Ok(SurgicalRepairResult {
        repaired_bytes,
        before_report,
        after_report,
        actions_applied: actions,
        idempotent_verified: !second_pass_changed,
    })
}

fn check_second_pass_no_more_actions(bytes: &[u8], policy: &SurgicalRepairPolicy) -> bool {
    let pkg_limits = PackageLimits::word_reader_compatible();
    let pkg = match OpcPackage::open(bytes, &pkg_limits) {
        Ok(p) => p,
        Err(_) => return true,
    };
    let xml_limits = XmlLimits::default();
    let mut parts: BTreeMap<String, Vec<u8>> = pkg
        .entries
        .iter()
        .map(|(k, v)| (k.clone(), v.bytes().to_vec()))
        .collect();
    let known: BTreeSet<String> = parts.keys().cloned().collect();
    let mut second_actions = Vec::new();
    if policy.deduplicate_rels_ids || policy.prune_dangling_internal_rels {
        repair_all_rels_parts(&mut parts, &known, &xml_limits, policy, &mut second_actions);
    }
    if policy.break_style_basedon_cycles {
        repair_style_cycles(&mut parts, &xml_limits, &mut second_actions);
    }
    !second_actions.is_empty()
}

fn repair_all_rels_parts(
    parts: &mut BTreeMap<String, Vec<u8>>,
    known_parts: &BTreeSet<String>,
    xml_limits: &XmlLimits,
    policy: &SurgicalRepairPolicy,
    actions: &mut Vec<String>,
) {
    let rel_keys: Vec<String> = parts
        .keys()
        .filter(|k| k.ends_with(".rels"))
        .cloned()
        .collect();

    for rkey in rel_keys {
        let raw = match parts.get(&rkey) {
            Some(b) => b.clone(),
            None => continue,
        };
        let mut doc = match docx4_xml::parse_xml_bytes(&raw, xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let base_dir = owner_base_dir(&rkey);
        let mut seen_ids = BTreeSet::new();
        let mut kept_children = Vec::new();
        let mut modified = false;
        let mut synth_counter = 1000usize;

        for node in doc.root.children.drain(..) {
            match node {
                XmlNode::Element(mut el) if el.local_name() == "Relationship" => {
                    let is_ext = el
                        .attr("TargetMode")
                        .map(|m| m.eq_ignore_ascii_case("External"))
                        .unwrap_or(false);
                    if policy.prune_dangling_internal_rels && !is_ext {
                        if let Some(tgt) = el.attr("Target") {
                            let resolved = simple_resolve(&base_dir, tgt);
                            if !resolved.is_empty() && !known_parts.contains(&resolved) {
                                modified = true;
                                actions.push(format!(
                                    "{}: pruned dangling relationship to '{}'",
                                    rkey, resolved
                                ));
                                continue;
                            }
                        }
                    }

                    if policy.deduplicate_rels_ids {
                        if let Some(id_val) = el.attr("Id").map(|s| s.to_string()) {
                            if !seen_ids.insert(id_val.clone()) {
                                loop {
                                    let cand = format!("rIdRepaired{}", synth_counter);
                                    synth_counter += 1;
                                    if seen_ids.insert(cand.clone()) {
                                        set_or_replace_attr(&mut el, "Id", cand);
                                        modified = true;
                                        actions.push(format!(
                                            "{}: renamed duplicate relationship Id '{}'",
                                            rkey, id_val
                                        ));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    kept_children.push(XmlNode::Element(el));
                }
                other => kept_children.push(other),
            }
        }
        doc.root.children = kept_children;
        if modified {
            parts.insert(rkey, serialize_xml_document(&doc));
        }
    }
}

fn owner_base_dir(rels_path: &str) -> String {
    if rels_path == "_rels/.rels" {
        return String::new();
    }
    if let Some(idx) = rels_path.rfind("/_rels/") {
        return format!("{}/", &rels_path[..idx]);
    }
    String::new()
}

fn simple_resolve(base_dir: &str, target: &str) -> String {
    let mut segs: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        for s in base_dir.split('/') {
            if !s.is_empty() {
                segs.push(s);
            }
        }
    }
    for s in target.trim_start_matches('/').split('/') {
        if s.is_empty() || s == "." {
            continue;
        }
        if s == ".." {
            let _ = segs.pop();
        } else {
            segs.push(s);
        }
    }
    segs.join("/")
}

fn set_or_replace_attr(el: &mut XmlElement, key: &str, val: String) {
    for (k, v) in &mut el.attrs {
        if k == key {
            *v = val;
            return;
        }
    }
    el.attrs.push((key.to_string(), val));
}

fn repair_style_cycles(
    parts: &mut BTreeMap<String, Vec<u8>>,
    xml_limits: &XmlLimits,
    actions: &mut Vec<String>,
) {
    let raw = match parts.get("word/styles.xml") {
        Some(b) => b.clone(),
        None => return,
    };
    let mut doc = match docx4_xml::parse_xml_bytes(&raw, xml_limits) {
        Ok(d) => d,
        Err(_) => return,
    };

    let mut parent_map: BTreeMap<String, String> = BTreeMap::new();
    for c in doc
        .root
        .child_elements()
        .filter(|x| x.local_name() == "style")
    {
        if let Some(sid) = c.attr("w:styleId").or_else(|| c.attr_by_local("styleId")) {
            if let Some(bo) = c.child_elements().find(|x| x.local_name() == "basedOn") {
                if let Some(p) = bo.attr("w:val").or_else(|| bo.attr_by_local("val")) {
                    parent_map.insert(sid.to_string(), p.to_string());
                }
            }
        }
    }

    let mut cycle_ids = BTreeSet::new();
    for sid in parent_map.keys() {
        let mut seen = BTreeSet::new();
        let mut cur = sid.as_str();
        while let Some(next) = parent_map.get(cur) {
            if !seen.insert(cur) {
                cycle_ids.insert(cur.to_string());
                break;
            }
            cur = next.as_str();
        }
    }

    if cycle_ids.is_empty() {
        return;
    }

    for node in &mut doc.root.children {
        if let XmlNode::Element(st) = node {
            if st.local_name() == "style" {
                let is_cyc = st
                    .attr("w:styleId")
                    .or_else(|| st.attr_by_local("styleId"))
                    .map(|id| cycle_ids.contains(id))
                    .unwrap_or(false);
                if is_cyc {
                    st.children.retain(|ch| match ch {
                        XmlNode::Element(e) => e.local_name() != "basedOn",
                        _ => true,
                    });
                }
            }
        }
    }

    actions.push(format!(
        "word/styles.xml: broke {} cyclic w:basedOn link(s)",
        cycle_ids.len()
    ));
    parts.insert("word/styles.xml".to_string(), serialize_xml_document(&doc));
}

fn inject_paragraphs_in_empty_cells(el: &mut XmlElement) -> usize {
    let mut fixes = 0usize;
    for node in &mut el.children {
        if let XmlNode::Element(child) = node {
            fixes += inject_paragraphs_in_empty_cells(child);
        }
    }
    if el.local_name() == "tc"
        && (if el.prefix().is_empty() {
            "w"
        } else {
            el.prefix()
        }) == "w"
    {
        let has_block = el.child_elements().any(|c| {
            matches!(
                c.local_name(),
                "p" | "tbl" | "sdt" | "altChunk" | "customXml"
            )
        });
        if !has_block {
            el.children.push(XmlNode::Element(XmlElement {
                qname: "w:p".to_string(),
                attrs: Vec::new(),
                children: Vec::new(),
            }));
            fixes += 1;
        }
    }
    fixes
}

fn normalize_del_text_elements(el: &mut XmlElement, inside_del: bool) -> usize {
    let now_del = inside_del
        || (el.local_name() == "del"
            && (if el.prefix().is_empty() {
                "w"
            } else {
                el.prefix()
            }) == "w");
    let mut fixes = 0usize;
    if now_del && el.qname == "w:t" {
        el.qname = "w:delText".to_string();
        fixes += 1;
    } else if !now_del && el.qname == "w:delText" {
        el.qname = "w:t".to_string();
        fixes += 1;
    }
    for node in &mut el.children {
        if let XmlNode::Element(child) = node {
            fixes += normalize_del_text_elements(child, now_del);
        }
    }
    fixes
}

fn round_fractional_coordinates(el: &mut XmlElement) -> usize {
    let mut fixes = 0usize;
    if matches!(
        el.local_name(),
        "pt" | "arcTo" | "off" | "ext" | "extent" | "posOffset"
    ) {
        for (ak, av) in &mut el.attrs {
            if matches!(ak.as_str(), "x" | "y" | "cx" | "cy" | "wR" | "hR") && av.contains('.') {
                if let Ok(fv) = av.parse::<f64>() {
                    *av = (fv.round() as i64).to_string();
                    fixes += 1;
                }
            }
        }
    }
    for node in &mut el.children {
        if let XmlNode::Element(child) = node {
            fixes += round_fractional_coordinates(child);
        }
    }
    fixes
}

fn clamp_negative_extents(el: &mut XmlElement) -> usize {
    let mut fixes = 0usize;
    if matches!(el.local_name(), "extent" | "ext") {
        for (ak, av) in &mut el.attrs {
            if matches!(ak.as_str(), "cx" | "cy") {
                if let Ok(iv) = av.parse::<i64>() {
                    if iv < 0 {
                        *av = "0".to_string();
                        fixes += 1;
                    }
                }
            }
        }
    }
    for node in &mut el.children {
        if let XmlNode::Element(child) = node {
            fixes += clamp_negative_extents(child);
        }
    }
    fixes
}

fn balance_story_fld_chars(root: &mut XmlElement) -> usize {
    let mut depth = 0i32;
    let mut fixes = 0usize;
    strip_orphan_field_ends(root, &mut depth, &mut fixes);
    if depth > 0 {
        if let Some(target_container) = find_last_paragraph_mut(root) {
            for _ in 0..depth {
                let fld_end = XmlElement {
                    qname: "w:fldChar".to_string(),
                    attrs: vec![("w:fldCharType".to_string(), "end".to_string())],
                    children: Vec::new(),
                };
                let run = XmlElement {
                    qname: "w:r".to_string(),
                    attrs: Vec::new(),
                    children: vec![XmlNode::Element(fld_end)],
                };
                target_container.children.push(XmlNode::Element(run));
                fixes += 1;
            }
        }
    }
    fixes
}

fn strip_orphan_field_ends(el: &mut XmlElement, depth: &mut i32, fixes: &mut usize) {
    let mut new_children = Vec::with_capacity(el.children.len());
    for node in el.children.drain(..) {
        match node {
            XmlNode::Element(mut child) => {
                if child.local_name() == "fldChar" {
                    match child
                        .attr("w:fldCharType")
                        .or_else(|| child.attr_by_local("fldCharType"))
                    {
                        Some("begin") => {
                            *depth += 1;
                            new_children.push(XmlNode::Element(child));
                        }
                        Some("end") => {
                            if *depth > 0 {
                                *depth -= 1;
                                new_children.push(XmlNode::Element(child));
                            } else {
                                *fixes += 1;
                            }
                        }
                        _ => new_children.push(XmlNode::Element(child)),
                    }
                } else {
                    strip_orphan_field_ends(&mut child, depth, fixes);
                    new_children.push(XmlNode::Element(child));
                }
            }
            other => new_children.push(other),
        }
    }
    el.children = new_children;
}

fn find_last_paragraph_mut(el: &mut XmlElement) -> Option<&mut XmlElement> {
    if el.local_name() == "p"
        && (if el.prefix().is_empty() {
            "w"
        } else {
            el.prefix()
        }) == "w"
    {
        return Some(el);
    }
    for node in el.children.iter_mut().rev() {
        if let XmlNode::Element(child) = node {
            if let Some(found) = find_last_paragraph_mut(child) {
                return Some(found);
            }
        }
    }
    None
}

fn ensure_complete_content_types_manifest(
    parts: &mut BTreeMap<String, Vec<u8>>,
    xml_limits: &XmlLimits,
    actions: &mut Vec<String>,
) {
    if parts.contains_key("[Content_Types].xml") {
        if let Some(raw) = parts.get("[Content_Types].xml") {
            if docx4_xml::parse_xml_bytes(raw, xml_limits).is_ok() {
                return;
            }
        }
    }

    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Default Extension=\"png\" ContentType=\"image/png\"/>\
<Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
<Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>",
    );

    if parts.contains_key("word/document.xml") {
        xml.push_str("<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>");
    }
    if parts.contains_key("word/styles.xml") {
        xml.push_str("<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>");
    }
    if parts.contains_key("word/numbering.xml") {
        xml.push_str("<Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>");
    }
    if parts.contains_key("word/settings.xml") {
        xml.push_str("<Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>");
    }
    xml.push_str("</Types>");

    parts.insert("[Content_Types].xml".to_string(), xml.into_bytes());
    actions.push("[Content_Types].xml: synthesized valid OPC ContentTypes manifest".to_string());
}

pub fn repair_improves_or_preserves_tier(res: &SurgicalRepairResult) -> bool {
    res.after_report.worst_tier <= res.before_report.worst_tier
        && res.after_report.worst_tier != WordConformanceTier::OpenRefusedFatal
}
