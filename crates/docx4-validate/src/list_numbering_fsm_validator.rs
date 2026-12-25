use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::{BTreeMap, BTreeSet};

const VALID_ST_NUMBER_FORMATS: &[&str] = &[
    "aiueo",
    "aiueoFullWidth",
    "arabicAbjad",
    "arabicAlpha",
    "bahtText",
    "bullet",
    "cardinalText",
    "chicago",
    "chineseCounting",
    "chineseCountingThousand",
    "chineseLegalSimplified",
    "chosung",
    "custom",
    "decimal",
    "decimalEnclosedCircle",
    "decimalEnclosedCircleChinese",
    "decimalEnclosedFullstop",
    "decimalEnclosedParen",
    "decimalFullWidth",
    "decimalFullWidth2",
    "decimalHalfWidth",
    "decimalZero",
    "dollarText",
    "ganada",
    "hebrew1",
    "hebrew2",
    "hex",
    "hindiConsonants",
    "hindiCounting",
    "hindiNumbers",
    "hindiVowels",
    "ideographDigital",
    "ideographEnclosedCircle",
    "ideographLegalTraditional",
    "ideographTraditional",
    "ideographZodiac",
    "ideographZodiacTraditional",
    "iroha",
    "irohaFullWidth",
    "japaneseCounting",
    "japaneseDigitalTenThousand",
    "japaneseLegal",
    "koreanCounting",
    "koreanDigital",
    "koreanDigital2",
    "koreanLegal",
    "lowerLetter",
    "lowerRoman",
    "none",
    "numberInDash",
    "ordinal",
    "ordinalText",
    "russianLower",
    "russianUpper",
    "taiwaneseCounting",
    "taiwaneseCountingThousand",
    "taiwaneseDigital",
    "thaiCounting",
    "thaiLetters",
    "thaiNumbers",
    "upperLetter",
    "upperRoman",
    "vietnameseCounting",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListNumberingFsmAudit {
    pub pic_bullets_defined: usize,
    pub abstract_nums_inspected: usize,
    pub levels_inspected: usize,
    pub lvl_text_placeholders_checked: usize,
    pub num_overrides_inspected: usize,
    pub style_links_checked: usize,
}

pub fn validate_list_numbering_state_machine(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> ListNumberingFsmAudit {
    let mut audit = ListNumberingFsmAudit::default();
    let num_bytes = match pkg.part_bytes("word/numbering.xml") {
        Some(b) => b,
        None => return audit,
    };
    let doc = match docx4_xml::parse_xml_bytes(num_bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return audit,
    };
    if doc.root.local_name() != "numbering" {
        rep.push(
            "NUM_WRONG_ROOT_ELEMENT",
            WordConformanceTier::EditRefusedCorrupt,
            Some("word/numbering.xml".to_string()),
            format!("expected <w:numbering> root, got <{}>", doc.root.qname),
        );
        return audit;
    }

    let known_numbering_styles = collect_numbering_type_styles(pkg, xml_limits);
    let mut pic_bullet_ids = BTreeSet::new();

    for pb in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "numPicBullet")
    {
        if let Some(raw) = pb
            .attr("w:numPicBulletId")
            .or_else(|| pb.attr_by_local("numPicBulletId"))
        {
            match raw.parse::<i32>() {
                Ok(id) => {
                    audit.pic_bullets_defined += 1;
                    if !pic_bullet_ids.insert(id) {
                        rep.push(
                            "NUM_DUPLICATE_PICBULLET_ID",
                            WordConformanceTier::Warning,
                            Some("word/numbering.xml".to_string()),
                            format!("duplicate w:numPicBulletId={}", id),
                        );
                    }
                }
                Err(_) => {
                    rep.push(
                        "NUM_NON_INT_PICBULLET_ID",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some("word/numbering.xml".to_string()),
                        format!("non-integer w:numPicBulletId='{}'", raw),
                    );
                }
            }
        }
    }

    let mut abstract_levels: BTreeMap<i32, BTreeSet<i32>> = BTreeMap::new();
    for abs in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "abstractNum")
    {
        audit.abstract_nums_inspected += 1;
        inspect_abstract_num_fsm(
            abs,
            &pic_bullet_ids,
            &known_numbering_styles,
            strict_mode,
            &mut abstract_levels,
            &mut audit,
            rep,
        );
    }

    for num_el in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "num")
    {
        inspect_num_instance_overrides(num_el, &pic_bullet_ids, strict_mode, &mut audit, rep);
    }

    audit
}

