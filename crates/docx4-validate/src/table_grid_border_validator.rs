use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

const VALID_BORDER_STYLES: &[&str] = &[
    "apples",
    "archedScallops",
    "babyPacifier",
    "babyRattle",
    "balloons3Colors",
    "balloonsHotAir",
    "basicBlackDashes",
    "basicBlackDots",
    "basicBlackSquares",
    "basicThinLines",
    "basicWhiteDashes",
    "basicWhiteDots",
    "basicWhiteSquares",
    "basicWideInline",
    "basicWideMidline",
    "basicWideOutline",
    "bats",
    "birds",
    "birdsFlight",
    "cabins",
    "cakeSlice",
    "candyCorn",
    "celticKnotwork",
    "certificateBanner",
    "chainLink",
    "champagneBottle",
    "checkedBarBlack",
    "checkedBarColor",
    "checkered",
    "christmasTree",
    "circlesLines",
    "circlesRectangles",
    "classicalWave",
    "clocks",
    "compass",
    "confetti",
    "confettiGrays",
    "confettiOutline",
    "confettiStreamers",
    "confettiWhite",
    "cornerTriangles",
    "couponCutoutDashes",
    "couponCutoutDots",
    "crazyMaze",
    "creaturesButterfly",
    "creaturesFish",
    "creaturesInsects",
    "creaturesLadyBug",
    "crossStitch",
    "cup",
    "custom",
    "dashDotStroked",
    "dashed",
    "dashSmallGap",
    "decoArch",
    "decoArchColor",
    "decoBlocks",
    "diamondsGray",
    "dotDash",
    "dotDotDash",
    "dotted",
    "double",
    "doubleDiamonds",
    "doubleWave",
    "earth1",
    "earth2",
    "eclipsingSquares1",
    "eclipsingSquares2",
    "eggsBlack",
    "fans",
    "film",
    "firecrackers",
    "flowersBlockPrint",
    "flowersDaisies",
    "flowersModern1",
    "flowersModern2",
    "flowersPansy",
    "flowersRedRose",
    "flowersRoses",
    "flowersTeacup",
    "flowersTiny",
    "gems",
    "gingerbreadMan",
    "gradient",
    "handmade1",
    "handmade2",
    "heartBalloon",
    "heartGray",
    "hearts",
    "heebieJeebies",
    "holly",
    "houseFunky",
    "hypnotic",
    "iceCreamCones",
    "inset",
    "lightBulb",
    "lightning1",
    "lightning2",
    "mapPins",
    "mapleLeaf",
    "mapleMuffins",
    "marquee",
    "marqueeToothed",
    "moons",
    "mosaic",
    "musicNotes",
    "nil",
    "none",
    "northwest",
    "outset",
    "ovals",
    "packages",
    "palmsBlack",
    "palmsColor",
    "paperClips",
    "papyrus",
    "partyFavor",
    "partyGlass",
    "pencils",
    "people",
    "peopleHats",
    "peopleWaving",
    "poinsettias",
    "postageStamp",
    "pumpkin1",
    "pushPinNote1",
    "pushPinNote2",
    "pyramids",
    "pyramidsAbove",
    "quadrants",
    "rings",
    "safari",
    "sawtooth",
    "sawtoothGray",
    "scaredCat",
    "seattle",
    "shadowedSquares",
    "sharksTeeth",
    "shorebirdTracks",
    "single",
    "skyrocket",
    "snowflakeFancy",
    "snowflakes",
    "sombrero",
    "southwest",
    "stars",
    "stars3d",
    "starsBlack",
    "starsShadowed",
    "starsTop",
    "sun",
    "swirligig",
    "thick",
    "thickThinLargeGap",
    "thickThinMediumGap",
    "thickThinSmallGap",
    "thinThickLargeGap",
    "thinThickMediumGap",
    "thinThickSmallGap",
    "thinThickThinLargeGap",
    "thinThickThinMediumGap",
    "thinThickThinSmallGap",
    "tornPaper",
    "tornPaperBlack",
    "trees",
    "triangleParty",
    "triangles",
    "tribal1",
    "tribal2",
    "tribal3",
    "tribal4",
    "tribal5",
    "tribal6",
    "triple",
    "twistedLines1",
    "twistedLines2",
    "vine",
    "waveline",
    "weavingAngles",
    "weavingBraid",
    "weavingRibbon",
    "weavingStrips",
    "whiteFlowers",
    "woodwork",
    "xIllusions",
    "zanyTriangles",
    "zigZag",
    "zigZagStitch",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableGridBorderAudit {
    pub tables_inspected: usize,
    pub grid_columns_summed: usize,
    pub rows_reconciled: usize,
    pub vmerge_continuations: usize,
    pub orphan_vmerge_continuations: usize,
    pub borders_validated: usize,
    pub cnf_style_masks_checked: usize,
    pub row_grid_mismatches: usize,
}

pub fn validate_table_grids_and_borders(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> TableGridBorderAudit {
    let mut audit = TableGridBorderAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_tables_in_tree(&doc.root, part_name, strict_mode, &mut audit, rep);
    }

    audit
}

fn walk_tables_in_tree(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut TableGridBorderAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "tbl"
            && (if el.prefix().is_empty() {
                "w"
            } else {
                el.prefix()
            }) == "w"
        {
            audit.tables_inspected += 1;
            inspect_single_table(el, part_name, strict_mode, audit, rep);
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn inspect_single_table(
    tbl: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut TableGridBorderAudit,
    rep: &mut ValidationReport,
) {
    let mut grid_widths: Vec<i64> = Vec::new();

    for c in tbl.child_elements() {
        match c.local_name() {
            "tblPr" => inspect_tbl_pr(c, part_name, audit, rep),
            "tblGrid" => {
                for gc in c.child_elements().filter(|g| g.local_name() == "gridCol") {
                    let w = gc
                        .attr("w:w")
                        .or_else(|| gc.attr_by_local("w"))
                        .and_then(|s| s.strip_suffix("pt").unwrap_or(s).parse::<f64>().ok())
                        .map(|v| v.round() as i64)
                        .unwrap_or(0);
                    if w < 0 {
                        rep.push(
                            "TABLE_NEGATIVE_GRIDCOL_WIDTH",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("w:gridCol has negative width {}", w),
                        );
                    }
                    grid_widths.push(w.max(0));
                }
                audit.grid_columns_summed += grid_widths.len();
            }
            _ => {}
        }
    }

    let expected_cols = grid_widths.len();
    let mut active_vmerge_cols: Vec<bool> = vec![false; expected_cols.max(64)];

    let mut rows: Vec<&XmlElement> = Vec::new();
    collect_direct_table_rows(tbl, &mut rows);

    for tr in rows {
        audit.rows_reconciled += 1;
        reconcile_single_table_row(
            tr,
            expected_cols,
            &mut active_vmerge_cols,
            part_name,
            strict_mode,
            audit,
            rep,
        );
    }
}

fn collect_direct_table_rows<'a>(container: &'a XmlElement, out: &mut Vec<&'a XmlElement>) {
    for c in container.child_elements() {
        match c.local_name() {
            "tr" => out.push(c),
            "sdt" => {
                if let Some(sc) = c.child_elements().find(|x| x.local_name() == "sdtContent") {
                    collect_direct_table_rows(sc, out);
                }
            }
            "customXml" | "ins" | "del" => collect_direct_table_rows(c, out),
            _ => {}
        }
    }
}

fn collect_direct_row_cells<'a>(container: &'a XmlElement, out: &mut Vec<&'a XmlElement>) {
    for c in container.child_elements() {
        match c.local_name() {
            "tc" => out.push(c),
            "sdt" => {
                if let Some(sc) = c.child_elements().find(|x| x.local_name() == "sdtContent") {
                    collect_direct_row_cells(sc, out);
                }
            }
            "customXml" | "ins" | "del" => collect_direct_row_cells(c, out),
            _ => {}
        }
    }
}

fn inspect_tbl_pr(
    tbl_pr: &XmlElement,
    part_name: &str,
    audit: &mut TableGridBorderAudit,
    rep: &mut ValidationReport,
) {
    for c in tbl_pr.child_elements() {
        match c.local_name() {
            "tblBorders" => inspect_border_group(c, part_name, audit, rep),
            "tblCellMar" => inspect_cell_margins(c, part_name, rep),
            "tblLook" => {
                if let Some(val) = c.attr("w:val").or_else(|| c.attr_by_local("val")) {
                    if val.len() != 4 || !val.bytes().all(|b| b.is_ascii_hexdigit()) {
                        rep.push(
                            "TABLE_INVALID_TBLLOOK_HEX4",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!("w:tblLook w:val='{}' must be 4 hexadecimal digits", val),
                        );
                    }
                }
            }
            "cnfStyle" => inspect_cnf_style(c, part_name, audit, rep),
            _ => {}
        }
    }
}

fn reconcile_single_table_row(
    tr: &XmlElement,
    expected_cols: usize,
    active_vmerge: &mut Vec<bool>,
    part_name: &str,
    strict_mode: bool,
    audit: &mut TableGridBorderAudit,
    rep: &mut ValidationReport,
) {
    let mut grid_before = 0usize;
    let mut grid_after = 0usize;

    for c in tr.child_elements() {
        match c.local_name() {
            "trPr" => {
                for sub in c.child_elements() {
                    match sub.local_name() {
                        "gridBefore" => {
                            grid_before = parse_non_neg_usize(sub, "val").unwrap_or(0);
                        }
                        "gridAfter" => {
                            grid_after = parse_non_neg_usize(sub, "val").unwrap_or(0);
                        }
                        "cnfStyle" => inspect_cnf_style(sub, part_name, audit, rep),
                        _ => {}
                    }
                }
            }
            "tblPrEx" => {
                for sub in c.child_elements() {
                    if sub.local_name() == "tblBorders" {
                        inspect_border_group(sub, part_name, audit, rep);
                    } else if sub.local_name() == "tblCellMar" {
                        inspect_cell_margins(sub, part_name, rep);
                    }
                }
            }
            _ => {}
        }
    }

    let mut next_vmerge = vec![false; active_vmerge.len()];
    let mut col_cursor = grid_before;
    let mut cells = Vec::new();
    collect_direct_row_cells(tr, &mut cells);

    for tc in cells {
        let mut span = 1usize;
        let mut vmerge_state: Option<&str> = None;

        if let Some(tc_pr) = tc.child_elements().find(|x| x.local_name() == "tcPr") {
            for prop in tc_pr.child_elements() {
                match prop.local_name() {
                    "gridSpan" => {
                        if let Some(s) = parse_non_neg_usize(prop, "val") {
                            if s >= 1 {
                                span = s;
                            }
                        }
                    }
                    "vMerge" => {
                        let mode = prop
                            .attr("w:val")
                            .or_else(|| prop.attr_by_local("val"))
                            .unwrap_or("continue");
                        vmerge_state = Some(mode);
                    }
                    "tcBorders" => inspect_border_group(prop, part_name, audit, rep),
                    "tcMar" => inspect_cell_margins(prop, part_name, rep),
                    "cnfStyle" => inspect_cnf_style(prop, part_name, audit, rep),
                    _ => {}
                }
            }
        }

        if col_cursor + span > next_vmerge.len() {
            next_vmerge.resize(col_cursor + span + 16, false);
            active_vmerge.resize(col_cursor + span + 16, false);
        }

        match vmerge_state {
            Some("restart") => {
                for slot in &mut next_vmerge[col_cursor..col_cursor + span] {
                    *slot = true;
                }
            }
            Some("continue") | Some("") => {
                audit.vmerge_continuations += 1;
                if !active_vmerge[col_cursor] {
                    audit.orphan_vmerge_continuations += 1;
                    if strict_mode {
                        rep.push(
                            "TABLE_VMERGE_ORPHAN_CONTINUE",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "w:vMerge continue at grid column {} has no preceding restart",
                                col_cursor
                            ),
                        );
                    }
                }
                for slot in &mut next_vmerge[col_cursor..col_cursor + span] {
                    *slot = true;
                }
            }
            Some(other) => {
                rep.push(
                    "TABLE_INVALID_VMERGE_VAL",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid w:vMerge w:val='{}'", other),
                );
            }
            None => {}
        }

        col_cursor += span;
    }

    let total_row_cols = col_cursor + grid_after;
    if expected_cols > 0 && total_row_cols != expected_cols {
        audit.row_grid_mismatches += 1;
        if strict_mode {
            rep.push(
                "TABLE_ROW_GRID_SPAN_MISMATCH",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "row grid span {} (gridBefore={} + cells + gridAfter={}) != tblGrid columns {}",
                    total_row_cols, grid_before, grid_after, expected_cols
                ),
            );
        }
    }

    *active_vmerge = next_vmerge;
}

