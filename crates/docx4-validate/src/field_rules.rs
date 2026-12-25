// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_xml::XmlElement;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedFieldInstruction {
    pub keyword: String,
    pub positional_args: Vec<String>,
    pub switches: Vec<(String, Option<String>)>,
    pub is_formula: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveFieldFrame {
    pub seen_separate: bool,
    pub instr_buffer: String,
}

#[derive(Debug, Clone, Default)]
pub struct StoryFieldAudit {
    pub total_complex_fields: usize,
    pub total_simple_fields: usize,
    pub max_nesting_depth: usize,
    pub instructions: Vec<ParsedFieldInstruction>,
    pub duplicate_separates: usize,
    pub instr_after_separate: usize,
    pub orphan_instr_runs: usize,
    pub formula_syntax_errors: Vec<String>,
    pub disallowed_story_fields: Vec<String>,
}

pub fn tokenize_field_tokens(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = raw.trim().chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] == '"' {
            i += 1;
            let mut buf = String::new();
            while i < chars.len() {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    buf.push(chars[i + 1]);
                    i += 2;
                } else if chars[i] == '"' {
                    i += 1;
                    break;
                } else {
                    buf.push(chars[i]);
                    i += 1;
                }
            }
            tokens.push(buf);
        } else if chars[i] == '\\' && i + 1 < chars.len() {
            let mut sw = String::from("\\");
            sw.push(chars[i + 1]);
            i += 2;
            while i < chars.len() && chars[i].is_ascii_alphabetic() && sw.len() < 4 {
                let c = sw.chars().nth(1).unwrap_or(' ');
                if matches!(c, '*' | '#' | '@' | '!') {
                    break;
                }
                sw.push(chars[i]);
                i += 1;
            }
            tokens.push(sw);
        } else {
            let mut buf = String::new();
            while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '"' {
                buf.push(chars[i]);
                i += 1;
            }
            tokens.push(buf);
        }
    }
    tokens
}

pub fn parse_field_instruction(raw: &str) -> Option<ParsedFieldInstruction> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(expr) = trimmed.strip_prefix('=') {
        return Some(ParsedFieldInstruction {
            keyword: "=".to_string(),
            positional_args: vec![expr.trim().to_string()],
            switches: Vec::new(),
            is_formula: true,
        });
    }
    let toks = tokenize_field_tokens(trimmed);
    let first = toks.first()?;
    let keyword = first.to_ascii_uppercase();
    let mut positional_args = Vec::new();
    let mut switches = Vec::new();
    let mut idx = 1usize;
    while idx < toks.len() {
        let t = &toks[idx];
        if t.starts_with('\\') {
            let takes_arg = matches!(
                t.as_str(),
                "\\*"
                    | "\\#"
                    | "\\@"
                    | "\\o"
                    | "\\h"
                    | "\\u"
                    | "\\t"
                    | "\\l"
                    | "\\b"
                    | "\\f"
                    | "\\d"
                    | "\\s"
                    | "\\c"
                    | "\\e"
                    | "\\g"
                    | "\\p"
                    | "\\r"
            );
            if takes_arg && idx + 1 < toks.len() && !toks[idx + 1].starts_with('\\') {
                switches.push((t.clone(), Some(toks[idx + 1].clone())));
                idx += 2;
            } else {
                switches.push((t.clone(), None));
                idx += 1;
            }
        } else {
            positional_args.push(t.clone());
            idx += 1;
        }
    }
    Some(ParsedFieldInstruction {
        keyword,
        positional_args,
        switches,
        is_formula: false,
    })
}

