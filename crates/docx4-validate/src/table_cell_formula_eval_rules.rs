use crate::field_rules::parse_field_instruction;
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const VALID_WORD_FORMULA_FUNCTIONS: &[&str] = &[
    "ABS", "AND", "AVERAGE", "COUNT", "DEFINED", "FALSE", "IF", "INT", "MAX", "MIN", "MOD", "NOT",
    "OR", "PRODUCT", "ROUND", "SIGN", "SUM", "TRUE",
];

const DIRECTIONAL_TABLE_ARGS: &[&str] = &["ABOVE", "BELOW", "LEFT", "RIGHT"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableFormulaEvalAudit {
    pub formula_fields_inspected: usize,
    pub directional_aggregations: usize,
    pub a1_cell_range_references: usize,
    pub nested_function_calls: usize,
    pub syntax_errors_detected: usize,
}

pub fn validate_table_formula_expressions_in_package(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> TableFormulaEvalAudit {
    let mut audit = TableFormulaEvalAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_story_for_formula_fields(&doc.root, false, part_name, &mut audit, rep);
    }

    audit
}

fn walk_story_for_formula_fields(
    el: &XmlElement,
    inside_table: bool,
    part_name: &str,
    audit: &mut TableFormulaEvalAudit,
    rep: &mut ValidationReport,
) {
    let now_in_tbl = inside_table
        || (el.local_name() == "tbl"
            && (if el.prefix().is_empty() {
                "w"
            } else {
                el.prefix()
            }) == "w");

    if el.local_name() == "fldSimple" {
        if let Some(instr) = el.attr("w:instr").or_else(|| el.attr_by_local("instr")) {
            inspect_possible_formula_instr(instr, now_in_tbl, part_name, audit, rep);
        }
    } else if el.local_name() == "p" {
        collect_complex_formula_fields_in_para(el, now_in_tbl, part_name, audit, rep);
    }

    for c in el.child_elements() {
        walk_story_for_formula_fields(c, now_in_tbl, part_name, audit, rep);
    }
}

fn collect_complex_formula_fields_in_para(
    p_el: &XmlElement,
    inside_table: bool,
    part_name: &str,
    audit: &mut TableFormulaEvalAudit,
    rep: &mut ValidationReport,
) {
    let mut open = false;
    let mut acc = String::new();

    for r in p_el.child_elements().filter(|c| c.local_name() == "r") {
        for rc in r.child_elements() {
            match rc.local_name() {
                "fldChar" => match rc
                    .attr("w:fldCharType")
                    .or_else(|| rc.attr_by_local("fldCharType"))
                {
                    Some("begin") => {
                        acc.clear();
                        open = true;
                    }
                    Some("separate") | Some("end") => {
                        if open && !acc.trim().is_empty() {
                            inspect_possible_formula_instr(
                                &acc,
                                inside_table,
                                part_name,
                                audit,
                                rep,
                            );
                        }
                        open = false;
                        acc.clear();
                    }
                    _ => {}
                },
                "instrText" if open => {
                    acc.push_str(&rc.text_concat());
                }
                _ => {}
            }
        }
    }
}

pub fn inspect_possible_formula_instr(
    raw_instr: &str,
    inside_table: bool,
    part_name: &str,
    audit: &mut TableFormulaEvalAudit,
    rep: &mut ValidationReport,
) {
    let trimmed = raw_instr.trim();
    let expr_owned: String;
    let expr: &str = if let Some(rest) = trimmed.strip_prefix('=') {
        rest
    } else {
        match parse_field_instruction(trimmed) {
            Some(p) if p.keyword == "=" || p.keyword == "FORMULA" => {
                expr_owned = p.positional_args.join(" ");
                &expr_owned
            }
            _ => return,
        }
    };

    let clean_expr = strip_trailing_field_switches(expr);
    audit.formula_fields_inspected += 1;
    audit_formula_ast_tokens(&clean_expr, inside_table, part_name, audit, rep);
}

fn strip_trailing_field_switches(expr: &str) -> String {
    if let Some(idx) = expr.find('\\') {
        expr[..idx].trim().to_string()
    } else {
        expr.trim().to_string()
    }
}

pub fn audit_formula_ast_tokens(
    expr: &str,
    inside_table: bool,
    part_name: &str,
    audit: &mut TableFormulaEvalAudit,
    rep: &mut ValidationReport,
) {
    if expr.is_empty() {
        audit.syntax_errors_detected += 1;
        rep.push(
            "FORMULA_EMPTY_EXPRESSION",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "ECMA-376 '=' formula field contains no expression before switches",
        );
        return;
    }

    let mut paren_depth = 0i32;
    let bytes = expr.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'(' {
            paren_depth += 1;
            if paren_depth > 1 {
                audit.nested_function_calls += 1;
            }
            i += 1;
            continue;
        }
        if b == b')' {
            paren_depth -= 1;
            if paren_depth < 0 {
                audit.syntax_errors_detected += 1;
                rep.push(
                    "FORMULA_UNBALANCED_PARENS",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("unbalanced closing parenthesis in formula '{}'", expr),
                );
                return;
            }
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b':')
            {
                i += 1;
            }
            let ident = &expr[start..i];
            let upper = ident.to_ascii_uppercase();

            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let followed_by_lparen = j < bytes.len() && bytes[j] == b'(';

            if followed_by_lparen {
                if VALID_WORD_FORMULA_FUNCTIONS
                    .binary_search(&upper.as_str())
                    .is_err()
                {
                    audit.syntax_errors_detected += 1;
                    rep.push(
                        "FORMULA_UNKNOWN_FUNCTION",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!("unknown ECMA-376 formula function '{}'", ident),
                    );
                }
            } else if DIRECTIONAL_TABLE_ARGS
                .binary_search(&upper.as_str())
                .is_ok()
            {
                audit.directional_aggregations += 1;
                if !inside_table {
                    audit.syntax_errors_detected += 1;
                    rep.push(
                        "FORMULA_DIRECTIONAL_OUTSIDE_TABLE",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!("directional table keyword '{}' used outside <w:tbl>", upper),
                    );
                }
            } else if is_a1_cell_or_range(&upper) {
                audit.a1_cell_range_references += 1;
            }
            continue;
        }
        i += 1;
    }

    if paren_depth != 0 {
        audit.syntax_errors_detected += 1;
        rep.push(
            "FORMULA_UNBALANCED_PARENS",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!("unclosed '(' in formula '{}'", expr),
        );
    }
}

pub fn is_a1_cell_or_range(token: &str) -> bool {
    if let Some((lhs, rhs)) = token.split_once(':') {
        is_single_a1_ref(lhs) && is_single_a1_ref(rhs)
    } else {
        is_single_a1_ref(token)
    }
}

fn is_single_a1_ref(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_uppercase() {
        i += 1;
    }
    if i == 0 || i > 3 || i == bytes.len() {
        return false;
    }
    let row_part = &s[i..];
    row_part.parse::<u32>().map(|r| r >= 1).unwrap_or(false)
}
