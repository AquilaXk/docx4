// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PropertyConstraintReport {
    pub ppr_checked: usize,
    pub rpr_checked: usize,
    pub tblpr_checked: usize,
    pub trpr_checked: usize,
    pub tcpr_checked: usize,
    pub sectpr_checked: usize,
    pub settings_checked: usize,
    pub fonts_checked: usize,
    pub drawing_props_checked: usize,
    pub duplicate_singleton_props: Vec<(String, String, String)>,
    pub geometry_conflicts: Vec<(String, String)>,
    pub font_signature_errors: Vec<String>,
    pub gradient_stop_order_errors: usize,
}

const PPR_SINGLETONS: &[&str] = &[
    "pStyle",
    "keepNext",
    "keepLines",
    "pageBreakBefore",
    "framePr",
    "widowControl",
    "numPr",
    "suppressLineNumbers",
    "pBdr",
    "shd",
    "tabs",
    "suppressAutoHyphens",
    "kinsoku",
    "wordWrap",
    "overflowPunct",
    "topLinePunct",
    "autoSpaceDE",
    "autoSpaceDN",
    "bidi",
    "adjustRightInd",
    "snapToGrid",
    "spacing",
    "ind",
    "contextualSpacing",
    "mirrorIndents",
    "suppressOverlap",
    "jc",
    "textDirection",
    "textAlignment",
    "textboxTightWrap",
    "outlineLvl",
    "divId",
    "cnfStyle",
    "rPr",
    "sectPr",
    "pPrChange",
];

const RPR_SINGLETONS: &[&str] = &[
    "rStyle",
    "rFonts",
    "b",
    "bCs",
    "i",
    "iCs",
    "caps",
    "smallCaps",
    "strike",
    "dstrike",
    "outline",
    "shadow",
    "emboss",
    "imprint",
    "noProof",
    "snapToGrid",
    "vanish",
    "webHidden",
    "color",
    "spacing",
    "w",
    "kern",
    "position",
    "sz",
    "szCs",
    "highlight",
    "u",
    "effect",
    "bdr",
    "shd",
    "fitText",
    "vertAlign",
    "rtl",
    "cs",
    "em",
    "lang",
    "eastAsianLayout",
    "specVanish",
    "oMath",
    "rPrChange",
];

const TBLPR_SINGLETONS: &[&str] = &[
    "tblStyle",
    "tblpPr",
    "tblOverlap",
    "bidiVisual",
    "tblStyleRowBandSize",
    "tblStyleColBandSize",
    "tblW",
    "jc",
    "tblCellSpacing",
    "tblInd",
    "tblBorders",
    "shd",
    "tblLayout",
    "tblCellMar",
    "tblLook",
    "tblCaption",
    "tblDescription",
    "tblPrChange",
];

const TRPR_SINGLETONS: &[&str] = &[
    "cnfStyle",
    "divId",
    "gridBefore",
    "gridAfter",
    "wBefore",
    "wAfter",
    "cantSplit",
    "trHeight",
    "tblHeader",
    "tblCellSpacing",
    "jc",
    "hidden",
    "ins",
    "del",
    "trPrChange",
];

const TCPR_SINGLETONS: &[&str] = &[
    "cnfStyle",
    "tcW",
    "gridSpan",
    "hMerge",
    "vMerge",
    "tcBorders",
    "shd",
    "noWrap",
    "tcMar",
    "textDirection",
    "tcFitText",
    "vAlign",
    "hideMark",
    "headers",
    "cellIns",
    "cellDel",
    "cellMerge",
    "tcPrChange",
];

const SECTPR_SINGLETONS: &[&str] = &[
    "footnotePr",
    "endnotePr",
    "type",
    "pgSz",
    "pgMar",
    "paperSrc",
    "pgBorders",
    "lnNumType",
    "pgNumType",
    "cols",
    "formProt",
    "vAlign",
    "noEndnote",
    "titlePg",
    "textDirection",
    "bidi",
    "rtlGutter",
    "docGrid",
    "printerSettings",
    "sectPrChange",
];

