use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const VALID_UNDERLINE_STYLES: &[&str] = &[
    "dash",
    "dashDotDotHeavy",
    "dashDotHeavy",
    "dashedHeavy",
    "dashLong",
    "dashLongHeavy",
    "dotDash",
    "dotDotDash",
    "dotted",
    "dottedHeavy",
    "double",
    "none",
    "single",
    "thick",
    "wave",
    "wavyDouble",
    "wavyHeavy",
    "words",
];

const VALID_SHADING_PATTERNS: &[&str] = &[
    "clear",
    "diagCross",
    "diagStripe",
    "horzCross",
    "horzStripe",
    "nil",
    "pct10",
    "pct12",
    "pct15",
    "pct20",
    "pct25",
    "pct30",
    "pct35",
    "pct37",
    "pct40",
    "pct45",
    "pct5",
    "pct50",
    "pct55",
    "pct60",
    "pct62",
    "pct65",
    "pct70",
    "pct75",
    "pct80",
    "pct85",
    "pct87",
    "pct90",
    "pct95",
    "reverseDiagStripe",
    "solid",
    "thinDiagCross",
    "thinDiagStripe",
    "thinHorzCross",
    "thinHorzStripe",
    "thinReverseDiagStripe",
    "thinVertStripe",
    "vertStripe",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParagraphRunPropAudit {
    pub ppr_blocks_checked: usize,
    pub rpr_blocks_checked: usize,
    pub tab_stops_checked: usize,
    pub shadings_checked: usize,
    pub font_size_attrs_checked: usize,
    pub frame_dropcaps_checked: usize,
}

pub fn validate_paragraph_and_run_properties(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> ParagraphRunPropAudit {
    let mut audit = ParagraphRunPropAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_ppr_and_rpr(&doc.root, part_name, strict_mode, &mut audit, rep);
    }

    audit
}

fn walk_ppr_and_rpr(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut ParagraphRunPropAudit,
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
                "pPr" => {
                    audit.ppr_blocks_checked += 1;
                    inspect_ppr_semantics(el, part_name, strict_mode, audit, rep);
                }
                "rPr" => {
                    audit.rpr_blocks_checked += 1;
                    inspect_rpr_semantics(el, part_name, audit, rep);
                }
                _ => {}
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn inspect_ppr_semantics(
    ppr: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut ParagraphRunPropAudit,
    rep: &mut ValidationReport,
) {
    for c in ppr.child_elements() {
        match c.local_name() {
            "tabs" => inspect_tabs_list(c, part_name, strict_mode, audit, rep),
            "spacing" => inspect_paragraph_spacing(c, part_name, rep),
            "ind" => inspect_paragraph_indent(c, part_name, strict_mode, rep),
            "outlineLvl" => {
                if let Some(raw) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    match raw.parse::<i32>() {
                        Ok(v) if (0..=9).contains(&v) => {}
                        _ => {
                            rep.push(
                                "PPR_OUTLINELVL_OUT_OF_RANGE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("w:outlineLvl val='{}' outside [0..9]", raw),
                            );
                        }
                    }
                }
            }
            "shd" => inspect_shading_element(c, part_name, audit, rep),
            "framePr" => {
                audit.frame_dropcaps_checked += 1;
                inspect_frame_pr(c, part_name, rep);
            }
            _ => {}
        }
    }
}

fn inspect_tabs_list(
    tabs_el: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut ParagraphRunPropAudit,
    rep: &mut ValidationReport,
) {
    let mut seen_positions = Vec::new();
    for tab in tabs_el.child_elements().filter(|t| t.local_name() == "tab") {
        audit.tab_stops_checked += 1;
        let val = tab
            .attr("w:val")
            .or_else(|| tab.attr_by_local("val"))
            .unwrap_or("");
        if !matches!(
            val,
            "clear" | "left" | "start" | "center" | "right" | "end" | "decimal" | "bar" | "num"
        ) {
            rep.push(
                "PPR_TAB_INVALID_VAL",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:tab w:val='{}'", val),
            );
        }
        if let Some(ldr) = tab.attr("w:leader").or_else(|| tab.attr_by_local("leader")) {
            if !matches!(
                ldr,
                "none" | "dot" | "hyphen" | "underscore" | "heavy" | "middleDot"
            ) {
                rep.push(
                    "PPR_TAB_INVALID_LEADER",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid w:tab w:leader='{}'", ldr),
                );
            }
        }
        match tab.attr("w:pos").or_else(|| tab.attr_by_local("pos")) {
            Some(pos_raw) => {
                let trimmed = pos_raw.strip_suffix("pt").unwrap_or(pos_raw);
                match trimmed.parse::<f64>() {
                    Ok(pos) => {
                        let twips = if pos_raw.ends_with("pt") {
                            (pos * 20.0).round() as i64
                        } else {
                            pos.round() as i64
                        };
                        if !(-31_680..=31_680).contains(&twips) {
                            rep.push(
                                "PPR_TAB_POS_OUT_OF_RANGE",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!(
                                    "w:tab pos={} outside ECMA-376 [-31680..31680] twips",
                                    twips
                                ),
                            );
                        }
                        if strict_mode && val != "clear" && seen_positions.contains(&twips) {
                            rep.push(
                                "PPR_DUPLICATE_TAB_STOP",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("duplicate non-clear tab stop at {} twips", twips),
                            );
                        }
                        seen_positions.push(twips);
                    }
                    Err(_) => {
                        rep.push(
                            "PPR_TAB_NON_NUMERIC_POS",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("non-numeric w:tab w:pos='{}'", pos_raw),
                        );
                    }
                }
            }
            None => {
                rep.push(
                    "PPR_TAB_MISSING_POS",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    "<w:tab> missing required w:pos attribute",
                );
            }
        }
    }
}

fn inspect_paragraph_spacing(sp: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    for non_neg_key in ["before", "after"] {
        let q = format!("w:{}", non_neg_key);
        if let Some(raw) = sp.attr(&q).or_else(|| sp.attr_by_local(non_neg_key)) {
            let trimmed = raw.strip_suffix("pt").unwrap_or(raw);
            if let Ok(v) = trimmed.parse::<f64>() {
                if v < 0.0 {
                    rep.push(
                        "PPR_NEGATIVE_BEFORE_AFTER_SPACING",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("w:spacing {}='{}' cannot be negative", non_neg_key, raw),
                    );
                }
            }
        }
    }
    if let Some(lr) = sp
        .attr("w:lineRule")
        .or_else(|| sp.attr_by_local("lineRule"))
    {
        if !matches!(lr, "auto" | "exact" | "atLeast") {
            rep.push(
                "PPR_INVALID_LINERULE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:spacing w:lineRule='{}'", lr),
            );
        }
        if lr == "exact" {
            if let Some(line_raw) = sp.attr("w:line").or_else(|| sp.attr_by_local("line")) {
                let trimmed = line_raw.strip_suffix("pt").unwrap_or(line_raw);
                if let Ok(v) = trimmed.parse::<f64>() {
                    if v <= 0.0 {
                        rep.push(
                            "PPR_NON_POSITIVE_EXACT_LINE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("exact line spacing {} <= 0 clips text lines", line_raw),
                        );
                    }
                }
            }
        }
    }
}