fn collect_numbering_type_styles(pkg: &OpcPackage, xml_limits: &XmlLimits) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    if let Some(bytes) = pkg.part_bytes("word/styles.xml") {
        if let Ok(doc) = docx4_xml::parse_xml_bytes(bytes, xml_limits) {
            for st in doc
                .root
                .child_elements()
                .filter(|c| c.local_name() == "style")
            {
                if let Some(sid) = st.attr("w:styleId").or_else(|| st.attr_by_local("styleId")) {
                    set.insert(sid.to_string());
                }
            }
        }
    }
    set
}

fn inspect_abstract_num_fsm(
    abs: &XmlElement,
    pic_bullet_ids: &BTreeSet<i32>,
    known_styles: &BTreeSet<String>,
    strict_mode: bool,
    abstract_levels: &mut BTreeMap<i32, BTreeSet<i32>>,
    audit: &mut ListNumberingFsmAudit,
    rep: &mut ValidationReport,
) {
    let aid = abs
        .attr("w:abstractNumId")
        .or_else(|| abs.attr_by_local("abstractNumId"))
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(-1);

    let mut seen_lvls = BTreeSet::new();
    for c in abs.child_elements() {
        match c.local_name() {
            "multiLevelType" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(v, "singleLevel" | "multilevel" | "hybridMultilevel") {
                        rep.push(
                            "NUM_INVALID_MULTILEVEL_TYPE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/numbering.xml".to_string()),
                            format!("invalid w:multiLevelType val='{}'", v),
                        );
                    }
                }
            }
            "nsid" | "tmpl" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if v.len() != 8 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                        rep.push(
                            "NUM_INVALID_HEX8_TAG",
                            WordConformanceTier::Warning,
                            Some("word/numbering.xml".to_string()),
                            format!(
                                "w:{} val='{}' must be 8 hexadecimal digits",
                                c.local_name(),
                                v
                            ),
                        );
                    }
                }
            }
            "styleLink" | "numStyleLink" => {
                audit.style_links_checked += 1;
                if let Some(sid) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !known_styles.is_empty() && !known_styles.contains(sid) && strict_mode {
                        rep.push(
                            "NUM_DANGLING_STYLE_LINK",
                            WordConformanceTier::Warning,
                            Some("word/numbering.xml".to_string()),
                            format!("w:{} references undefined style '{}'", c.local_name(), sid),
                        );
                    }
                }
            }
            "lvl" => {
                audit.levels_inspected += 1;
                if let Some(ilvl) =
                    inspect_single_level_def(c, pic_bullet_ids, strict_mode, audit, rep)
                {
                    seen_lvls.insert(ilvl);
                }
            }
            _ => {}
        }
    }
    if aid >= 0 {
        abstract_levels.insert(aid, seen_lvls);
    }
}

fn inspect_single_level_def(
    lvl: &XmlElement,
    pic_bullet_ids: &BTreeSet<i32>,
    strict_mode: bool,
    audit: &mut ListNumberingFsmAudit,
    rep: &mut ValidationReport,
) -> Option<i32> {
    let ilvl = lvl
        .attr("w:ilvl")
        .or_else(|| lvl.attr_by_local("ilvl"))
        .and_then(|s| s.parse::<i32>().ok())?;

    let mut num_fmt = "decimal";
    for c in lvl.child_elements() {
        match c.local_name() {
            "start" => {
                if let Some(raw) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if let Ok(st) = raw.parse::<i64>() {
                        if st < 0 {
                            rep.push(
                                "NUM_NEGATIVE_LEVEL_START",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some("word/numbering.xml".to_string()),
                                format!("w:lvl ilvl={} has negative w:start={}", ilvl, st),
                            );
                        }
                    }
                }
            }
            "numFmt" => {
                if let Some(fmt) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    num_fmt = fmt;
                    if VALID_ST_NUMBER_FORMATS.binary_search(&fmt).is_err() {
                        rep.push(
                            "NUM_UNKNOWN_NUMBER_FORMAT",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/numbering.xml".to_string()),
                            format!("unknown ST_NumberFormat '{}' on ilvl={}", fmt, ilvl),
                        );
                    }
                }
            }
            "lvlRestart" => {
                if let Some(raw) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    match raw.parse::<i32>() {
                        Ok(r) if (0..=9).contains(&r) => {}
                        _ => {
                            rep.push(
                                "NUM_LVLRESTART_OUT_OF_RANGE",
                                WordConformanceTier::Warning,
                                Some("word/numbering.xml".to_string()),
                                format!("w:lvlRestart val='{}' outside [0..9]", raw),
                            );
                        }
                    }
                }
            }
            "suff" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(v, "tab" | "space" | "nothing") {
                        rep.push(
                            "NUM_INVALID_SUFFIX_ENUM",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/numbering.xml".to_string()),
                            format!("invalid w:suff val='{}'", v),
                        );
                    }
                }
            }
            "lvlJc" => {
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(v, "left" | "center" | "right" | "start" | "end" | "both") {
                        rep.push(
                            "NUM_INVALID_LVLJC",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some("word/numbering.xml".to_string()),
                            format!("invalid w:lvlJc val='{}'", v),
                        );
                    }
                }
            }
            "lvlPicBulletId" => {
                if let Some(raw) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if let Ok(pbid) = raw.parse::<i32>() {
                        if !pic_bullet_ids.contains(&pbid) {
                            rep.push(
                                "NUM_DANGLING_PICBULLET_REF",
                                WordConformanceTier::ContentLoss,
                                Some("word/numbering.xml".to_string()),
                                format!("w:lvlPicBulletId val={} missing from w:numPicBullet definitions", pbid),
                            );
                        }
                    }
                }
            }
            "lvlText" => {
                if let Some(txt) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    validate_lvl_text_placeholders(txt, ilvl, num_fmt, strict_mode, audit, rep);
                }
            }
            _ => {}
        }
    }

    Some(ilvl)
}