pub fn audit_package_property_constraints(
    pkg: &OpcPackage,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> PropertyConstraintReport {
    let mut report = PropertyConstraintReport::default();
    let lim = XmlLimits::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") || part_name == "[Content_Types].xml" {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), &lim) {
            Ok(d) => d,
            Err(_) => continue,
        };
        if part_name.ends_with("/settings.xml") {
            audit_settings_xml(&doc.root, part_name, strict_mode, &mut report, rep);
        } else if part_name.ends_with("/fontTable.xml") {
            audit_font_table_xml(&doc.root, part_name, strict_mode, &mut report, rep);
        }
        walk_property_bags(&doc.root, part_name, strict_mode, &mut report, rep);
    }

    report
}

fn walk_property_bags(
    el: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    report: &mut PropertyConstraintReport,
    rep: &mut ValidationReport,
) {
    let pfx = el.qname.split_once(':').map(|x| x.0).unwrap_or("");
    let local = el.local_name();

    if pfx == "w" || pfx.is_empty() {
        match local {
            "pPr" => {
                report.ppr_checked += 1;
                check_singleton_bag(
                    el,
                    "pPr",
                    PPR_SINGLETONS,
                    part_name,
                    strict_mode,
                    report,
                    rep,
                );
                check_ppr_indentation_cooccurrence(el, part_name, strict_mode, report, rep);
            }
            "rPr" => {
                report.rpr_checked += 1;
                check_singleton_bag(
                    el,
                    "rPr",
                    RPR_SINGLETONS,
                    part_name,
                    strict_mode,
                    report,
                    rep,
                );
                check_rpr_strike_exclusivity(el, part_name, strict_mode, report, rep);
            }
            "tblPr" => {
                report.tblpr_checked += 1;
                check_singleton_bag(
                    el,
                    "tblPr",
                    TBLPR_SINGLETONS,
                    part_name,
                    strict_mode,
                    report,
                    rep,
                );
            }
            "trPr" => {
                report.trpr_checked += 1;
                check_singleton_bag(
                    el,
                    "trPr",
                    TRPR_SINGLETONS,
                    part_name,
                    strict_mode,
                    report,
                    rep,
                );
            }
            "tcPr" => {
                report.tcpr_checked += 1;
                check_singleton_bag(
                    el,
                    "tcPr",
                    TCPR_SINGLETONS,
                    part_name,
                    strict_mode,
                    report,
                    rep,
                );
            }
            "sectPr" => {
                report.sectpr_checked += 1;
                check_singleton_bag(
                    el,
                    "sectPr",
                    SECTPR_SINGLETONS,
                    part_name,
                    strict_mode,
                    report,
                    rep,
                );
                check_section_geometry_and_slots(el, part_name, strict_mode, report, rep);
            }
            _ => {}
        }
    } else if matches!(pfx, "a" | "wp" | "wps") {
        audit_drawing_property_node(el, pfx, local, part_name, strict_mode, report, rep);
    }

    for ch in el.child_elements() {
        walk_property_bags(ch, part_name, strict_mode, report, rep);
    }
}

fn check_singleton_bag(
    bag: &XmlElement,
    bag_name: &str,
    singletons: &[&str],
    part_name: &str,
    strict_mode: bool,
    report: &mut PropertyConstraintReport,
    rep: &mut ValidationReport,
) {
    let mut seen = BTreeSet::new();
    for ch in bag.child_elements() {
        let cl = ch.local_name();
        if singletons.contains(&cl) && !seen.insert(cl) {
            report.duplicate_singleton_props.push((
                part_name.to_string(),
                bag_name.to_string(),
                cl.to_string(),
            ));
            if strict_mode {
                rep.push(
                    "PROP_DUPLICATE_SINGLETON",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "<w:{}> contains duplicate singleton property <{}>",
                        bag_name, ch.qname
                    ),
                );
            }
        }
    }
}