fn inspect_paragraph_indent(
    ind: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let has_first = ind
        .attr("w:firstLine")
        .or_else(|| ind.attr_by_local("firstLine"))
        .is_some();
    let has_hang = ind
        .attr("w:hanging")
        .or_else(|| ind.attr_by_local("hanging"))
        .is_some();
    if has_first && has_hang && strict_mode {
        rep.push(
            "PPR_CONFLICTING_FIRSTLINE_HANGING",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:ind> specifies both w:firstLine and w:hanging simultaneously",
        );
    }
    if let Some(h_raw) = ind
        .attr("w:hanging")
        .or_else(|| ind.attr_by_local("hanging"))
    {
        let trimmed = h_raw.strip_suffix("pt").unwrap_or(h_raw);
        if let Ok(v) = trimmed.parse::<f64>() {
            if v < 0.0 {
                rep.push(
                    "PPR_NEGATIVE_HANGING_INDENT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "w:ind w:hanging='{}' must be unsigned non-negative measure",
                        h_raw
                    ),
                );
            }
        }
    }
}

fn inspect_frame_pr(fp: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(dc) = fp.attr("w:dropCap").or_else(|| fp.attr_by_local("dropCap")) {
        if !matches!(dc, "none" | "drop" | "margin") {
            rep.push(
                "PPR_INVALID_DROPCAP_MODE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:framePr w:dropCap='{}'", dc),
            );
        }
    }
    if let Some(lines_raw) = fp.attr("w:lines").or_else(|| fp.attr_by_local("lines")) {
        match lines_raw.parse::<i32>() {
            Ok(n) if (1..=10).contains(&n) => {}
            _ => {
                rep.push(
                    "PPR_DROPCAP_LINES_RANGE",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "w:framePr w:lines='{}' outside ECMA-376 [1..10] drop-cap lines",
                        lines_raw
                    ),
                );
            }
        }
    }
}

