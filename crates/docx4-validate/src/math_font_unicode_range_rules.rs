use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathUnicodeFontAudit {
    pub math_text_runs_checked: usize,
    pub math_alphanumeric_codepoints: usize,
    pub math_operator_codepoints: usize,
    pub unassigned_pua_codepoints: usize,
    pub sym_elements_checked: usize,
    pub invalid_sym_hex_codes: usize,
}

pub fn validate_math_unicode_and_sym_elements(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> MathUnicodeFontAudit {
    let mut audit = MathUnicodeFontAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_math_and_sym(&doc.root, part_name, &mut audit, rep);
    }

    audit
}

fn walk_math_and_sym(
    root: &XmlElement,
    part_name: &str,
    audit: &mut MathUnicodeFontAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        let pfx = el.prefix();
        let loc = el.local_name();
        if pfx == "m" && loc == "t" {
            audit.math_text_runs_checked += 1;
            let txt = el.text_concat();
            for ch in txt.chars() {
                let cp = ch as u32;
                if (0x1D400..=0x1D7FF).contains(&cp) {
                    audit.math_alphanumeric_codepoints += 1;
                } else if (0x2200..=0x22FF).contains(&cp) || (0x2A00..=0x2AFF).contains(&cp) {
                    audit.math_operator_codepoints += 1;
                } else if (0xE000..=0xF8FF).contains(&cp) {
                    audit.unassigned_pua_codepoints += 1;
                }
            }
        } else if (pfx == "w" && loc == "sym") || (pfx == "w16se" && loc == "symEx") {
            audit.sym_elements_checked += 1;
            inspect_sym_element(el, part_name, audit, rep);
        }

        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn inspect_sym_element(
    el: &XmlElement,
    part_name: &str,
    audit: &mut MathUnicodeFontAudit,
    rep: &mut ValidationReport,
) {
    let font = el
        .attr("w:font")
        .or_else(|| el.attr("w16se:font"))
        .or_else(|| el.attr_by_local("font"))
        .unwrap_or("");
    if font.trim().is_empty() {
        rep.push(
            "SYM_MISSING_FONT_NAME",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!("<{}> missing font family attribute", el.qname),
        );
    }

    let hex_char = el
        .attr("w:char")
        .or_else(|| el.attr("w16se:char"))
        .or_else(|| el.attr_by_local("char"))
        .unwrap_or("");
    let expected_max = if el.local_name() == "symEx" { 8 } else { 4 };
    if hex_char.is_empty()
        || hex_char.len() > expected_max
        || !hex_char.bytes().all(|b| b.is_ascii_hexdigit())
    {
        audit.invalid_sym_hex_codes += 1;
        rep.push(
            "SYM_INVALID_CHAR_HEX",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "<{}> invalid hexadecimal codepoint '{}'",
                el.qname, hex_char
            ),
        );
    }
}