fn check_ppr_indentation_cooccurrence(
    ppr: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    report: &mut PropertyConstraintReport,
    rep: &mut ValidationReport,
) {
    for ch in ppr.child_elements() {
        if ch.local_name() == "ind" {
            let has_first = ch
                .attr("w:firstLine")
                .or_else(|| ch.attr("firstLine"))
                .is_some();
            let has_hang = ch
                .attr("w:hanging")
                .or_else(|| ch.attr("hanging"))
                .is_some();
            if has_first && has_hang {
                report.geometry_conflicts.push((
                    part_name.to_string(),
                    "w:ind specifies both firstLine and hanging simultaneously".to_string(),
                ));
                if strict_mode {
                    rep.push(
                        "PROP_IND_FIRSTLINE_AND_HANGING",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        "<w:ind> sets both @w:firstLine and @w:hanging; hanging overrides firstLine",
                    );
                }
            }
        } else if ch.local_name() == "tabs" {
            let mut seen_pos = BTreeSet::new();
            for tab in ch.child_elements() {
                if tab.local_name() == "tab" {
                    if let Some(pos) = tab.attr("w:pos").or_else(|| tab.attr("pos")) {
                        if !seen_pos.insert(pos.to_string()) && strict_mode {
                            rep.push(
                                "PROP_DUPLICATE_TAB_POS",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("duplicate <w:tab> stop position '{}'", pos),
                            );
                        }
                    }
                }
            }
        }
    }
}

fn check_rpr_strike_exclusivity(
    rpr: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    report: &mut PropertyConstraintReport,
    rep: &mut ValidationReport,
) {
    let mut strike_on = false;
    let mut dstrike_on = false;
    let mut caps_on = false;
    let mut smallcaps_on = false;

    for ch in rpr.child_elements() {
        let on = !matches!(
            ch.attr("w:val").or_else(|| ch.attr("val")),
            Some("0") | Some("false") | Some("off")
        );
        match ch.local_name() {
            "strike" if on => strike_on = true,
            "dstrike" if on => dstrike_on = true,
            "caps" if on => caps_on = true,
            "smallCaps" if on => smallcaps_on = true,
            _ => {}
        }
    }

    if strike_on && dstrike_on {
        report.geometry_conflicts.push((
            part_name.to_string(),
            "w:rPr enables both strike and dstrike".to_string(),
        ));
        if strict_mode {
            rep.push(
                "PROP_STRIKE_AND_DSTRIKE_CONFLICT",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                "<w:rPr> enables mutually exclusive w:strike and w:dstrike",
            );
        }
    }
    if caps_on && smallcaps_on && strict_mode {
        rep.push(
            "PROP_CAPS_AND_SMALLCAPS_CONFLICT",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<w:rPr> enables mutually exclusive w:caps and w:smallCaps",
        );
    }
}

