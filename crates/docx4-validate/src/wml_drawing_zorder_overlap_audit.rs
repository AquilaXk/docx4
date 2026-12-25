use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawingZOrderAudit {
    pub foreground_anchors: usize,
    pub background_anchors: usize,
    pub duplicate_zorder_heights: usize,
    pub disallow_overlap_anchors: usize,
    pub in_cell_anchors: usize,
}

pub fn validate_drawing_zorder_and_overlaps(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> DrawingZOrderAudit {
    let mut audit = DrawingZOrderAudit::default();

    for (part_name, payload) in &pkg.entries {
        if !part_name.starts_with("word/") || !part_name.ends_with(".xml") {
            continue;
        }
        let doc = match docx4_xml::parse_xml_bytes(payload.bytes(), xml_limits) {
            Ok(d) => d,
            Err(_) => continue,
        };
        inspect_part_anchor_zorders(&doc.root, part_name, strict_mode, &mut audit, rep);
    }

    audit
}

fn inspect_part_anchor_zorders(
    root: &XmlElement,
    part_name: &str,
    strict_mode: bool,
    audit: &mut DrawingZOrderAudit,
    rep: &mut ValidationReport,
) {
    let mut z_counts: BTreeMap<(bool, u32), usize> = BTreeMap::new();
    let mut stack: Vec<(&XmlElement, bool, bool)> = vec![(root, false, false)];

    while let Some((el, in_table_cell, in_fallback)) = stack.pop() {
        let now_cell = in_table_cell || el.local_name() == "tc";
        let now_fb = in_fallback || el.qname == "mc:Fallback";

        if !now_fb && el.local_name() == "anchor" && el.prefix() == "wp" {
            let behind = el
                .attr("behindDoc")
                .map(|v| matches!(v, "1" | "true"))
                .unwrap_or(false);
            if behind {
                audit.background_anchors += 1;
            } else {
                audit.foreground_anchors += 1;
            }

            let allow_ov = el
                .attr("allowOverlap")
                .map(|v| matches!(v, "1" | "true"))
                .unwrap_or(true);
            if !allow_ov {
                audit.disallow_overlap_anchors += 1;
            }

            let layout_in_cell = el
                .attr("layoutInCell")
                .map(|v| matches!(v, "1" | "true"))
                .unwrap_or(true);
            if now_cell && layout_in_cell {
                audit.in_cell_anchors += 1;
            }

            if let Some(rh) = el
                .attr("relativeHeight")
                .and_then(|s| s.parse::<u32>().ok())
            {
                let entry = z_counts.entry((behind, rh)).or_insert(0);
                *entry += 1;
                if *entry == 2 {
                    audit.duplicate_zorder_heights += 1;
                    if strict_mode {
                        rep.push(
                            "DML_DUPLICATE_RELATIVE_HEIGHT",
                            WordConformanceTier::Warning,
                            Some(part_name.to_string()),
                            format!(
                                "multiple wp:anchor elements share behindDoc={} relativeHeight={}",
                                behind, rh
                            ),
                        );
                    }
                }
            }
        }

        for c in el.child_elements() {
            stack.push((c, now_cell, now_fb));
        }
    }
}