pub fn validate_lvl_text_placeholders(
    lvl_text: &str,
    current_ilvl: i32,
    num_fmt: &str,
    strict_mode: bool,
    audit: &mut ListNumberingFsmAudit,
    rep: &mut ValidationReport,
) {
    let bytes = lvl_text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if next == b'%' {
                i += 2;
                continue;
            }
            if next.is_ascii_digit() {
                audit.lvl_text_placeholders_checked += 1;
                let ref_one_based = (next - b'0') as i32;
                if ref_one_based == 0 {
                    rep.push(
                        "NUM_LVLTEXT_ZERO_PLACEHOLDER",
                        WordConformanceTier::Warning,
                        Some("word/numbering.xml".to_string()),
                        format!(
                            "w:lvlText '{}' contains invalid '%0' placeholder (levels are %1..%9)",
                            lvl_text
                        ),
                    );
                } else if strict_mode && num_fmt != "bullet" && (ref_one_based - 1) > current_ilvl {
                    rep.push(
                        "NUM_LVLTEXT_HIGHER_LEVEL_REF",
                        WordConformanceTier::Warning,
                        Some("word/numbering.xml".to_string()),
                        format!(
                            "w:lvl ilvl={} lvlText '{}' references deeper level %{}",
                            current_ilvl, lvl_text, ref_one_based
                        ),
                    );
                }
                i += 2;
                continue;
            }
        }
        i += 1;
    }
}

fn inspect_num_instance_overrides(
    num_el: &XmlElement,
    pic_bullet_ids: &BTreeSet<i32>,
    strict_mode: bool,
    audit: &mut ListNumberingFsmAudit,
    rep: &mut ValidationReport,
) {
    let mut seen_override_lvls = BTreeSet::new();
    for ov in num_el
        .child_elements()
        .filter(|c| c.local_name() == "lvlOverride")
    {
        audit.num_overrides_inspected += 1;
        let ilvl = match ov
            .attr("w:ilvl")
            .or_else(|| ov.attr_by_local("ilvl"))
            .and_then(|s| s.parse::<i32>().ok())
        {
            Some(v) if (0..=8).contains(&v) => v,
            Some(v) => {
                rep.push(
                    "NUM_OVERRIDE_ILVL_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/numbering.xml".to_string()),
                    format!("w:lvlOverride ilvl={} outside [0..8]", v),
                );
                continue;
            }
            None => {
                rep.push(
                    "NUM_OVERRIDE_MISSING_ILVL",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some("word/numbering.xml".to_string()),
                    "<w:lvlOverride> missing required w:ilvl",
                );
                continue;
            }
        };

        if !seen_override_lvls.insert(ilvl) {
            rep.push(
                "NUM_DUPLICATE_LVLOVERRIDE",
                WordConformanceTier::Warning,
                Some("word/numbering.xml".to_string()),
                format!("duplicate w:lvlOverride for ilvl={}", ilvl),
            );
        }

        for sub in ov.child_elements() {
            if sub.local_name() == "startOverride" {
                if let Some(raw) = sub.attr("w:val").or_else(|| sub.attr_by_local("val")) {
                    if let Ok(st) = raw.parse::<i64>() {
                        if st < 0 {
                            rep.push(
                                "NUM_NEGATIVE_STARTOVERRIDE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some("word/numbering.xml".to_string()),
                                format!("negative w:startOverride val={}", st),
                            );
                        }
                    }
                }
            } else if sub.local_name() == "lvl" {
                let _ = inspect_single_level_def(sub, pic_bullet_ids, strict_mode, audit, rep);
            }
        }
    }
}
