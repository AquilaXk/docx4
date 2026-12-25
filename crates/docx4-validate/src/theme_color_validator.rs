use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeSet;

const REQUIRED_COLOR_SCHEME_SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeAuditSummary {
    pub theme_parts_checked: usize,
    pub color_scheme_slots_found: usize,
    pub has_major_font_scheme: bool,
    pub has_minor_font_scheme: bool,
    pub fill_styles_count: usize,
    pub line_styles_count: usize,
    pub effect_styles_count: usize,
    pub bg_fill_styles_count: usize,
    pub color_transforms_validated: usize,
}

pub fn validate_package_themes_and_colors(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> ThemeAuditSummary {
    let mut summary = ThemeAuditSummary::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        if part_name.contains("/theme/") || doc.root.local_name() == "theme" {
            summary.theme_parts_checked += 1;
            validate_theme_part(&doc.root, part_name, strict_mode, &mut summary, rep);
        }
        walk_part_color_elements(&doc.root, part_name, &mut summary, rep);
    }

    summary
}

fn validate_theme_part(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    summary: &mut ThemeAuditSummary,
    rep: &mut ValidationReport,
) {
    if root.local_name() != "theme" {
        rep.push(
            "THEME_WRONG_ROOT",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("expected <a:theme> root, got <{}>", root.qname),
        );
        return;
    }

    let theme_elements = match root
        .child_elements()
        .find(|c| c.local_name() == "themeElements")
    {
        Some(te) => te,
        None => {
            rep.push(
                "THEME_MISSING_ELEMENTS",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<a:theme> missing required <a:themeElements>",
            );
            return;
        }
    };

    let mut has_clr = false;
    let mut has_font = false;
    let mut has_fmt = false;

    for c in theme_elements.child_elements() {
        match c.local_name() {
            "clrScheme" => {
                has_clr = true;
                validate_clr_scheme(c, part_name, summary, rep);
            }
            "fontScheme" => {
                has_font = true;
                validate_font_scheme(c, part_name, summary, rep);
            }
            "fmtScheme" => {
                has_fmt = true;
                validate_fmt_scheme(c, part_name, strict_mode, summary, rep);
            }
            _ => {}
        }
    }

    if !has_clr || !has_font || !has_fmt {
        rep.push(
            "THEME_INCOMPLETE_TRIPLET",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "a:themeElements requires clrScheme, fontScheme, and fmtScheme",
        );
    }
}

fn validate_clr_scheme(
    clr_el: &XmlElement,
    part_name: &str,
    summary: &mut ThemeAuditSummary,
    rep: &mut ValidationReport,
) {
    let mut seen_slots = BTreeSet::new();
    for slot in clr_el.child_elements() {
        let loc = slot.local_name();
        if REQUIRED_COLOR_SCHEME_SLOTS.contains(&loc) {
            if !seen_slots.insert(loc.to_string()) {
                rep.push(
                    "THEME_DUPLICATE_COLOR_SLOT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("duplicate theme color slot <a:{}>", loc),
                );
            }
            let has_color_leaf = slot.child_elements().any(|c| {
                matches!(
                    c.local_name(),
                    "srgbClr" | "sysClr" | "scrgbClr" | "hslClr" | "prstClr"
                )
            });
            if !has_color_leaf {
                rep.push(
                    "THEME_EMPTY_COLOR_SLOT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("theme color slot <a:{}> contains no color definition", loc),
                );
            }
        }
    }
    summary.color_scheme_slots_found += seen_slots.len();
    for req in REQUIRED_COLOR_SCHEME_SLOTS {
        if !seen_slots.contains(req) {
            rep.push(
                "THEME_MISSING_COLOR_SLOT",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("a:clrScheme missing required slot <a:{}>", req),
            );
        }
    }
}

fn validate_font_scheme(
    font_el: &XmlElement,
    part_name: &str,
    summary: &mut ThemeAuditSummary,
    rep: &mut ValidationReport,
) {
    for c in font_el.child_elements() {
        match c.local_name() {
            "majorFont" => {
                summary.has_major_font_scheme = true;
                verify_font_collection_triplet(c, part_name, "majorFont", rep);
            }
            "minorFont" => {
                summary.has_minor_font_scheme = true;
                verify_font_collection_triplet(c, part_name, "minorFont", rep);
            }
            _ => {}
        }
    }
    if !summary.has_major_font_scheme || !summary.has_minor_font_scheme {
        rep.push(
            "THEME_MISSING_MAJOR_OR_MINOR_FONT",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "a:fontScheme requires both a:majorFont and a:minorFont",
        );
    }
}

fn verify_font_collection_triplet(
    coll: &XmlElement,
    part_name: &str,
    label: &str,
    rep: &mut ValidationReport,
) {
    let mut has_latin = false;
    let mut has_ea = false;
    let mut has_cs = false;
    for c in coll.child_elements() {
        match c.local_name() {
            "latin" => has_latin = c.attr("typeface").is_some(),
            "ea" => has_ea = c.attr("typeface").is_some(),
            "cs" => has_cs = c.attr("typeface").is_some(),
            "font" if (c.attr("script").is_none() || c.attr("typeface").is_none()) => {
                rep.push(
                    "THEME_SUPPLEMENTAL_FONT_ATTR",
                    WordConformanceTier::Warning,
                    Some(part_name.to_string()),
                    format!(
                        "a:{} supplemental <a:font> missing script or typeface",
                        label
                    ),
                );
            }
            _ => {}
        }
    }
    if !has_latin || !has_ea || !has_cs {
        rep.push(
            "THEME_FONT_TRIPLET_INCOMPLETE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("a:{} requires latin, ea, and cs typeface children", label),
        );
    }
}

