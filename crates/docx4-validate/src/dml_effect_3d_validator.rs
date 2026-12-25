use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DmlEffects3dAudit {
    pub outer_shadows: usize,
    pub inner_shadows: usize,
    pub glow_effects: usize,
    pub soft_edge_effects: usize,
    pub reflection_effects: usize,
    pub picture_effects: usize,
    pub scene3d_blocks: usize,
    pub sp3d_bevel_blocks: usize,
    pub w14_text_effects: usize,
}

const VALID_CAMERA_PRESETS: &[&str] = &[
    "isometricBottomDown",
    "isometricBottomUp",
    "isometricLeftDown",
    "isometricLeftUp",
    "isometricOffAxis1Left",
    "isometricOffAxis1Right",
    "isometricOffAxis1Top",
    "isometricOffAxis2Left",
    "isometricOffAxis2Right",
    "isometricOffAxis2Top",
    "isometricOffAxis3Bottom",
    "isometricOffAxis3Left",
    "isometricOffAxis3Right",
    "isometricOffAxis4Bottom",
    "isometricOffAxis4Left",
    "isometricOffAxis4Right",
    "isometricRightDown",
    "isometricRightUp",
    "isometricTopDown",
    "isometricTopUp",
    "legacyObliqueBottom",
    "legacyObliqueBottomLeft",
    "legacyObliqueBottomRight",
    "legacyObliqueFront",
    "legacyObliqueLeft",
    "legacyObliqueRight",
    "legacyObliqueTop",
    "legacyObliqueTopLeft",
    "legacyObliqueTopRight",
    "legacyPerspectiveBottom",
    "legacyPerspectiveBottomLeft",
    "legacyPerspectiveBottomRight",
    "legacyPerspectiveFront",
    "legacyPerspectiveLeft",
    "legacyPerspectiveRight",
    "legacyPerspectiveTop",
    "legacyPerspectiveTopLeft",
    "legacyPerspectiveTopRight",
    "obliqueBottom",
    "obliqueBottomLeft",
    "obliqueBottomRight",
    "obliqueLeft",
    "obliqueRight",
    "obliqueTop",
    "obliqueTopLeft",
    "obliqueTopRight",
    "orthographicFront",
    "perspectiveAbove",
    "perspectiveAboveLeftFacing",
    "perspectiveAboveRightFacing",
    "perspectiveBelow",
    "perspectiveContrastingLeftFacing",
    "perspectiveContrastingRightFacing",
    "perspectiveFront",
    "perspectiveHeroicExtremeLeftFacing",
    "perspectiveHeroicExtremeRightFacing",
    "perspectiveHeroicLeftFacing",
    "perspectiveHeroicRightFacing",
    "perspectiveLeft",
    "perspectiveRelaxed",
    "perspectiveRelaxedModerately",
    "perspectiveRight",
];

const VALID_BEVEL_PRESETS: &[&str] = &[
    "angle",
    "artDeco",
    "circle",
    "convex",
    "coolSlant",
    "cross",
    "divot",
    "hardEdge",
    "relaxedInset",
    "riblet",
    "slope",
    "softRound",
];

const VALID_MATERIAL_PRESETS: &[&str] = &[
    "clear",
    "dkEdge",
    "flat",
    "legacyMatte",
    "legacyMetal",
    "legacyPlastic",
    "legacyWireframe",
    "matte",
    "metal",
    "plastic",
    "powder",
    "softEdge",
    "softmetal",
    "translucentPowder",
    "warmMatte",
];

pub fn validate_dml_effects_and_3d(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> DmlEffects3dAudit {
    let mut audit = DmlEffects3dAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_effects_and_3d(&doc.root, part_name, &mut audit, rep);
    }

    audit
}

