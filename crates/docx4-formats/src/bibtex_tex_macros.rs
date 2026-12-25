// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BibTexEntry {
    pub entry_type: String,
    pub cite_key: String,
    pub fields: BTreeMap<String, String>,
}

pub fn resolve_tex_symbol_macro(cmd: &str) -> Option<&'static str> {
    match cmd.trim_start_matches('\\') {
        "alpha" => Some("\u{03B1}"),
        "beta" => Some("\u{03B2}"),
        "gamma" => Some("\u{03B3}"),
        "delta" => Some("\u{03B4}"),
        "lambda" => Some("\u{03BB}"),
        "pi" => Some("\u{03C0}"),
        "sigma" => Some("\u{03C3}"),
        "omega" => Some("\u{03C9}"),
        "infty" => Some("\u{221E}"),
        "leq" => Some("\u{2264}"),
        "geq" => Some("\u{2265}"),
        "neq" => Some("\u{2260}"),
        "times" => Some("\u{00D7}"),
        "cdot" => Some("\u{00B7}"),
        "pm" => Some("\u{00B1}"),
        "section" => Some("§"),
        "dag" => Some("†"),
        "ddag" => Some("‡"),
        _ => None,
    }
}

pub fn parse_bibtex_database(src: &str) -> Vec<BibTexEntry> {
    let mut entries = Vec::new();
    let mut rest = src;
    while let Some(at_pos) = rest.find('@') {
        rest = &rest[at_pos + 1..];
        let open_b = match rest.find('{') {
            Some(open_b) => open_b,
            _ => {
                break;
            }
        };
        let entry_type = rest[..open_b].trim().to_ascii_lowercase();
        let after_open = &rest[open_b + 1..];
        let mut depth = 1i32;
        let mut end_idx = after_open.len();
        for (i, ch) in after_open.char_indices() {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 {
                    end_idx = i;
                    break;
                }
            }
        }
        let body = &after_open[..end_idx];
        rest = &after_open[(end_idx + 1).min(after_open.len())..];
        if let Some(comma) = body.find(',') {
            let cite_key = body[..comma].trim().to_string();
            let mut fields = BTreeMap::new();
            for part in body[comma + 1..].split(",\n") {
                if let Some(eq) = part.find('=') {
                    let k = part[..eq].trim().to_ascii_lowercase();
                    let v = part[eq + 1..]
                        .trim()
                        .trim_matches(',')
                        .trim()
                        .trim_matches(|c| c == '{' || c == '}' || c == '"')
                        .to_string();
                    if !k.is_empty() {
                        fields.insert(k, v);
                    }
                }
            }
            entries.push(BibTexEntry {
                entry_type,
                cite_key,
                fields,
            });
        }
    }
    entries
}

pub fn serialize_bibtex_database(entries: &[BibTexEntry]) -> String {
    let mut out = String::new();
    for e in entries {
        out.push('@');
        out.push_str(&e.entry_type);
        out.push('{');
        out.push_str(&e.cite_key);
        for (k, v) in &e.fields {
            out.push_str(",\n  ");
            out.push_str(k);
            out.push_str(" = {");
            out.push_str(v);
            out.push('}');
        }
        out.push_str("\n}\n");
    }
    out
}
