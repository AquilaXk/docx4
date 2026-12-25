use crate::{ValidationReport, WordConformanceTier};
use docx4_opc::OpcPackage;
use docx4_xml::{XmlElement, XmlLimits};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
struct AbstractLevelSpec {
    start: i64,
    restart_after: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimulatedListItem {
    pub paragraph_index: usize,
    pub num_id: i32,
    pub ilvl: i32,
    pub counter_tuple: Vec<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListCounterSimulationReport {
    pub simulated_items: Vec<SimulatedListItem>,
    pub skipped_level_jumps: usize,
    pub zero_numid_suppressions: usize,
}

pub fn simulate_and_audit_list_counters(
    pkg: &OpcPackage,
    xml_limits: &XmlLimits,
    strict_mode: bool,
    rep: &mut ValidationReport,
) -> ListCounterSimulationReport {
    let mut report = ListCounterSimulationReport::default();

    let (abs_specs, num_to_abs, start_overrides) = load_numbering_model(pkg, xml_limits);

    let doc_bytes = match pkg.part_bytes("word/document.xml") {
        Some(b) => b,
        None => return report,
    };
    let doc = match docx4_xml::parse_xml_bytes(doc_bytes, xml_limits) {
        Ok(d) => d,
        Err(_) => return report,
    };

    let mut counters_by_abs: BTreeMap<i32, [i64; 9]> = BTreeMap::new();
    let mut initialized_by_abs: BTreeMap<i32, [bool; 9]> = BTreeMap::new();
    let mut prev_ilvl_by_abs: BTreeMap<i32, i32> = BTreeMap::new();

    let mut p_idx = 0usize;
    let mut stack = vec![&doc.root];
    while let Some(el) = stack.pop() {
        if el.local_name() == "p"
            && (if el.prefix().is_empty() {
                "w"
            } else {
                el.prefix()
            }) == "w"
        {
            if let Some((num_id, ilvl)) = extract_para_num_pr(el) {
                if num_id == 0 {
                    report.zero_numid_suppressions += 1;
                } else if (0..=8).contains(&ilvl) {
                    if let Some(&abs_id) = num_to_abs.get(&num_id) {
                        if let Some(&prev_l) = prev_ilvl_by_abs.get(&abs_id) {
                            if ilvl > prev_l + 1 {
                                report.skipped_level_jumps += 1;
                                if strict_mode {
                                    rep.push(
                                        "LIST_SIM_SKIPPED_ILVL_JUMP",
                                        WordConformanceTier::Warning,
                                        Some("word/document.xml".to_string()),
                                        format!(
                                            "paragraph {} jumped list level from {} to {}",
                                            p_idx, prev_l, ilvl
                                        ),
                                    );
                                }
                            }
                        }
                        prev_ilvl_by_abs.insert(abs_id, ilvl);

                        let counters = counters_by_abs.entry(abs_id).or_insert([0; 9]);
                        let inited = initialized_by_abs.entry(abs_id).or_insert([false; 9]);
                        let lu = ilvl as usize;

                        if !inited[lu] {
                            let start_val = start_overrides
                                .get(&(num_id, ilvl))
                                .copied()
                                .or_else(|| abs_specs.get(&(abs_id, ilvl)).map(|s| s.start))
                                .unwrap_or(1);
                            counters[lu] = start_val;
                            inited[lu] = true;
                        } else {
                            counters[lu] += 1;
                        }

                        for deeper in (lu + 1)..9 {
                            let restart_gate = abs_specs
                                .get(&(abs_id, deeper as i32))
                                .and_then(|s| s.restart_after)
                                .unwrap_or(deeper as i32);
                            if restart_gate > 0 && ilvl < restart_gate {
                                inited[deeper] = false;
                                counters[deeper] = 0;
                            }
                        }

                        let mut tuple = Vec::with_capacity(lu + 1);
                        for k in 0..=lu {
                            tuple.push(if inited[k] { counters[k] } else { 1 });
                        }
                        report.simulated_items.push(SimulatedListItem {
                            paragraph_index: p_idx,
                            num_id,
                            ilvl,
                            counter_tuple: tuple,
                        });
                    }
                }
            }
            p_idx += 1;
            continue;
        }

        let children: Vec<&XmlElement> = el.child_elements().collect();
        for c in children.into_iter().rev() {
            stack.push(c);
        }
    }

    report
}

type NumberingModelTuple = (
    BTreeMap<(i32, i32), AbstractLevelSpec>,
    BTreeMap<i32, i32>,
    BTreeMap<(i32, i32), i64>,
);

fn load_numbering_model(pkg: &OpcPackage, xml_limits: &XmlLimits) -> NumberingModelTuple {
    let mut abs_specs = BTreeMap::new();
    let mut num_to_abs = BTreeMap::new();
    let mut overrides = BTreeMap::new();

    let raw = match pkg.part_bytes("word/numbering.xml") {
        Some(b) => b,
        None => return (abs_specs, num_to_abs, overrides),
    };
    let doc = match docx4_xml::parse_xml_bytes(raw, xml_limits) {
        Ok(d) => d,
        Err(_) => return (abs_specs, num_to_abs, overrides),
    };

    for abs in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "abstractNum")
    {
        let aid = match abs
            .attr("w:abstractNumId")
            .or_else(|| abs.attr_by_local("abstractNumId"))
            .and_then(|s| s.parse::<i32>().ok())
        {
            Some(v) => v,
            None => continue,
        };
        for lvl in abs.child_elements().filter(|c| c.local_name() == "lvl") {
            let ilvl = match lvl
                .attr("w:ilvl")
                .or_else(|| lvl.attr_by_local("ilvl"))
                .and_then(|s| s.parse::<i32>().ok())
            {
                Some(v) => v,
                None => continue,
            };
            let start = lvl
                .child_elements()
                .find(|c| c.local_name() == "start")
                .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(1);
            let restart = lvl
                .child_elements()
                .find(|c| c.local_name() == "lvlRestart")
                .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
                .and_then(|s| s.parse::<i32>().ok());
            abs_specs.insert(
                (aid, ilvl),
                AbstractLevelSpec {
                    start,
                    restart_after: restart,
                },
            );
        }
    }

    for num_el in doc
        .root
        .child_elements()
        .filter(|c| c.local_name() == "num")
    {
        let nid = match num_el
            .attr("w:numId")
            .or_else(|| num_el.attr_by_local("numId"))
            .and_then(|s| s.parse::<i32>().ok())
        {
            Some(v) => v,
            None => continue,
        };
        if let Some(aid) = num_el
            .child_elements()
            .find(|c| c.local_name() == "abstractNumId")
            .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
            .and_then(|s| s.parse::<i32>().ok())
        {
            num_to_abs.insert(nid, aid);
        }
        for ov in num_el
            .child_elements()
            .filter(|c| c.local_name() == "lvlOverride")
        {
            if let Some(ilvl) = ov
                .attr("w:ilvl")
                .or_else(|| ov.attr_by_local("ilvl"))
                .and_then(|s| s.parse::<i32>().ok())
            {
                if let Some(st) = ov
                    .child_elements()
                    .find(|c| c.local_name() == "startOverride")
                    .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
                    .and_then(|s| s.parse::<i64>().ok())
                {
                    overrides.insert((nid, ilvl), st);
                }
            }
        }
    }

    (abs_specs, num_to_abs, overrides)
}

fn extract_para_num_pr(p_el: &XmlElement) -> Option<(i32, i32)> {
    let ppr = p_el.child_elements().find(|c| c.local_name() == "pPr")?;
    let num_pr = ppr.child_elements().find(|c| c.local_name() == "numPr")?;
    let num_id = num_pr
        .child_elements()
        .find(|c| c.local_name() == "numId")
        .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
        .and_then(|s| s.parse::<i32>().ok())?;
    let ilvl = num_pr
        .child_elements()
        .find(|c| c.local_name() == "ilvl")
        .and_then(|c| c.attr("w:val").or_else(|| c.attr_by_local("val")))
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);
    Some((num_id, ilvl))
}