fn inspect_rpr_semantics(
    rpr: &XmlElement,
    part_name: &str,
    audit: &mut ParagraphRunPropAudit,
    rep: &mut ValidationReport,
) {
    for c in rpr.child_elements() {
        match c.local_name() {
            "sz" | "szCs" => {
                audit.font_size_attrs_checked += 1;
                if let Some(raw) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    let trimmed = raw.strip_suffix("pt").unwrap_or(raw);
                    match trimmed.parse::<f64>() {
                        Ok(v) => {
                            let half_pts = if raw.ends_with("pt") { v * 2.0 } else { v };
                            if !(1.0..=3276.0).contains(&half_pts) {
                                rep.push(
                                    "RPR_FONTSIZE_OUT_OF_RANGE",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!(
                                        "w:{} val='{}' outside ECMA-376 [1..3276] half-point range",
                                        c.local_name(),
                                        raw
                                    ),
                                );
                            }
                        }
                        Err(_) => {
                            rep.push(
                                "RPR_FONTSIZE_NON_NUMERIC",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("non-numeric w:{} val='{}'", c.local_name(), raw),
                            );
                        }
                    }
                }
            }
            "u" => {
                if let Some(val) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if VALID_UNDERLINE_STYLES.binary_search(&val).is_err() {
                        rep.push(
                            "RPR_INVALID_UNDERLINE_STYLE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:u val='{}'", val),
                        );
                    }
                }
            }
            "vertAlign" => {
                if let Some(val) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if !matches!(val, "baseline" | "superscript" | "subscript") {
                        rep.push(
                            "RPR_INVALID_VERTALIGN",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:vertAlign val='{}'", val),
                        );
                    }
                }
            }
            "w" => {
                if let Some(raw) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    let trimmed = raw.strip_suffix('%').unwrap_or(raw);
                    if let Ok(scale) = trimmed.parse::<i32>() {
                        if !(1..=600).contains(&scale) {
                            rep.push(
                                "RPR_TEXT_SCALE_OUT_OF_RANGE",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("character horizontal scale {}% outside [1..600]%", scale),
                            );
                        }
                    }
                }
            }
            "shd" => inspect_shading_element(c, part_name, audit, rep),
            "color" => {
                if let Some(clr) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if clr != "auto"
                        && (clr.len() != 6 || !clr.bytes().all(|b| b.is_ascii_hexdigit()))
                    {
                        rep.push(
                            "RPR_INVALID_HEX_COLOR",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid w:color val='{}'", clr),
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn inspect_shading_element(
    shd: &XmlElement,
    part_name: &str,
    audit: &mut ParagraphRunPropAudit,
    rep: &mut ValidationReport,
) {
    audit.shadings_checked += 1;
    if let Some(val) = shd.attr("w:val").or_else(|| shd.attr_by_local("val")) {
        if VALID_SHADING_PATTERNS.binary_search(&val).is_err() {
            rep.push(
                "SHD_INVALID_PATTERN",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid w:shd val='{}'", val),
            );
        }
    }
    for key in ["color", "fill"] {
        let q = format!("w:{}", key);
        if let Some(clr) = shd.attr(&q).or_else(|| shd.attr_by_local(key)) {
            if clr != "auto" && (clr.len() != 6 || !clr.bytes().all(|b| b.is_ascii_hexdigit())) {
                rep.push(
                    "SHD_INVALID_HEX_COLOR",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid w:shd {}='{}'", key, clr),
                );
            }
        }
    }
}