fn check_section_geometry_and_slots(
    sect: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    report: &mut PropertyConstraintReport,
    rep: &mut ValidationReport,
) {
    let mut pg_w: Option<i64> = None;
    let mut pg_h: Option<i64> = None;
    let mut mar_l: i64 = 0;
    let mut mar_r: i64 = 0;
    let mut mar_t: i64 = 0;
    let mut mar_b: i64 = 0;
    let mut hdr_slots = BTreeSet::new();
    let mut ftr_slots = BTreeSet::new();
    let mut declared_col_num: Option<usize> = None;
    let mut explicit_cols = Vec::new();

    for ch in sect.child_elements() {
        match ch.local_name() {
            "pgSz" => {
                pg_w = ch
                    .attr("w:w")
                    .or_else(|| ch.attr("w"))
                    .and_then(|s| s.parse::<i64>().ok());
                pg_h = ch
                    .attr("w:h")
                    .or_else(|| ch.attr("h"))
                    .and_then(|s| s.parse::<i64>().ok());
            }
            "pgMar" => {
                mar_l = ch
                    .attr("w:left")
                    .or_else(|| ch.attr("left"))
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                mar_r = ch
                    .attr("w:right")
                    .or_else(|| ch.attr("right"))
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                mar_t = ch
                    .attr("w:top")
                    .or_else(|| ch.attr("top"))
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0)
                    .abs();
                mar_b = ch
                    .attr("w:bottom")
                    .or_else(|| ch.attr("bottom"))
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0)
                    .abs();
            }
            "headerReference" => {
                let slot = ch
                    .attr("w:type")
                    .or_else(|| ch.attr("type"))
                    .unwrap_or("default");
                if !hdr_slots.insert(slot.to_string()) {
                    rep.push(
                        "SECT_DUPLICATE_HEADER_SLOT",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "duplicate w:headerReference @w:type='{}' in single sectPr",
                            slot
                        ),
                    );
                }
            }
            "footerReference" => {
                let slot = ch
                    .attr("w:type")
                    .or_else(|| ch.attr("type"))
                    .unwrap_or("default");
                if !ftr_slots.insert(slot.to_string()) {
                    rep.push(
                        "SECT_DUPLICATE_FOOTER_SLOT",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "duplicate w:footerReference @w:type='{}' in single sectPr",
                            slot
                        ),
                    );
                }
            }
            "cols" => {
                declared_col_num = ch
                    .attr("w:num")
                    .or_else(|| ch.attr("num"))
                    .and_then(|s| s.parse::<usize>().ok());
                for col in ch.child_elements() {
                    if col.local_name() == "col" {
                        let cw = col
                            .attr("w:w")
                            .or_else(|| col.attr("w"))
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        let cs = col
                            .attr("w:space")
                            .or_else(|| col.attr("space"))
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        explicit_cols.push((cw, cs));
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(w) = pg_w {
        if w < 144 || mar_l + mar_r >= w {
            report.geometry_conflicts.push((
                part_name.to_string(),
                format!(
                    "section horizontal margins ({}+{}) collapse printable width ({})",
                    mar_l, mar_r, w
                ),
            ));
            if strict_mode {
                rep.push(
                    "SECT_ZERO_PRINTABLE_WIDTH",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("pgSz.w={} <= left+right margins ({}+{})", w, mar_l, mar_r),
                );
            }
        }
    }
    if let Some(h) = pg_h {
        if h < 144 || mar_t + mar_b >= h {
            report.geometry_conflicts.push((
                part_name.to_string(),
                format!(
                    "section vertical margins ({}+{}) collapse printable height ({})",
                    mar_t, mar_b, h
                ),
            ));
            if strict_mode {
                rep.push(
                    "SECT_ZERO_PRINTABLE_HEIGHT",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!("pgSz.h={} <= top+bottom margins ({}+{})", h, mar_t, mar_b),
                );
            }
        }
    }
    if let Some(num) = declared_col_num {
        if !explicit_cols.is_empty() && explicit_cols.len() != num && strict_mode {
            rep.push(
                "SECT_COLS_COUNT_MISMATCH",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "w:cols @w:num={} does not match {} <w:col> children",
                    num,
                    explicit_cols.len()
                ),
            );
        }
    }
}

fn audit_settings_xml(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    report: &mut PropertyConstraintReport,
    rep: &mut ValidationReport,
) {
    report.settings_checked += 1;
    for ch in root.child_elements() {
        match ch.local_name() {
            "documentProtection" => {
                if let Some(spin) = ch
                    .attr("w:cryptSpinCount")
                    .or_else(|| ch.attr("cryptSpinCount"))
                {
                    match spin.parse::<u32>() {
                        Ok(v) if v <= 5_000_000 => {}
                        _ => {
                            rep.push(
                                "SETTINGS_INVALID_SPIN_COUNT",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("documentProtection cryptSpinCount '{}' invalid or exceeds 5,000,000", spin),
                            );
                        }
                    }
                }
            }
            "compat" => {
                for sub in ch.child_elements() {
                    if sub.local_name() == "compatSetting"
                        && sub.attr("w:name").or_else(|| sub.attr("name"))
                            == Some("compatibilityMode")
                    {
                        if let Some(v) = sub.attr("w:val").or_else(|| sub.attr("val")) {
                            if !matches!(v, "11" | "12" | "14" | "15") && strict_mode {
                                rep.push(
                                    "SETTINGS_UNKNOWN_COMPAT_MODE",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!("unrecognized compatibilityMode value '{}'", v),
                                );
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn audit_font_table_xml(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    report: &mut PropertyConstraintReport,
    rep: &mut ValidationReport,
) {
    for ch in root.child_elements() {
        if ch.local_name() != "font" {
            continue;
        }
        report.fonts_checked += 1;
        let fname = ch
            .attr("w:name")
            .or_else(|| ch.attr("name"))
            .unwrap_or("<unnamed>");
        for sub in ch.child_elements() {
            match sub.local_name() {
                "panose1" => {
                    if let Some(v) = sub.attr("w:val").or_else(|| sub.attr("val")) {
                        if v.len() != 20 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                            report
                                .font_signature_errors
                                .push(format!("{}:panose1={}", fname, v));
                            if strict_mode {
                                rep.push(
                                    "FONT_INVALID_PANOSE1",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!(
                                        "font '{}' panose1 '{}' must be 20 hex digits",
                                        fname, v
                                    ),
                                );
                            }
                        }
                    }
                }
                "sig" => {
                    for k in ["w:usb0", "w:usb1", "w:usb2", "w:usb3", "w:csb0", "w:csb1"] {
                        if let Some(v) = sub.attr(k) {
                            if v.len() != 8 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                                report
                                    .font_signature_errors
                                    .push(format!("{}:{}={}", fname, k, v));
                                if strict_mode {
                                    rep.push(
                                        "FONT_INVALID_UNICODE_SIG",
                                        WordConformanceTier::Warning,
                                        Some(part_name.to_string()),
                                        format!(
                                            "font '{}' {}='{}' must be 8 hex digits",
                                            fname, k, v
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
                "embedRegular" | "embedBold" | "embedItalic" | "embedBoldItalic" => {
                    if let Some(fk) = sub.attr("w:fontKey").or_else(|| sub.attr("fontKey")) {
                        if !is_valid_braced_guid(fk) {
                            report
                                .font_signature_errors
                                .push(format!("{}:fontKey={}", fname, fk));
                            if strict_mode {
                                rep.push(
                                    "FONT_INVALID_OBFUSCATION_GUID",
                                    WordConformanceTier::Warning,
                                    Some(part_name.to_string()),
                                    format!(
                                        "embedded font '{}' fontKey '{}' is not a valid {{GUID}}",
                                        fname, fk
                                    ),
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn is_valid_braced_guid(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() != 38 || !s.starts_with('{') || !s.ends_with('}') {
        return false;
    }
    let inner = &s[1..37];
    let parts: Vec<&str> = inner.split('-').collect();
    if parts.len() != 5 {
        return false;
    }
    let lens = [8usize, 4, 4, 4, 12];
    for (p, &want) in parts.iter().zip(lens.iter()) {
        if p.len() != want || !p.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
    }
    true
}

fn audit_drawing_property_node(
    el: &XmlElement,
    pfx: &str,
    local: &str,
    part_name: &str,
    strict_mode: bool,
    report: &mut PropertyConstraintReport,
    rep: &mut ValidationReport,
) {
    report.drawing_props_checked += 1;
    if pfx == "a" && local == "gsLst" {
        let mut prev_pos: i64 = -1;
        for gs in el.child_elements() {
            if gs.local_name() == "gs" {
                if let Some(pos) = gs.attr("pos").and_then(|s| s.parse::<i64>().ok()) {
                    if !(0..=100_000).contains(&pos) || pos < prev_pos {
                        report.gradient_stop_order_errors += 1;
                        if strict_mode {
                            rep.push(
                                "DML_GRADIENT_STOP_ORDER",
                                WordConformanceTier::Warning,
                                Some(part_name.to_string()),
                                format!("a:gs @pos='{}' out of monotonic 0..=100000 sequence", pos),
                            );
                        }
                    }
                    prev_pos = pos;
                }
            }
        }
    } else if pfx == "wp" && local == "anchor" {
        let has_wrap = el.child_elements().any(|c| {
            matches!(
                c.local_name(),
                "wrapNone" | "wrapSquare" | "wrapTight" | "wrapThrough" | "wrapTopAndBottom"
            )
        });
        if !has_wrap && strict_mode {
            rep.push(
                "WP_ANCHOR_MISSING_WRAP_MODE",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                "<wp:anchor> lacks required wrap* element",
            );
        }
    }
}
