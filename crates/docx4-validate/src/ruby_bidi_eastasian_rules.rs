use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RubyBidiEastAsianAudit {
    pub ruby_elements_checked: usize,
    pub east_asian_layouts_checked: usize,
    pub bidi_paragraphs_counted: usize,
    pub rtl_runs_counted: usize,
    pub directional_overrides_counted: usize,
    pub lang_tags_validated: usize,
    pub text_directions_checked: usize,
}

const VALID_TEXT_DIRECTIONS: &[&str] = &[
    "btLr", "lr", "lrTb", "lrTbV", "lrV", "rl", "rlV", "tb", "tbLrV", "tbRl", "tbRlV", "tbV",
];

const VALID_RUBY_ALIGNMENTS: &[&str] = &[
    "center",
    "distributeLetter",
    "distributeSpace",
    "left",
    "right",
    "rightVertical",
];

pub fn validate_ruby_bidi_and_east_asian_rules(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> RubyBidiEastAsianAudit {
    let mut audit = RubyBidiEastAsianAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_ruby_bidi_tree(&doc.root, part_name, &mut audit, rep);
    }

    audit
}

fn walk_ruby_bidi_tree(
    root: &XmlElement,
    part_name: &str,
    audit: &mut RubyBidiEastAsianAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if (if el.prefix().is_empty() {
            "w"
        } else {
            el.prefix()
        }) == "w"
        {
            match el.local_name() {
                "ruby" => {
                    audit.ruby_elements_checked += 1;
                    validate_ruby_construct(el, part_name, rep);
                }
                "eastAsianLayout" => {
                    audit.east_asian_layouts_checked += 1;
                    validate_east_asian_layout(el, part_name, rep);
                }
                "bidi" => {
                    audit.bidi_paragraphs_counted += 1;
                }
                "rtl" => {
                    audit.rtl_runs_counted += 1;
                }
                "dir" | "bdo" => {
                    audit.directional_overrides_counted += 1;
                    validate_dir_bdo_element(el, part_name, rep);
                }
                "lang" | "themeFontLang" => {
                    audit.lang_tags_validated += 1;
                    validate_lang_attributes(el, part_name, rep);
                }
                "textDirection" => {
                    audit.text_directions_checked += 1;
                    if let Some(v) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
                        if VALID_TEXT_DIRECTIONS.binary_search(&v).is_err() {
                            rep.push(
                                "EA_INVALID_TEXT_DIRECTION",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("invalid w:textDirection val='{}'", v),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn validate_ruby_construct(ruby: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let mut has_pr = false;
    let mut has_rt = false;
    let mut has_base = false;

    for c in ruby.child_elements() {
        match c.local_name() {
            "rubyPr" => {
                has_pr = true;
                validate_ruby_pr(c, part_name, rep);
            }
            "rt" => {
                has_rt = true;
                if c.child_elements()
                    .any(|sub| matches!(sub.local_name(), "tbl" | "p" | "ruby"))
                {
                    rep.push(
                        "RUBY_FORBIDDEN_BLOCK_IN_RT",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<w:rt> cannot contain nested paragraphs, tables, or ruby constructs",
                    );
                }
            }
            "rubyBase" => {
                has_base = true;
                if c.child_elements()
                    .any(|sub| matches!(sub.local_name(), "tbl" | "p" | "ruby"))
                {
                    rep.push(
                        "RUBY_FORBIDDEN_BLOCK_IN_BASE",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<w:rubyBase> cannot contain nested paragraphs, tables, or ruby constructs",
                    );
                }
            }
            _ => {}
        }
    }

    if !has_pr || !has_rt || !has_base {
        rep.push(
            "RUBY_INCOMPLETE_TRIPLET",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<w:ruby> requires <w:rubyPr>, <w:rt>, and <w:rubyBase>",
        );
    }
}

fn validate_ruby_pr(pr: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let mut has_align = false;
    let mut has_hps = false;
    let mut has_hps_raise = false;
    let mut has_hps_base = false;
    let mut has_lid = false;

    for c in pr.child_elements() {
        match c.local_name() {
            "rubyAlign" => {
                has_align = true;
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if VALID_RUBY_ALIGNMENTS.binary_search(&v).is_err() {
                        rep.push(
                            "RUBY_INVALID_ALIGNMENT",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:rubyAlign val='{}'", v),
                        );
                    }
                }
            }
            "hps" => {
                has_hps = true;
                verify_positive_half_points(c, part_name, "RUBY_INVALID_HPS", rep);
            }
            "hpsRaise" => {
                has_hps_raise = true;
                verify_positive_half_points(c, part_name, "RUBY_INVALID_HPS_RAISE", rep);
            }
            "hpsBaseText" => {
                has_hps_base = true;
                verify_positive_half_points(c, part_name, "RUBY_INVALID_HPS_BASE", rep);
            }
            "lid" => {
                has_lid = true;
                if let Some(v) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !is_valid_bcp47_or_hex_lcid(v) {
                        rep.push(
                            "RUBY_INVALID_LID",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("invalid w:rubyPr w:lid val='{}'", v),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    if !(has_align && has_hps && has_hps_raise && has_hps_base && has_lid) {
        rep.push(
            "RUBY_MISSING_REQUIRED_PR_CHILD",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:rubyPr> missing one of rubyAlign, hps, hpsRaise, hpsBaseText, or lid",
        );
    }
}

fn verify_positive_half_points(
    el: &XmlElement,
    part_name: &str,
    code: &'static str,
    rep: &mut ValidationReport,
) {
    if let Some(raw) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
        let trimmed = raw.strip_suffix("pt").unwrap_or(raw);
        match trimmed.parse::<f64>() {
            Ok(v) if v > 0.0 => {}
            _ => {
                rep.push(
                    code,
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("<{}> val='{}' must be positive measurement", el.qname, raw),
                );
            }
        }
    }
}

fn validate_east_asian_layout(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(br) = el
        .attr("w:combineBrackets")
        .or_else(|| el.attr_by_local("combineBrackets"))
    {
        if !matches!(br, "none" | "round" | "square" | "angle" | "curly") {
            rep.push(
                "EA_INVALID_COMBINE_BRACKETS",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:combineBrackets='{}'", br),
            );
        }
    }
}

fn validate_dir_bdo_element(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(v) = el.attr("w:val").or_else(|| el.attr_by_local("val")) {
        if !matches!(v, "ltr" | "rtl") {
            rep.push(
                "BIDI_INVALID_DIR_VAL",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid <{}> w:val='{}' (expected ltr or rtl)", el.qname, v),
            );
        }
    }
}

fn validate_lang_attributes(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    for key in ["val", "eastAsia", "bidi"] {
        let q = format!("w:{}", key);
        if let Some(tag) = el.attr(&q).or_else(|| el.attr_by_local(key)) {
            if !tag.is_empty() && !is_valid_bcp47_or_hex_lcid(tag) {
                rep.push(
                    "LANG_INVALID_BCP47_TAG",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("malformed language tag {}='{}'", key, tag),
                );
            }
        }
    }
}

pub fn is_valid_bcp47_or_hex_lcid(tag: &str) -> bool {
    if tag.len() == 4 && tag.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    let subtags: Vec<&str> = tag.split('-').collect();
    if subtags.is_empty() || subtags[0].len() < 2 || subtags[0].len() > 8 {
        return false;
    }
    if !subtags[0].bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    for sub in &subtags[1..] {
        if sub.is_empty() || sub.len() > 8 || !sub.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return false;
        }
    }
    true
}