fn parse_non_neg_usize(el: &XmlElement, local: &str) -> Option<usize> {
    let q = format!("w:{}", local);
    el.attr(&q)
        .or_else(|| el.attr_by_local(local))
        .and_then(|v| v.parse::<usize>().ok())
}

fn inspect_border_group(
    borders_el: &XmlElement,
    part_name: &str,
    audit: &mut TableGridBorderAudit,
    rep: &mut ValidationReport,
) {
    for b in borders_el.child_elements() {
        audit.borders_validated += 1;
        if let Some(val) = b.attr("w:val").or_else(|| b.attr_by_local("val")) {
            if VALID_BORDER_STYLES.binary_search(&val).is_err() {
                rep.push(
                    "TABLE_INVALID_BORDER_STYLE",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("unknown ST_Border val='{}' on <{}>", val, b.qname),
                );
            }
        } else {
            rep.push(
                "TABLE_BORDER_MISSING_VAL",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("border element <{}> missing required w:val", b.qname),
            );
        }

        if let Some(sz_raw) = b.attr("w:sz").or_else(|| b.attr_by_local("sz")) {
            match sz_raw.parse::<i64>() {
                Ok(sz) if (0..=255).contains(&sz) => {}
                _ => {
                    rep.push(
                        "TABLE_BORDER_SZ_RANGE",
                        WordConformanceTier::Warning,
                        Some(part_name.to_string()),
                        format!(
                            "border <{}> w:sz='{}' outside [0..255] eighth-points",
                            b.qname, sz_raw
                        ),
                    );
                }
            }
        }

        if let Some(clr) = b.attr("w:color").or_else(|| b.attr_by_local("color")) {
            if clr != "auto" && (clr.len() != 6 || !clr.bytes().all(|ch| ch.is_ascii_hexdigit())) {
                rep.push(
                    "TABLE_BORDER_INVALID_COLOR",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("border <{}> invalid w:color='{}'", b.qname, clr),
                );
            }
        }
    }
}

