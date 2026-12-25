use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const VALID_PRESET_PATTERNS: &[&str] = &[
    "cross",
    "dashDnDiag",
    "dashHorz",
    "dashUpDiag",
    "dashVert",
    "diagBrick",
    "diagCross",
    "divot",
    "dkDnDiag",
    "dkHorz",
    "dkUpDiag",
    "dkVert",
    "dnDiag",
    "dotDmnd",
    "dotGrid",
    "horz",
    "horzBrick",
    "lgCheck",
    "lgConfetti",
    "lgGrid",
    "ltDnDiag",
    "ltHorz",
    "ltUpDiag",
    "ltVert",
    "narHorz",
    "narVert",
    "openDmnd",
    "pct10",
    "pct20",
    "pct25",
    "pct30",
    "pct40",
    "pct5",
    "pct50",
    "pct60",
    "pct70",
    "pct75",
    "pct80",
    "pct90",
    "plaid",
    "shingle",
    "smCheck",
    "smConfetti",
    "smGrid",
    "solidDmnd",
    "sphere",
    "trellis",
    "upDiag",
    "vert",
    "wave",
    "wdDnDiag",
    "wdUpDiag",
    "weave",
    "zigZag",
];

const VALID_PRESET_DASHES: &[&str] = &[
    "dash",
    "dashDot",
    "lgDash",
    "lgDashDot",
    "lgDashDotDot",
    "solid",
    "sysDash",
    "sysDashDot",
    "sysDashDotDot",
    "sysDot",
    "dot",
];

const VALID_LINE_END_TYPES: &[&str] = &["arrow", "diamond", "none", "oval", "stealth", "triangle"];

const MAX_LINE_WIDTH_EMU: i64 = 20_116_800;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawingMlFillLineAudit {
    pub solid_fills: usize,
    pub gradient_fills: usize,
    pub gradient_stops_checked: usize,
    pub pattern_fills: usize,
    pub blip_fills: usize,
    pub stroke_lines_checked: usize,
    pub custom_dashes_checked: usize,
    pub arrow_line_ends_checked: usize,
}

pub fn validate_drawingml_fills_and_lines(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> DrawingMlFillLineAudit {
    let mut audit = DrawingMlFillLineAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_fills_and_lines(&doc.root, part_name, strict_mode, &mut audit, rep);
    }

    audit
}

