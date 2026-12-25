use crate::field_rules::{parse_field_instruction, tokenize_field_tokens, ParsedFieldInstruction};
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const VALID_GENERAL_FORMAT_SWITCHES: &[&str] = &[
    "ALPHABETIC",
    "ARABIC",
    " ARABICDASH",
    "ARABICDASH",
    "CARDTEXT",
    "CAPS",
    "CHARFORMAT",
    "DOLLARTEXT",
    "FIRSTCAP",
    "HEX",
    "KANJINUM1",
    "KANJINUM2",
    "KANJINUM3",
    "LOWER",
    "MERGEFORMAT",
    "MERGEFORMATINET",
    "ORDINAL",
    "ORDTEXT",
    "ROMAN",
    "SBCHAR",
    "DBCHAR",
    "UPPER",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldSwitchSyntaxAudit {
    pub instructions_analyzed: usize,
    pub general_switches_checked: usize,
    pub numeric_pictures_checked: usize,
    pub datetime_pictures_checked: usize,
    pub toc_switches_checked: usize,
    pub conditional_if_fields_checked: usize,
    pub seq_fields_checked: usize,
}

pub fn validate_field_switches_and_pictures(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> FieldSwitchSyntaxAudit {
    let mut audit = FieldSwitchSyntaxAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_part_field_instructions(&doc.root, part_name, strict_mode, &mut audit, rep);
    }

    audit
}

fn walk_part_field_instructions(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut FieldSwitchSyntaxAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    let mut in_instr = false;
    let mut buf = String::new();

    while let Some(el) = stack.pop() {
        match el.local_name() {
            "fldSimple" => {
                if let Some(raw) = el.attr("w:instr").or_else(|| el.attr_by_local("instr")) {
                    analyze_single_instruction(raw, part_name, strict_mode, audit, rep);
                }
            }
            "fldChar" => match el
                .attr("w:fldCharType")
                .or_else(|| el.attr_by_local("fldCharType"))
            {
                Some("begin") => {
                    buf.clear();
                    in_instr = true;
                }
                Some("separate") | Some("end") => {
                    if in_instr && !buf.trim().is_empty() {
                        analyze_single_instruction(&buf, part_name, strict_mode, audit, rep);
                    }
                    in_instr = false;
                    buf.clear();
                }
                _ => {}
            },
            "instrText" if in_instr => {
                buf.push_str(&el.text_concat());
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push(c);
        }
    }
}

pub fn analyze_single_instruction(
    raw: &str,
    part_name: &str,
    strict_mode: bool,
    audit: &mut FieldSwitchSyntaxAudit,
    rep: &mut ValidationReport,
) {
    let tokens = tokenize_field_tokens(raw);
    let parsed = match parse_field_instruction(&tokens.join(" ")) {
        Some(p) => p,
        None => return,
    };
    audit.instructions_analyzed += 1;

    for (sw, arg_opt) in &parsed.switches {
        match sw.as_str() {
            "\\*" => {
                audit.general_switches_checked += 1;
                match arg_opt {
                    Some(fmt) => {
                        let up = fmt.trim().to_ascii_uppercase();
                        if !VALID_GENERAL_FORMAT_SWITCHES.iter().any(|k| k.trim() == up) {
                            rep.push(
                                "FIELD_UNKNOWN_GENERAL_FORMAT_SWITCH",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("unknown \\* general format switch '{}'", fmt),
                            );
                        }
                    }
                    None => {
                        rep.push(
                            "FIELD_EMPTY_GENERAL_FORMAT_SWITCH",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "\\* switch missing format keyword argument",
                        );
                    }
                }
            }
            "\\#" => {
                audit.numeric_pictures_checked += 1;
                match arg_opt {
                    Some(pic) => validate_numeric_picture_pattern(pic, part_name, rep),
                    None => {
                        rep.push(
                            "FIELD_EMPTY_NUMERIC_PICTURE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "\\# numeric picture switch missing pattern string",
                        );
                    }
                }
            }
            "\\@" => {
                audit.datetime_pictures_checked += 1;
                match arg_opt {
                    Some(pic) => validate_datetime_picture_pattern(pic, part_name, rep),
                    None => {
                        rep.push(
                            "FIELD_EMPTY_DATETIME_PICTURE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            "\\@ date/time picture switch missing pattern string",
                        );
                    }
                }
            }
            _ => {}
        }
    }

    validate_keyword_specific_switches(&parsed, part_name, strict_mode, audit, rep);
}

pub fn validate_numeric_picture_pattern(pic: &str, part_name: &str, rep: &mut ValidationReport) {
    let sections: Vec<&str> = pic.split(';').collect();
    if sections.len() > 3 {
        rep.push(
            "FIELD_NUMERIC_PIC_TOO_MANY_SECTIONS",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!(
                "numeric picture '{}' has {} ';'-separated sections (max 3: pos;neg;zero)",
                pic,
                sections.len()
            ),
        );
    }
    for sec in sections {
        let has_placeholder = sec.chars().any(|c| matches!(c, '0' | '#' | 'x' | 'X'));
        if !sec.trim().is_empty() && !has_placeholder && !sec.contains('\'') {
            let _ = sec;
        }
    }
}

pub fn validate_datetime_picture_pattern(pic: &str, part_name: &str, rep: &mut ValidationReport) {
    let mut in_single_quote = false;
    for ch in pic.chars() {
        if ch == '\'' {
            in_single_quote = !in_single_quote;
        }
    }
    if in_single_quote {
        rep.push(
            "FIELD_DATETIME_PIC_UNCLOSED_QUOTE",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!(
                "date/time picture '{}' contains unclosed literal quote",
                pic
            ),
        );
    }
}

fn validate_keyword_specific_switches(
    parsed: &ParsedFieldInstruction,
    part_name: &str,
    strict_mode: bool,
    audit: &mut FieldSwitchSyntaxAudit,
    rep: &mut ValidationReport,
) {
    match parsed.keyword.as_str() {
        "TOC" => {
            audit.toc_switches_checked += 1;
            for (sw, arg) in &parsed.switches {
                if sw == "\\o" {
                    if let Some(range_str) = arg {
                        if !is_valid_toc_outline_range(range_str) {
                            rep.push(
                                "FIELD_TOC_INVALID_OUTLINE_RANGE",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!(
                                    "invalid TOC \\o outline range '{}' (expected e.g. 1-3)",
                                    range_str
                                ),
                            );
                        }
                    }
                }
            }
        }
        "IF" => {
            audit.conditional_if_fields_checked += 1;
            if parsed.positional_args.len() < 3 && strict_mode {
                rep.push(
                    "FIELD_IF_INSUFFICIENT_OPERANDS",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "IF field requires comparison operands and true-branch text",
                );
            }
        }
        "SEQ" => {
            audit.seq_fields_checked += 1;
            if parsed.positional_args.is_empty() {
                rep.push(
                    "FIELD_SEQ_MISSING_IDENTIFIER",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    "SEQ field missing required sequence identifier name",
                );
            }
        }
        "MERGEFIELD" if parsed.positional_args.is_empty() => {
            rep.push(
                "FIELD_MERGEFIELD_MISSING_COLUMN",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                "MERGEFIELD missing required column name",
            );
        }
        _ => {}
    }
}

fn is_valid_toc_outline_range(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return true;
    }
    let (lo_s, hi_s) = match trimmed.split_once('-') {
        Some((a, b)) => (a.trim(), b.trim()),
        None => return false,
    };
    match (lo_s.parse::<u8>(), hi_s.parse::<u8>()) {
        (Ok(lo), Ok(hi)) => (1..=9).contains(&lo) && (1..=9).contains(&hi) && lo <= hi,
        _ => false,
    }
}