fn inspect_cell_margins(mar_el: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    for side in mar_el.child_elements() {
        if let Some(w_raw) = side.attr("w:w").or_else(|| side.attr_by_local("w")) {
            let trimmed = w_raw.strip_suffix("pt").unwrap_or(w_raw);
            if let Ok(val) = trimmed.parse::<f64>() {
                if val < 0.0 {
                    rep.push(
                        "TABLE_NEGATIVE_CELL_MARGIN",
                        WordConformanceTier::EditRefusedCorrupt,
                        Some(part_name.to_string()),
                        format!("<{}> cell margin {} cannot be negative", side.qname, w_raw),
                    );
                }
            }
        }
    }
}

fn inspect_cnf_style(
    cnf: &XmlElement,
    part_name: &str,
    audit: &mut TableGridBorderAudit,
    rep: &mut ValidationReport,
) {
    audit.cnf_style_masks_checked += 1;
    if let Some(val) = cnf.attr("w:val").or_else(|| cnf.attr_by_local("val")) {
        if val.len() != 12 || !val.bytes().all(|b| b == b'0' || b == b'1') {
            rep.push(
                "TABLE_INVALID_CNFSTYLE_MASK",
                WordConformanceTier::Warning,
                Some(part_name.to_string()),
                format!(
                    "w:cnfStyle w:val='{}' must be a 12-bit '0'/'1' bitstring",
                    val
                ),
            );
        }
    }
}