pub fn is_known_word_field_keyword(kw: &str) -> bool {
    matches!(
        kw,
        "=" | "ADDIN"
            | "ADDRESSBLOCK"
            | "ADVANCE"
            | "ASK"
            | "AUTHOR"
            | "AUTONUM"
            | "AUTONUMLGL"
            | "AUTONUMOUT"
            | "AUTOTEXT"
            | "AUTOTEXTLIST"
            | "BARCODE"
            | "BIBLIOGRAPHY"
            | "BIDIOUTLINE"
            | "CITATION"
            | "COMMENTS"
            | "COMPARE"
            | "CREATEDATE"
            | "DATABASE"
            | "DATE"
            | "DOCPROPERTY"
            | "DOCVARIABLE"
            | "EDITTIME"
            | "EMBED"
            | "EQ"
            | "FILENAME"
            | "FILESIZE"
            | "FILLIN"
            | "FORMCHECKBOX"
            | "FORMDROPDOWN"
            | "FORMTEXT"
            | "GOTOBUTTON"
            | "GREETINGLINE"
            | "HYPERLINK"
            | "IF"
            | "INCLUDEPICTURE"
            | "INCLUDETEXT"
            | "INDEX"
            | "INFO"
            | "KEYWORDS"
            | "LASTSAVEDBY"
            | "LINK"
            | "LISTNUM"
            | "MACROBUTTON"
            | "MERGEFIELD"
            | "MERGEREC"
            | "MERGESEQ"
            | "NEXT"
            | "NEXTIF"
            | "NOTEREF"
            | "NUMCHARS"
            | "NUMPAGES"
            | "NUMWORDS"
            | "PAGE"
            | "PAGEREF"
            | "PRINT"
            | "PRINTDATE"
            | "PRIVATE"
            | "QUOTE"
            | "RD"
            | "REF"
            | "REVNUM"
            | "SAVEDATE"
            | "SECTION"
            | "SECTIONPAGES"
            | "SEQ"
            | "SET"
            | "SKIPIF"
            | "STYLEREF"
            | "SUBJECT"
            | "SYMBOL"
            | "TA"
            | "TC"
            | "TEMPLATE"
            | "TIME"
            | "TITLE"
            | "TOA"
            | "TOC"
            | "USERADDRESS"
            | "USERINITIALS"
            | "USERNAME"
            | "XE"
    )
}

pub fn validate_formula_expression(expr: &str) -> Result<(), &'static str> {
    let s = expr.trim();
    if s.is_empty() {
        return Err("empty formula expression after '='");
    }
    let mut paren_depth = 0i32;
    for ch in s.chars() {
        match ch {
            '(' => paren_depth += 1,
            ')' => {
                paren_depth -= 1;
                if paren_depth < 0 {
                    return Err("unbalanced closing parenthesis in field formula");
                }
            }
            _ => {}
        }
    }
    if paren_depth != 0 {
        return Err("unclosed parenthesis in field formula");
    }
    Ok(())
}

pub fn audit_story_fields(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    emit_balance_errors: bool,
    rep: &mut ValidationReport,
) -> StoryFieldAudit {
    let mut audit = StoryFieldAudit::default();
    let mut frames: Vec<ActiveFieldFrame> = Vec::new();
    let is_note_or_comment = part_name.ends_with("/footnotes.xml")
        || part_name.ends_with("/endnotes.xml")
        || part_name.ends_with("/comments.xml");
    let is_hdr_ftr = part_name.contains("/header") || part_name.contains("/footer");

    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "fldSimple" => {
                audit.total_simple_fields += 1;
                if let Some(instr) = el.attr("w:instr").or_else(|| el.attr("instr")) {
                    inspect_completed_instruction(
                        instr,
                        part_name,
                        is_note_or_comment,
                        is_hdr_ftr,
                        strict_mode,
                        &mut audit,
                        rep,
                    );
                }
            }
            "fldChar" => match el.attr("w:fldCharType").or_else(|| el.attr("fldCharType")) {
                Some("begin") => {
                    frames.push(ActiveFieldFrame {
                        seen_separate: false,
                        instr_buffer: String::new(),
                    });
                    audit.total_complex_fields += 1;
                    if frames.len() > audit.max_nesting_depth {
                        audit.max_nesting_depth = frames.len();
                    }
                }
                Some("separate") => match frames.last_mut() {
                    Some(top) => {
                        if top.seen_separate {
                            audit.duplicate_separates += 1;
                            rep.push(
                                "FIELD_DUPLICATE_SEPARATE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                "multiple w:fldChar separate markers inside single field",
                            );
                        }
                        top.seen_separate = true;
                    }
                    None => {
                        audit.duplicate_separates += 1;
                        rep.push(
                            "FIELD_ORPHAN_SEPARATE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            "w:fldChar separate without matching begin",
                        );
                    }
                },
                Some("end") => match frames.pop() {
                    Some(done) => {
                        inspect_completed_instruction(
                            &done.instr_buffer,
                            part_name,
                            is_note_or_comment,
                            is_hdr_ftr,
                            strict_mode,
                            &mut audit,
                            rep,
                        );
                    }
                    None => {
                        if emit_balance_errors {
                            rep.push(
                                "FIELD_UNBALANCED_END",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                "w:fldChar end without matching begin",
                            );
                        }
                    }
                },
                _ => {}
            },
            "instrText" | "delInstrText" => {
                let txt = collect_el_text(el);
                match frames.last_mut() {
                    Some(top) => {
                        if top.seen_separate {
                            audit.instr_after_separate += 1;
                            if strict_mode {
                                rep.push(
                                    "FIELD_INSTR_AFTER_SEPARATE",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    "w:instrText placed after w:fldChar separate marker",
                                );
                            }
                        } else {
                            top.instr_buffer.push_str(&txt);
                        }
                    }
                    None => {
                        audit.orphan_instr_runs += 1;
                        if strict_mode {
                            rep.push(
                                "FIELD_ORPHAN_INSTRTEXT",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                "w:instrText outside any active w:fldChar begin..end range",
                            );
                        }
                    }
                }
            }
            _ => {}
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for ch in children.into_iter().rev() {
            stack.push(ch);
        }
    }

    if !frames.is_empty() && emit_balance_errors {
        rep.push(
            "FIELD_UNBALANCED_BEGIN",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("{} unclosed w:fldChar begin marker(s)", frames.len()),
        );
    }

    audit
}