fn walk_effects_and_3d(
    root: &XmlElement,
    part_name: &str,
    audit: &mut DmlEffects3dAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        let prefix = el.prefix();
        match el.local_name() {
            "outerShdw" => {
                audit.outer_shadows += 1;
                validate_shadow_params(el, part_name, rep);
            }
            "innerShdw" => {
                audit.inner_shadows += 1;
                validate_shadow_params(el, part_name, rep);
            }
            "glow" => {
                audit.glow_effects += 1;
                validate_non_negative_emu_attr(el, "rad", part_name, "DML_GLOW_NEGATIVE_RAD", rep);
            }
            "softEdge" => {
                audit.soft_edge_effects += 1;
                validate_non_negative_emu_attr(
                    el,
                    "rad",
                    part_name,
                    "DML_SOFTEDGE_NEGATIVE_RAD",
                    rep,
                );
            }
            "reflection" => {
                audit.reflection_effects += 1;
                validate_non_negative_emu_attr(
                    el,
                    "blurRad",
                    part_name,
                    "DML_REFLECTION_NEGATIVE_BLUR",
                    rep,
                );
                validate_non_negative_emu_attr(
                    el,
                    "dist",
                    part_name,
                    "DML_REFLECTION_NEGATIVE_DIST",
                    rep,
                );
            }
            "duotone" => {
                audit.picture_effects += 1;
                let clr_cnt = el.child_elements().count();
                if clr_cnt != 2 {
                    rep.push(
                        "DML_DUOTONE_COLOR_ARITY",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!(
                            "<a:duotone> requires exactly 2 color children, found {}",
                            clr_cnt
                        ),
                    );
                }
            }
            "lum" | "biLevel" | "alphaBiLevel" | "clrChange" | "grayscl" | "blur" => {
                audit.picture_effects += 1;
            }
            "srcRect" | "fillRect" => {
                validate_crop_rect_percentages(el, part_name, rep);
            }
            "scene3d" => {
                audit.scene3d_blocks += 1;
                validate_scene3d_element(el, part_name, rep);
            }
            "sp3d" | "props3d" => {
                audit.sp3d_bevel_blocks += 1;
                validate_sp3d_element(el, part_name, rep);
            }
            "textOutline" | "textFill" | "ligatures" | "numForm" | "numSpacing"
            | "stylisticSets"
                if prefix == "w14" =>
            {
                audit.w14_text_effects += 1;
            }
            _ => {}
        }

        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn validate_shadow_params(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    validate_non_negative_emu_attr(el, "blurRad", part_name, "DML_SHADOW_NEGATIVE_BLUR", rep);
    validate_non_negative_emu_attr(el, "dist", part_name, "DML_SHADOW_NEGATIVE_DIST", rep);
    if let Some(dir_raw) = el.attr("dir").or_else(|| el.attr_by_local("dir")) {
        if let Ok(dir) = dir_raw.parse::<i64>() {
            if !(0..=21_600_000).contains(&dir) {
                rep.push(
                    "DML_SHADOW_DIR_OUT_OF_RANGE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("{} dir={} outside [0..21600000]", el.qname, dir),
                );
            }
        }
    }
    let has_color = el.child_elements().any(|c| {
        matches!(
            c.local_name(),
            "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "scrgbClr" | "hslClr"
        )
    });
    if !has_color {
        rep.push(
            "DML_SHADOW_MISSING_COLOR",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            format!("<{}> requires a child color element", el.qname),
        );
    }
}

fn validate_non_negative_emu_attr(
    el: &XmlElement,
    key: &str,
    part_name: &str,
    code: &'static str,
    rep: &mut ValidationReport,
) {
    if let Some(raw) = el.attr(key).or_else(|| el.attr_by_local(key)) {
        match raw.parse::<i64>() {
            Ok(v) if v < 0 => {
                rep.push(
                    code,
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("<{}> {}={} cannot be negative", el.qname, key, v),
                );
            }
            Ok(_) => {}
            Err(_) => {
                rep.push(
                    code,
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("<{}> {}='{}' must be integer EMU", el.qname, key, raw),
                );
            }
        }
    }
}

fn validate_crop_rect_percentages(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let parse_side = |k: &str| -> i64 {
        el.attr(k)
            .and_then(|s| s.strip_suffix('%').unwrap_or(s).parse::<i64>().ok())
            .unwrap_or(0)
    };
    let l = parse_side("l");
    let r = parse_side("r");
    let t = parse_side("t");
    let b = parse_side("b");
    if l + r >= 100_000 && el.local_name() == "srcRect" {
        rep.push(
            "DML_SRCRECT_HORIZONTAL_COLLAPSE",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!(
                "a:srcRect left+right crop ({}+{}) leaves <= 0% visible width",
                l, r
            ),
        );
    }
    if t + b >= 100_000 && el.local_name() == "srcRect" {
        rep.push(
            "DML_SRCRECT_VERTICAL_COLLAPSE",
            WordConformanceTier::Warning,
            Some(part_name.to_string()),
            format!(
                "a:srcRect top+bottom crop ({}+{}) leaves <= 0% visible height",
                t, b
            ),
        );
    }
}

fn validate_scene3d_element(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    let mut has_camera = false;
    let mut has_light_rig = false;
    for c in el.child_elements() {
        match c.local_name() {
            "camera" => {
                has_camera = true;
                match c.attr("prst").or_else(|| c.attr_by_local("prst")) {
                    Some(prst) => {
                        if VALID_CAMERA_PRESETS.binary_search(&prst).is_err() {
                            rep.push(
                                "DML_3D_UNKNOWN_CAMERA_PRESET",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("unknown 3D camera preset '{}'", prst),
                            );
                        }
                    }
                    None => {
                        rep.push(
                            "DML_3D_CAMERA_MISSING_PRST",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            "<a:camera> missing required prst attribute",
                        );
                    }
                }
                if let Some(fov_raw) = c.attr("fov").or_else(|| c.attr_by_local("fov")) {
                    if let Ok(fov) = fov_raw.parse::<i64>() {
                        if !(0..=10_800_000).contains(&fov) {
                            rep.push(
                                "DML_3D_CAMERA_FOV_RANGE",
                                WordConformanceTier::EditRefusedCorrupt,
                                Some(part_name.to_string()),
                                format!("camera fov={} outside [0..10800000] (0..180 deg)", fov),
                            );
                        }
                    }
                }
            }
            "lightRig" => {
                has_light_rig = true;
                if c.attr("rig").or_else(|| c.attr_by_local("rig")).is_none()
                    || c.attr("dir").or_else(|| c.attr_by_local("dir")).is_none()
                {
                    rep.push(
                        "DML_3D_LIGHTRIG_MISSING_ATTRS",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        "<a:lightRig> requires both rig and dir attributes",
                    );
                }
            }
            _ => {}
        }
    }
    if !has_camera || !has_light_rig {
        rep.push(
            "DML_3D_INCOMPLETE_SCENE",
            WordConformanceTier::EditRefusedCorrupt,
            Some(part_name.to_string()),
            "scene3d requires both camera and lightRig children",
        );
    }
}

fn validate_sp3d_element(el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    validate_non_negative_emu_attr(
        el,
        "extrusionH",
        part_name,
        "DML_3D_NEGATIVE_EXTRUSION",
        rep,
    );
    validate_non_negative_emu_attr(el, "contourW", part_name, "DML_3D_NEGATIVE_CONTOUR", rep);
    if let Some(mat) = el
        .attr("prstMaterial")
        .or_else(|| el.attr_by_local("prstMaterial"))
    {
        if VALID_MATERIAL_PRESETS.binary_search(&mat).is_err() {
            rep.push(
                "DML_3D_UNKNOWN_MATERIAL",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("unknown 3D material preset '{}'", mat),
            );
        }
    }
    for c in el.child_elements() {
        if matches!(c.local_name(), "bevelT" | "bevelB") {
            validate_non_negative_emu_attr(c, "w", part_name, "DML_3D_NEGATIVE_BEVEL_DIM", rep);
            validate_non_negative_emu_attr(c, "h", part_name, "DML_3D_NEGATIVE_BEVEL_DIM", rep);
            if let Some(prst) = c.attr("prst").or_else(|| c.attr_by_local("prst")) {
                if VALID_BEVEL_PRESETS.binary_search(&prst).is_err() {
                    rep.push(
                        "DML_3D_UNKNOWN_BEVEL_PRESET",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("unknown 3D bevel preset '{}'", prst),
                    );
                }
            }
        }
    }
}
