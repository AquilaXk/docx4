use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSectionGeometry {
    pub section_index: usize,
    pub page_width_twips: i64,
    pub page_height_twips: i64,
    pub printable_width_twips: i64,
    pub printable_height_twips: i64,
    pub gutter_twips: i64,
    pub header_dist_twips: i64,
    pub footer_dist_twips: i64,
    pub column_widths_twips: Vec<i64>,
}

pub fn solve_and_audit_section_page_geometries(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    rep: &mut ValidationReport,
) -> Vec<ResolvedSectionGeometry> {
    let mut sections = Vec::new();
    let doc_bytes = match pkg.part_bytes("word/document.xml") {
        Some(b) => b,
        None => return sections,
    };
    let doc = match docx4_xml::parse_xml_bytes(doc_bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return sections,
    };
    let body = match doc.root.child_elements().find(|c| c.local_name() == "body") {
        Some(b) => b,
        None => return sections,
    };

    let mut sect_nodes: Vec<&XmlElement> = Vec::new();
    for child in body.child_elements() {
        if child.local_name() == "p" {
            if let Some(ppr) = child.child_elements().find(|c| c.local_name() == "pPr") {
                if let Some(spr) = ppr.child_elements().find(|c| c.local_name() == "sectPr") {
                    sect_nodes.push(spr);
                }
            }
        } else if child.local_name() == "sectPr" {
            sect_nodes.push(child);
        }
    }

    for (idx, spr) in sect_nodes.into_iter().enumerate() {
        sections.push(compute_single_section_geometry(idx, spr, rep));
    }

    sections
}

fn compute_single_section_geometry(
    section_index: usize,
    spr: &XmlElement,
    rep: &mut ValidationReport,
) -> ResolvedSectionGeometry {
    let mut pw = 12_240i64;
    let mut ph = 15_840i64;
    let mut ml = 1_440i64;
    let mut mr = 1_440i64;
    let mut mt = 1_440i64;
    let mut mb = 1_440i64;
    let mut gutter = 0i64;
    let mut hdr_d = 720i64;
    let mut ftr_d = 720i64;
    let mut cols_el_opt: Option<&XmlElement> = None;

    for c in spr.child_elements() {
        match c.local_name() {
            "pgSz" => {
                if let Some(w) = twip_attr(c, "w") {
                    pw = w;
                }
                if let Some(h) = twip_attr(c, "h") {
                    ph = h;
                }
            }
            "pgMar" => {
                ml = twip_attr(c, "left")
                    .or_else(|| twip_attr(c, "start"))
                    .unwrap_or(1_440);
                mr = twip_attr(c, "right")
                    .or_else(|| twip_attr(c, "end"))
                    .unwrap_or(1_440);
                mt = twip_attr(c, "top").unwrap_or(1_440).abs();
                mb = twip_attr(c, "bottom").unwrap_or(1_440).abs();
                gutter = twip_attr(c, "gutter").unwrap_or(0);
                hdr_d = twip_attr(c, "header").unwrap_or(720);
                ftr_d = twip_attr(c, "footer").unwrap_or(720);
            }
            "cols" => cols_el_opt = Some(c),
            _ => {}
        }
    }

    if gutter < 0 {
        rep.push(
            "GEOM_NEGATIVE_GUTTER",
            WordConformanceTier::EditRefusedCorrupt,
            Some("word/document.xml".to_string()),
            format!("section {} negative gutter={} twips", section_index, gutter),
        );
        gutter = 0;
    }

    let printable_w = (pw - ml - mr - gutter).max(0);
    let printable_h = (ph - mt - mb).max(0);

    let col_widths = match cols_el_opt {
        Some(cols_el) => solve_column_widths(cols_el, printable_w),
        None => vec![printable_w],
    };

    if col_widths.iter().any(|&cw| cw < 360) && printable_w >= 720 {
        rep.push(
            "GEOM_SUB_QUARTER_INCH_COLUMN",
            WordConformanceTier::Warning,
            Some("word/document.xml".to_string()),
            format!(
                "section {} resolves column narrower than 0.25 inch (360 twips)",
                section_index
            ),
        );
    }

    ResolvedSectionGeometry {
        section_index,
        page_width_twips: pw,
        page_height_twips: ph,
        printable_width_twips: printable_w,
        printable_height_twips: printable_h,
        gutter_twips: gutter,
        header_dist_twips: hdr_d,
        footer_dist_twips: ftr_d,
        column_widths_twips: col_widths,
    }
}

fn solve_column_widths(cols_el: &XmlElement, printable_w: i64) -> Vec<i64> {
    let num = twip_attr(cols_el, "num").unwrap_or(1).clamp(1, 45) as usize;
    let space = twip_attr(cols_el, "space").unwrap_or(720).max(0);
    let equal = cols_el
        .attr("w:equalWidth")
        .or_else(|| cols_el.attr_by_local("equalWidth"))
        .map(|v| !matches!(v, "0" | "false" | "off"))
        .unwrap_or(true);

    if !equal {
        let explicit: Vec<i64> = cols_el
            .child_elements()
            .filter(|c| c.local_name() == "col")
            .filter_map(|c| twip_attr(c, "w"))
            .collect();
        if !explicit.is_empty() {
            return explicit;
        }
    }

    if num == 1 {
        return vec![printable_w];
    }
    let total_gaps = space * ((num - 1) as i64);
    let each = ((printable_w - total_gaps) / (num as i64)).max(0);
    vec![each; num]
}

fn twip_attr(el: &XmlElement, key: &str) -> Option<i64> {
    let q = format!("w:{}", key);
    let raw = el.attr(&q).or_else(|| el.attr_by_local(key))?;
    if let Some(pt) = raw.strip_suffix("pt") {
        pt.parse::<f64>().ok().map(|v| (v * 20.0).round() as i64)
    } else {
        raw.parse::<i64>().ok()
    }
}