fn inspect_completed_instruction(
    raw_instr: &str,
    part_name: &str,
    is_note_or_comment: bool,
    is_hdr_ftr: bool,
    strict_mode: bool,
    audit: &mut StoryFieldAudit,
    rep: &mut ValidationReport,
) {
    let parsed = match parse_field_instruction(raw_instr) {
        Some(p) => p,
        None => return,
    };

    if parsed.is_formula {
        if let Some(expr) = parsed.positional_args.first() {
            if let Err(err) = validate_formula_expression(expr) {
                audit
                    .formula_syntax_errors
                    .push(format!("{}: {}", expr, err));
                if strict_mode {
                    rep.push(
                        "FIELD_FORMULA_SYNTAX_INVALID",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!("invalid field formula '={}': {}", expr, err),
                    );
                }
            }
        }
    } else {
        if strict_mode && !is_known_word_field_keyword(&parsed.keyword) {
            rep.push(
                "FIELD_UNKNOWN_KEYWORD",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!("unrecognized ECMA-376 field keyword '{}'", parsed.keyword),
            );
        }
        if is_note_or_comment
            && matches!(
                parsed.keyword.as_str(),
                "PAGE" | "NUMPAGES" | "SECTIONPAGES" | "TOC" | "INDEX"
            )
        {
            audit.disallowed_story_fields.push(parsed.keyword.clone());
            if strict_mode {
                rep.push(
                    "FIELD_DISALLOWED_IN_NOTE_OR_COMMENT",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "field '{}' is not supported inside notes or comments",
                        parsed.keyword
                    ),
                );
            }
        }
        if is_hdr_ftr && matches!(parsed.keyword.as_str(), "NEXT" | "NEXTIF" | "SKIPIF") {
            audit.disallowed_story_fields.push(parsed.keyword.clone());
            if strict_mode {
                rep.push(
                    "FIELD_MAILMERGE_STEP_IN_HDRFTR",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "mail-merge record advance field '{}' prohibited in header/footer",
                        parsed.keyword
                    ),
                );
            }
        }
        if matches!(
            parsed.keyword.as_str(),
            "MERGEFIELD" | "REF" | "PAGEREF" | "SEQ"
        ) && parsed.positional_args.is_empty()
            && strict_mode
        {
            rep.push(
                "FIELD_MISSING_REQUIRED_ARGUMENT",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "field '{}' requires a target identifier argument",
                    parsed.keyword
                ),
            );
        }
    }

    audit.instructions.push(parsed);
}

fn collect_el_text(el: &XmlElement) -> String {
    let mut s = String::new();
    for ch in &el.children {
        match ch {
            docx4_xml::XmlNode::Text(t) => s.push_str(t),
            docx4_xml::XmlNode::Element(sub) => s.push_str(&collect_el_text(sub)),
        }
    }
    s
}