fn walk_fills_and_lines(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut DrawingMlFillLineAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        let pfx = el.prefix();
        if matches!(pfx, "a" | "w14") {
            match el.local_name() {
                "solidFill" => {
                    audit.solid_fills += 1;
                    check_solid_fill(el, part_name, strict_mode, rep);
                }
                "gradFill" => {
                    audit.gradient_fills += 1;
                    check_grad_fill(el, part_name, strict_mode, audit, rep);
                }
                "pattFill" => {
                    audit.pattern_fills += 1;
                    check_patt_fill(el, part_name, rep);
                }
                "blipFill" => {
                    audit.blip_fills += 1;
                    check_blip_fill(el, part_name, rep);
                }
                "ln" | "textOutline" => {
                    audit.stroke_lines_checked += 1;
                    check_line_properties(el, part_name, audit, rep);
                }
                _ => {}
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn check_solid_fill(
    el: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    rep: &mut ValidationReport,
) {
    let clr_count = el.child_elements().count();
    if clr_count == 0 && strict_mode {
        rep.push(
            "DML_SOLIDFILL_EMPTY",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            "<a:solidFill> contains no color child element",
        );
    } else if clr_count > 1 {
        rep.push(
            "DML_SOLIDFILL_MULTI_COLOR",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!(
                "<a:solidFill> contains {} color children (max 1)",
                clr_count
            ),
        );
    }
}

fn check_grad_fill(
    el: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut DrawingMlFillLineAudit,
    rep: &mut ValidationReport,
) {
    if let Some(flip) = el.attr("flip").or_else(|| el.attr_by_local("flip")) {
        if !matches!(flip, "none" | "x" | "y" | "xy") {
            rep.push(
                "DML_GRADFILL_INVALID_FLIP",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid a:gradFill flip='{}'", flip),
            );
        }
    }

    for c in el.child_elements() {
        match c.local_name() {
            "gsLst" => {
                let mut stop_count = 0usize;
                let mut prev_pos: Option<i64> = None;
                for gs in c.child_elements().filter(|x| x.local_name() == "gs") {
                    stop_count += 1;
                    audit.gradient_stops_checked += 1;
                    match gs.attr("pos").or_else(|| gs.attr_by_local("pos")) {
                        Some(raw) => {
                            let parsed = parse_grad_stop_pos(raw);
                            match parsed {
                                Some(pos) if (0..=100_000).contains(&pos) => {
                                    if let Some(prev) = prev_pos {
                                        if pos < prev && strict_mode {
                                            rep.push(
                                                "DML_GRAD_STOPS_UNSORTED",
                                                WordConformanceTier::Warning,
                                                Some(part_name.to_string()),
                                                format!("gradient stop pos={} precedes previous stop {}", pos, prev),
                                            );
                                        }
                                    }
                                    prev_pos = Some(pos);
                                }
                                Some(pos) => {
                                    rep.push(
                                        "DML_GRAD_STOP_POS_RANGE",
                                        WordConformanceTier::EditRefusedCorrupt,
                                        Some(part_name.to_string()),
                                        format!("gradient stop pos={} outside [0..100000]", pos),
                                    );
                                }
                                None => {
                                    rep.push(
                                        "DML_GRAD_STOP_POS_INVALID",
                                        WordConformanceTier::EditRefusedCorrupt,
                                        Some(part_name.to_string()),
                                        format!("non-numeric gradient stop pos='{}'", raw),
                                    );
                                }
                            }
                        }
                        None => {
                            rep.push(
                                "DML_GRAD_STOP_MISSING_POS",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                "<a:gs> missing required pos attribute",
                            );
                        }
                    }
                    if gs.child_elements().count() == 0 {
                        rep.push(
                            "DML_GRAD_STOP_MISSING_COLOR",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            "<a:gs> gradient stop missing color element",
                        );
                    }
                }
                if stop_count < 2 {
                    rep.push(
                        "DML_GRAD_TOO_FEW_STOPS",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "<a:gsLst> requires at least 2 gradient stops, found {}",
                            stop_count
                        ),
                    );
                }
            }
            "lin" => {
                if let Some(ang_raw) = c.attr("ang").or_else(|| c.attr_by_local("ang")) {
                    if let Ok(ang) = ang_raw.parse::<i64>() {
                        if !(0..=21_600_000).contains(&ang) {
                            rep.push(
                                "DML_GRAD_LIN_ANG_RANGE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("a:lin ang={} outside [0..21600000]", ang),
                            );
                        }
                    }
                }
            }
            "path" => {
                if let Some(p) = c.attr("path").or_else(|| c.attr_by_local("path")) {
                    if !matches!(p, "shape" | "circle" | "rect") {
                        rep.push(
                            "DML_GRAD_INVALID_PATH_TYPE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid a:path path='{}'", p),
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_grad_stop_pos(raw: &str) -> Option<i64> {
    if let Some(pct) = raw.strip_suffix('%') {
        let f: f64 = pct.parse().ok()?;
        Some((f * 1000.0).round() as i64)
    } else {
        raw.parse::<i64>().ok()
    }
}

fn check_patt_fill(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(prst) = el.attr("prst").or_else(|| el.attr_by_local("prst")) {
        if VALID_PRESET_PATTERNS.binary_search(&prst).is_err() {
            rep.push(
                "DML_PATTFILL_UNKNOWN_PRESET",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("unknown a:pattFill prst='{}'", prst),
            );
        }
    }
}

fn check_blip_fill(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    for c in el.child_elements() {
        if c.local_name() == "tile" {
            if let Some(flip) = c.attr("flip") {
                if !matches!(flip, "none" | "x" | "y" | "xy") {
                    rep.push(
                        "DML_TILE_INVALID_FLIP",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("invalid a:tile flip='{}'", flip),
                    );
                }
            }
            if let Some(algn) = c.attr("algn") {
                if !matches!(
                    algn,
                    "tl" | "t" | "tr" | "l" | "ctr" | "r" | "bl" | "b" | "br"
                ) {
                    rep.push(
                        "DML_TILE_INVALID_ALIGN",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("invalid a:tile algn='{}'", algn),
                    );
                }
            }
        }
    }
}

fn check_line_properties(
    ln: &XmlElement,
    part_name: &str,
    audit: &mut DrawingMlFillLineAudit,
    rep: &mut ValidationReport,
) {
    if let Some(w_raw) = ln.attr("w").or_else(|| ln.attr_by_local("w")) {
        match w_raw.parse::<i64>() {
            Ok(w) if (0..=MAX_LINE_WIDTH_EMU).contains(&w) => {}
            _ => {
                rep.push(
                    "DML_LINE_WIDTH_OUT_OF_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("line width w='{}' outside [0..20116800] EMU", w_raw),
                );
            }
        }
    }

    if let Some(cap) = ln.attr("cap").or_else(|| ln.attr_by_local("cap")) {
        if !matches!(cap, "rnd" | "sq" | "flat") {
            rep.push(
                "DML_LINE_INVALID_CAP",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid line cap='{}'", cap),
            );
        }
    }

    if let Some(cmpd) = ln.attr("cmpd").or_else(|| ln.attr_by_local("cmpd")) {
        if !matches!(cmpd, "sng" | "dbl" | "thickThin" | "thinThick" | "tri") {
            rep.push(
                "DML_LINE_INVALID_COMPOUND",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid line cmpd='{}'", cmpd),
            );
        }
    }

    if let Some(algn) = ln.attr("algn").or_else(|| ln.attr_by_local("algn")) {
        if !matches!(algn, "ctr" | "in") {
            rep.push(
                "DML_LINE_INVALID_ALIGN",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid line algn='{}'", algn),
            );
        }
    }

    for c in ln.child_elements() {
        match c.local_name() {
            "prstDash" => {
                if let Some(v) = c.attr("val").or_else(|| c.attr_by_local("val")) {
                    if !VALID_PRESET_DASHES.contains(&v) {
                        rep.push(
                            "DML_LINE_UNKNOWN_PRESET_DASH",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("unknown preset dash val='{}'", v),
                        );
                    }
                }
            }
            "custDash" => {
                audit.custom_dashes_checked += 1;
                for ds in c.child_elements().filter(|x| x.local_name() == "ds") {
                    for attr_k in ["d", "sp"] {
                        if let Some(raw) = ds.attr(attr_k) {
                            let t = raw.strip_suffix('%').unwrap_or(raw);
                            if t.parse::<f64>().map(|v| v < 0.0).unwrap_or(true) {
                                rep.push(
                                    "DML_CUSTDASH_NEGATIVE_STOP",
                                    WordConformanceTier::EditRefusedCorrupt,
                                    Some(part_name.to_string()),
                                    format!(
                                        "a:ds {}='{}' must be non-negative percentage",
                                        attr_k, raw
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            "miter" => {
                if let Some(lim_raw) = c.attr("lim").or_else(|| c.attr_by_local("lim")) {
                    let t = lim_raw.strip_suffix('%').unwrap_or(lim_raw);
                    if t.parse::<f64>().map(|v| v < 0.0).unwrap_or(true) {
                        rep.push(
                            "DML_MITER_NEGATIVE_LIMIT",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("a:miter lim='{}' cannot be negative", lim_raw),
                        );
                    }
                }
            }
            "headEnd" | "tailEnd" => {
                audit.arrow_line_ends_checked += 1;
                if let Some(tp) = c.attr("type").or_else(|| c.attr_by_local("type")) {
                    if VALID_LINE_END_TYPES.binary_search(&tp).is_err() {
                        rep.push(
                            "DML_LINE_END_INVALID_TYPE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("invalid {} type='{}'", c.local_name(), tp),
                        );
                    }
                }
                for dim in ["w", "len"] {
                    if let Some(sz) = c.attr(dim) {
                        if !matches!(sz, "sm" | "med" | "lg") {
                            rep.push(
                                "DML_LINE_END_INVALID_SIZE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!(
                                    "invalid {} {}='{}' (expected sm, med, or lg)",
                                    c.local_name(),
                                    dim,
                                    sz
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
