use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const ECMA376_PRESET_SHAPES_SORTED: [&str; 187] = [
    "accentBorderCallout1",
    "accentBorderCallout2",
    "accentBorderCallout3",
    "accentCallout1",
    "accentCallout2",
    "accentCallout3",
    "actionButtonBackPrevious",
    "actionButtonBeginning",
    "actionButtonBlank",
    "actionButtonDocument",
    "actionButtonEnd",
    "actionButtonForwardNext",
    "actionButtonHelp",
    "actionButtonHome",
    "actionButtonInformation",
    "actionButtonMovie",
    "actionButtonReturn",
    "actionButtonSound",
    "arc",
    "bentArrow",
    "bentConnector2",
    "bentConnector3",
    "bentConnector4",
    "bentConnector5",
    "bentUpArrow",
    "bevel",
    "blockArc",
    "borderCallout1",
    "borderCallout2",
    "borderCallout3",
    "bracePair",
    "bracketPair",
    "callout1",
    "callout2",
    "callout3",
    "can",
    "chartPlus",
    "chartStar",
    "chartX",
    "chevron",
    "chord",
    "circularArrow",
    "cloud",
    "cloudCallout",
    "corner",
    "cornerTabs",
    "cube",
    "curvedConnector2",
    "curvedConnector3",
    "curvedConnector4",
    "curvedConnector5",
    "curvedDownArrow",
    "curvedLeftArrow",
    "curvedRightArrow",
    "curvedUpArrow",
    "decagon",
    "diagStripe",
    "diamond",
    "dodecagon",
    "donut",
    "doubleWave",
    "downArrow",
    "downArrowCallout",
    "ellipse",
    "ellipseRibbon",
    "ellipseRibbon2",
    "flowChartAlternateProcess",
    "flowChartCollate",
    "flowChartConnector",
    "flowChartDecision",
    "flowChartDelay",
    "flowChartDisplay",
    "flowChartDocument",
    "flowChartExtract",
    "flowChartInputOutput",
    "flowChartInternalStorage",
    "flowChartMagneticDisk",
    "flowChartMagneticDrum",
    "flowChartMagneticTape",
    "flowChartManualInput",
    "flowChartManualOperation",
    "flowChartMerge",
    "flowChartMultidocument",
    "flowChartOfflineStorage",
    "flowChartOffpageConnector",
    "flowChartOnlineStorage",
    "flowChartOr",
    "flowChartPredefinedProcess",
    "flowChartPreparation",
    "flowChartProcess",
    "flowChartPunchedCard",
    "flowChartPunchedTape",
    "flowChartSort",
    "flowChartSummingJunction",
    "flowChartTerminator",
    "foldedCorner",
    "frame",
    "funnel",
    "gear6",
    "gear9",
    "halfFrame",
    "heart",
    "heptagon",
    "hexagon",
    "homePlate",
    "horizontalScroll",
    "irregularSeal1",
    "irregularSeal2",
    "leftArrow",
    "leftArrowCallout",
    "leftBrace",
    "leftBracket",
    "leftCircularArrow",
    "leftRightArrow",
    "leftRightArrowCallout",
    "leftRightCircularArrow",
    "leftRightRibbon",
    "leftRightUpArrow",
    "leftUpArrow",
    "lightningBolt",
    "line",
    "lineInv",
    "mathDivide",
    "mathEqual",
    "mathMinus",
    "mathMultiply",
    "mathNotEqual",
    "mathPlus",
    "moon",
    "nonIsoscelesTrapezoid",
    "noSmoking",
    "notchedRightArrow",
    "octagon",
    "parallelogram",
    "pentagon",
    "pie",
    "pieWedge",
    "plaque",
    "plaqueTabs",
    "plus",
    "quadArrow",
    "quadArrowCallout",
    "rect",
    "ribbon",
    "ribbon2",
    "rightArrow",
    "rightArrowCallout",
    "rightBrace",
    "rightBracket",
    "round1Rect",
    "round2DiagRect",
    "round2SameRect",
    "roundRect",
    "rtTriangle",
    "smileyFace",
    "snip1Rect",
    "snip2DiagRect",
    "snip2SameRect",
    "snipRoundRect",
    "squareTabs",
    "star10",
    "star12",
    "star16",
    "star24",
    "star32",
    "star4",
    "star5",
    "star6",
    "star7",
    "star8",
    "straightConnector1",
    "stripedRightArrow",
    "sun",
    "swooshArrow",
    "teardrop",
    "trapezoid",
    "triangle",
    "upArrow",
    "upArrowCallout",
    "upDownArrow",
    "upDownArrowCallout",
    "uturnArrow",
    "verticalScroll",
    "wave",
    "wedgeEllipseCallout",
    "wedgeRectCallout",
    "wedgeRoundRectCallout",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DmlGeometryAudit {
    pub preset_shapes_checked: usize,
    pub custom_geometries_checked: usize,
    pub guide_formulas_checked: usize,
    pub custom_paths_checked: usize,
    pub path_commands_checked: usize,
}

pub fn is_valid_ecma376_preset_shape(prst: &str) -> bool {
    ECMA376_PRESET_SHAPES_SORTED.binary_search(&prst).is_ok()
}

pub fn validate_dml_geometries_in_package(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> DmlGeometryAudit {
    let mut audit = DmlGeometryAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_geometry_elements(&doc.root, part_name, &mut audit, rep);
    }

    audit
}

fn walk_geometry_elements(
    root: &XmlElement,
    part_name: &str,
    audit: &mut DmlGeometryAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        match el.local_name() {
            "prstGeom" => {
                audit.preset_shapes_checked += 1;
                validate_preset_geom(el, part_name, audit, rep);
            }
            "custGeom" => {
                audit.custom_geometries_checked += 1;
                validate_custom_geom(el, part_name, audit, rep);
            }
            "prstTxWarp" => {
                validate_preset_text_warp(el, part_name, audit, rep);
            }
            _ => {}
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn validate_preset_geom(
    el: &XmlElement,
    part_name: &str,
    audit: &mut DmlGeometryAudit,
    rep: &mut ValidationReport,
) {
    match el.attr("prst").or_else(|| el.attr_by_local("prst")) {
        Some(prst) => {
            if !is_valid_ecma376_preset_shape(prst) {
                rep.push(
                    "DML_UNKNOWN_PRESET_GEOM",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("unknown ECMA-376 preset shape a:prstGeom prst='{}'", prst),
                );
            }
        }
        None => {
            rep.push(
                "DML_MISSING_PRESET_ATTR",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<a:prstGeom> missing required prst attribute",
            );
        }
    }

    for c in el.child_elements() {
        if c.local_name() == "avLst" {
            validate_guide_list(c, true, part_name, audit, rep);
        }
    }
}

fn validate_preset_text_warp(
    el: &XmlElement,
    part_name: &str,
    audit: &mut DmlGeometryAudit,
    rep: &mut ValidationReport,
) {
    if let Some(prst) = el.attr("prst") {
        if !prst.starts_with("text") {
            rep.push(
                "DML_INVALID_TEXT_WARP_PRESET",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("invalid a:prstTxWarp prst='{}'", prst),
            );
        }
    }
    for c in el.child_elements() {
        if c.local_name() == "avLst" {
            validate_guide_list(c, true, part_name, audit, rep);
        }
    }
}

fn validate_custom_geom(
    el: &XmlElement,
    part_name: &str,
    audit: &mut DmlGeometryAudit,
    rep: &mut ValidationReport,
) {
    let mut has_path_lst = false;
    for c in el.child_elements() {
        match c.local_name() {
            "avLst" => validate_guide_list(c, true, part_name, audit, rep),
            "gdLst" => validate_guide_list(c, false, part_name, audit, rep),
            "pathLst" => {
                has_path_lst = true;
                validate_path_list(c, part_name, audit, rep);
            }
            "rect" => {
                for req in ["l", "t", "r", "b"] {
                    if c.attr(req).is_none() {
                        rep.push(
                            "DML_CUSTGEOM_RECT_MISSING_SIDE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("a:custGeom <a:rect> missing '{}' coordinate/guide", req),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    if !has_path_lst {
        rep.push(
            "DML_CUSTGEOM_MISSING_PATHLST",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "<a:custGeom> missing required <a:pathLst>",
        );
    }
}

fn validate_guide_list(
    lst: &XmlElement,
    adjust_values_only: bool,
    part_name: &str,
    audit: &mut DmlGeometryAudit,
    rep: &mut ValidationReport,
) {
    for gd in lst.child_elements().filter(|c| c.local_name() == "gd") {
        audit.guide_formulas_checked += 1;
        let name = gd.attr("name").unwrap_or("");
        let fmla = gd.attr("fmla").unwrap_or("");
        if name.trim().is_empty() || fmla.trim().is_empty() {
            rep.push(
                "DML_GUIDE_MISSING_NAME_OR_FMLA",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                "<a:gd> requires non-empty name and fmla attributes",
            );
            continue;
        }
        validate_guide_formula_syntax(fmla, adjust_values_only, part_name, rep);
    }
}

pub(crate) fn validate_guide_formula_syntax(
    fmla: &str,
    adjust_values_only: bool,
    part_name: &str,
    rep: &mut ValidationReport,
) {
    let tokens: Vec<&str> = fmla.split_whitespace().collect();
    if tokens.is_empty() {
        return;
    }
    let op = tokens[0];
    let args = tokens.len() - 1;

    if adjust_values_only && op != "val" {
        rep.push(
            "DML_AVLST_NON_VAL_FORMULA",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("a:avLst guide formula '{}' must use 'val <constant>'", fmla),
        );
        return;
    }

    let expected_arity: Option<usize> = match op {
        "val" | "abs" | "sqrt" => Some(1),
        "+-" | "*/" | "pin" | "?:" => Some(3),
        "+/" => Some(3),
        "sin" | "cos" | "tan" | "atan2" | "cat2" | "sat2" | "min" | "max" | "mod" => {
            if matches!(op, "mod" | "cat2" | "sat2") {
                Some(3)
            } else {
                Some(2)
            }
        }
        _ => None,
    };

    match expected_arity {
        Some(req) => {
            if args != req {
                rep.push(
                    "DML_GUIDE_FORMULA_ARITY",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!(
                        "DrawingML formula '{}' has {} arguments, expected {}",
                        fmla, args, req
                    ),
                );
            }
        }
        None => {
            rep.push(
                "DML_GUIDE_UNKNOWN_OPCODE",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("unknown DrawingML guide opcode '{}' in '{}'", op, fmla),
            );
        }
    }
}

fn validate_path_list(
    path_lst: &XmlElement,
    part_name: &str,
    audit: &mut DmlGeometryAudit,
    rep: &mut ValidationReport,
) {
    for path in path_lst
        .child_elements()
        .filter(|c| c.local_name() == "path")
    {
        audit.custom_paths_checked += 1;
        for axis in ["w", "h"] {
            if let Some(v) = path.attr(axis) {
                if let Ok(n) = v.parse::<i64>() {
                    if n < 0 {
                        rep.push(
                            "DML_PATH_NEGATIVE_COORD_SPACE",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("<a:path> {}={} cannot be negative", axis, n),
                        );
                    }
                }
            }
        }

        for cmd in path.child_elements() {
            audit.path_commands_checked += 1;
            let loc = cmd.local_name();
            let pt_count = cmd
                .child_elements()
                .filter(|c| c.local_name() == "pt")
                .count();
            let expected_pts: Option<usize> = match loc {
                "moveTo" | "lnTo" => Some(1),
                "quadBezTo" => Some(2),
                "cubicBezTo" => Some(3),
                "arcTo" | "close" => Some(0),
                _ => None,
            };
            if let Some(req) = expected_pts {
                if pt_count != req {
                    rep.push(
                        "DML_PATH_CMD_POINT_ARITY",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "<a:{}> requires {} <a:pt> children, found {}",
                            loc, req, pt_count
                        ),
                    );
                }
            }
            if loc == "arcTo" {
                for req_attr in ["wR", "hR", "stAng", "swAng"] {
                    if cmd.attr(req_attr).is_none() {
                        rep.push(
                            "DML_ARCTO_MISSING_PARAM",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("<a:arcTo> missing required '{}' attribute", req_attr),
                        );
                    }
                }
            }
        }
    }
}
