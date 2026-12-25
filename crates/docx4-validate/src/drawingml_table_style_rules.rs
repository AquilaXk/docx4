use crate::prop_constraints::is_valid_braced_guid;
use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawingMlTableAudit {
    pub dml_tables_checked: usize,
    pub dml_rows_checked: usize,
    pub dml_cells_checked: usize,
    pub table_style_defs_checked: usize,
}

pub fn validate_drawingml_tables_and_styles(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> DrawingMlTableAudit {
    let mut audit = DrawingMlTableAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        walk_dml_tables(&doc.root, part_name, &mut audit, rep);
    }

    audit
}

fn walk_dml_tables(
    root: &XmlElement,
    part_name: &str,
    audit: &mut DrawingMlTableAudit,
    rep: &mut ValidationReport,
) {
    let mut stack = vec![root];
    while let Some(el) = stack.pop() {
        if el.prefix() == "a" {
            match el.local_name() {
                "tbl" => {
                    audit.dml_tables_checked += 1;
                    inspect_dml_table(el, part_name, audit, rep);
                }
                "tblStyle" if el.attr("styleId").is_some() => {
                    audit.table_style_defs_checked += 1;
                    inspect_dml_tbl_style(el, part_name, rep);
                }
                _ => {}
            }
        }
        for c in el.child_elements() {
            stack.push(c);
        }
    }
}

fn inspect_dml_table(
    tbl: &XmlElement,
    part_name: &str,
    audit: &mut DrawingMlTableAudit,
    rep: &mut ValidationReport,
) {
    let grid_cols = tbl
        .child_elements()
        .find(|c| c.local_name() == "tblGrid")
        .map(|g| {
            let mut cnt = 0usize;
            for gc in g.child_elements().filter(|x| x.local_name() == "gridCol") {
                cnt += 1;
                if let Some(w_raw) = gc.attr("w") {
                    if w_raw.parse::<i64>().map(|w| w < 0).unwrap_or(true) {
                        rep.push(
                            "DML_TBL_INVALID_GRIDCOL_W",
                            WordConformanceTier::EditRefusedCorrupt,
                            Some(part_name.to_string()),
                            format!("a:gridCol invalid w='{}'", w_raw),
                        );
                    }
                }
            }
            cnt
        })
        .unwrap_or(0);

    for tr in tbl.child_elements().filter(|c| c.local_name() == "tr") {
        audit.dml_rows_checked += 1;
        if let Some(h_raw) = tr.attr("h") {
            if h_raw.parse::<i64>().map(|h| h < 0).unwrap_or(true) {
                rep.push(
                    "DML_TR_INVALID_HEIGHT",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("a:tr invalid h='{}'", h_raw),
                );
            }
        }

        let mut row_cells = 0usize;
        for tc in tr.child_elements().filter(|c| c.local_name() == "tc") {
            row_cells += 1;
            audit.dml_cells_checked += 1;
            inspect_dml_cell(tc, part_name, rep);
        }

        if grid_cols > 0 && row_cells != grid_cols {
            rep.push(
                "DML_TR_CELL_COUNT_MISMATCH",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!(
                    "a:tr has {} <a:tc> elements, expected {} matching a:tblGrid",
                    row_cells, grid_cols
                ),
            );
        }
    }
}

fn inspect_dml_cell(tc: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    for span_key in ["gridSpan", "rowSpan"] {
        if let Some(raw) = tc.attr(span_key) {
            if raw.parse::<i32>().map(|s| s < 1).unwrap_or(true) {
                rep.push(
                    "DML_TC_INVALID_SPAN",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("a:tc {}='{}' must be >= 1", span_key, raw),
                );
            }
        }
    }
    if let Some(tc_pr) = tc.child_elements().find(|c| c.local_name() == "tcPr") {
        if let Some(anc) = tc_pr.attr("anchor") {
            if !matches!(anc, "t" | "ctr" | "b") {
                rep.push(
                    "DML_TCPR_INVALID_ANCHOR",
                    WordConformanceTier::EditRefusedCorrupt,
                    Some(part_name.to_string()),
                    format!("invalid a:tcPr anchor='{}'", anc),
                );
            }
        }
    }
}

fn inspect_dml_tbl_style(st: &XmlElement, part_name: &str, rep: &mut ValidationReport) {
    if let Some(sid) = st.attr("styleId") {
        if !is_valid_braced_guid(sid) {
            rep.push(
                "DML_TBLSTYLE_INVALID_GUID",
                WordConformanceTier::EditRefusedCorrupt,
                Some(part_name.to_string()),
                format!("a:tblStyle styleId='{}' must be braced GUID", sid),
            );
        }
    }
}