fn validate_fmt_scheme(
    fmt_el: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    summary: &mut ThemeAuditSummary,
    rep: &mut ValidationReport,
) {
    for c in fmt_el.child_elements() {
        match c.local_name() {
            "fillStyleLst" => summary.fill_styles_count = c.child_elements().count(),
            "lnStyleLst" => summary.line_styles_count = c.child_elements().count(),
            "effectStyleLst" => summary.effect_styles_count = c.child_elements().count(),
            "bgFillStyleLst" => summary.bg_fill_styles_count = c.child_elements().count(),
            _ => {}
        }
    }
    if strict_mode
        && (summary.fill_styles_count < 3
            || summary.line_styles_count < 3
            || summary.effect_styles_count < 3
            || summary.bg_fill_styles_count < 3)
    {
        rep.push(
            "THEME_FMTSCHEME_UNDERPOPULATED",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "a:fmtScheme style lists require at least 3 entries each per ECMA-376 §20.1.4.1.14",
        );
    }
}

fn walk_part_color_elements(
    root: &XmlElement,
    part_name: &str,
    summary: &mut ThemeAuditSummary,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "srgbClr" => {
                if let Some(v) = el.attr("val").or_else(|| el.attr_by_local("val")) {
                    if v.len() != 6 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                        rep.push(
                            "COLOR_INVALID_SRGB_HEX6",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid a:srgbClr val='{}' (expected 6 hex digits)", v),
                        );
                    }
                } else {
                    rep.push(
                        "COLOR_MISSING_SRGB_VAL",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<a:srgbClr> missing required val attribute",
                    );
                }
                validate_color_transform_children(el, part_name, summary, rep);
            }
            "schemeClr" => {
                if let Some(v) = el.attr("val").or_else(|| el.attr_by_local("val")) {
                    if !is_valid_scheme_color_token(v) {
                        rep.push(
                            "COLOR_INVALID_SCHEME_TOKEN",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("unknown a:schemeClr val='{}'", v),
                        );
                    }
                }
                validate_color_transform_children(el, part_name, summary, rep);
            }
            "sysClr" => {
                if let Some(last) = el.attr("lastClr").or_else(|| el.attr_by_local("lastClr")) {
                    if last.len() != 6 || !last.bytes().all(|b| b.is_ascii_hexdigit()) {
                        rep.push(
                            "COLOR_INVALID_SYSCLR_LASTCLR",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("invalid a:sysClr lastClr='{}'", last),
                        );
                    }
                }
                validate_color_transform_children(el, part_name, summary, rep);
            }
            "scrgbClr" | "hslClr" | "prstClr" => {
                validate_color_transform_children(el, part_name, summary, rep);
            }
            _ => {}
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn is_valid_scheme_color_token(val: &str) -> bool {
    matches!(
        val,
        "dk1"
            | "lt1"
            | "dk2"
            | "lt2"
            | "accent1"
            | "accent2"
            | "accent3"
            | "accent4"
            | "accent5"
            | "accent6"
            | "hlink"
            | "folHlink"
            | "phClr"
            | "bg1"
            | "bg2"
            | "tx1"
            | "tx2"
    )
}

fn validate_color_transform_children(
    color_el: &XmlElement,
    part_name: &str,
    summary: &mut ThemeAuditSummary,
    rep: &mut ValidationReport,
) {
    for tf in color_el.child_elements() {
        let loc = tf.local_name();
        if matches!(
            loc,
            "tint"
                | "shade"
                | "alpha"
                | "lumMod"
                | "lumOff"
                | "sat"
                | "satMod"
                | "satOff"
                | "red"
                | "redMod"
                | "redOff"
                | "green"
                | "greenMod"
                | "greenOff"
                | "blue"
                | "blueMod"
                | "blueOff"
                | "hue"
                | "hueMod"
                | "hueOff"
        ) {
            summary.color_transforms_validated += 1;
            if let Some(raw) = tf.attr("val").or_else(|| tf.attr_by_local("val")) {
                validate_percentage_or_angle_transform(loc, raw, part_name, rep);
            } else {
                rep.push(
                    "COLOR_TRANSFORM_MISSING_VAL",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("color transform <a:{}> missing val attribute", loc),
                );
            }
        }
    }
}

fn validate_percentage_or_angle_transform(
    op: &str,
    raw: &str,
    part_name: &str,
    rep: &mut ValidationReport,
) {
    if let Some(pct_str) = raw.strip_suffix('%') {
        match pct_str.parse::<f64>() {
            Ok(p) => {
                if matches!(op, "tint" | "shade" | "alpha") && !(0.0..=100.0).contains(&p) {
                    rep.push(
                        "COLOR_TRANSFORM_PCT_RANGE",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("<a:{}> val='{}' outside [0%..100%]", op, raw),
                    );
                }
            }
            Err(_) => {
                rep.push(
                    "COLOR_TRANSFORM_INVALID_NUMBER",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("<a:{}> malformed percentage val='{}'", op, raw),
                );
            }
        }
        return;
    }

    match raw.parse::<i64>() {
        Ok(n) => {
            if matches!(op, "tint" | "shade" | "alpha") && !(0..=100_000).contains(&n) {
                rep.push(
                    "COLOR_TRANSFORM_FIXED_PCT_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "<a:{}> val={} outside [0..100000] fixed percentage range",
                        op, n
                    ),
                );
            } else if op == "hue" && !(0..=21_600_000).contains(&n) {
                rep.push(
                    "COLOR_TRANSFORM_HUE_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "<a:hue> val={} outside [0..21600000] 60000ths-degree range",
                        n
                    ),
                );
            }
        }
        Err(_) => {
            rep.push(
                "COLOR_TRANSFORM_INVALID_NUMBER",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("<a:{}> non-numeric val='{}'", op, raw),
            );
        }
    }
}
